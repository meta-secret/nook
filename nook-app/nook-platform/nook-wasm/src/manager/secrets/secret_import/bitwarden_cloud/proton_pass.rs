//! One-shot Proton Pass migration. Provider state and locally decrypted records
//! never cross the WASM boundary. Only the approved destination may consume them.
use super::{
    CloudWriteAdmission, ExtensionVersion, ImportResource, ImportWriteAdmission,
    NookCloudImportDestination, NookImportResult, NookVaultManager, SecretImportSource,
};
use crate::ExtensionPairingDatabase;
use nook_core::SecretImportUnsupportedRecordCount;
use nook_i18n::keys;
use nook_integrations::proton_pass::{ProtonImport, ProtonImportPlan, ProtonRequest};
use std::mem;
use wasm_bindgen::{JsError, JsValue};
use web_sys::{AbortSignal, Headers, RequestInit, Window};
use zeroize::Zeroizing;

pub(super) struct NookProtonPassCloudImport {
    destination: NookCloudImportDestination,
    plan: ProtonImportPlan,
}

impl NookProtonPassCloudImport {
    fn failure() -> JsError {
        JsError::new(keys::ProtonPassImportKey::Failed.as_str())
    }

    pub(super) async fn connect_js(
        token: String,
        destination: NookCloudImportDestination,
        signal: &AbortSignal,
    ) -> Result<Self, JsError> {
        let token = Zeroizing::new(token);
        let mut import = ProtonImport::start(&token).map_err(|_| Self::failure())?;
        drop(token);
        let window = destination
            .extension_window()
            .await
            .map_err(|_| Self::failure())?;
        let version = ExtensionVersion::installed_version(&window, signal)
            .await
            .map_err(|_| Self::failure())?;
        Self::download(&window, &mut import, &version, signal).await?;
        let plan = import.finish().map_err(|_| Self::failure())?;
        Ok(Self { destination, plan })
    }

    async fn download(
        window: &Window,
        import: &mut ProtonImport,
        version: &str,
        signal: &AbortSignal,
    ) -> Result<(), JsError> {
        let result = Self::read_pages(window, import, version, signal).await;
        // A cancelled read must still attempt to end the issued session. This
        // never revokes the user's PAT and cannot continue the interrupted read.
        if let Some(logout) = import.sign_out(version).map_err(|_| Self::failure())? {
            let cleanup = AbortSignal::timeout_with_u32(5_000);
            let response = Self::exchange(window, &logout, &cleanup).await?;
            if !response.is_empty() {
                logout
                    .validate_sign_out(&response)
                    .map_err(|_| Self::failure())?;
            }
        }
        result?;
        if signal.aborted() {
            return Err(Self::failure());
        }
        Ok(())
    }

    async fn read_pages(
        window: &Window,
        import: &mut ProtonImport,
        version: &str,
        signal: &AbortSignal,
    ) -> Result<(), JsError> {
        while let Some(request) = import.request(version).map_err(|_| Self::failure())? {
            let bytes = Self::exchange(window, &request, signal).await?;
            drop(request);
            import.accept(&bytes).map_err(|_| Self::failure())?;
        }
        Ok(())
    }

    fn init(request: &ProtonRequest) -> Result<RequestInit, JsError> {
        let init = RequestInit::new();
        let headers = Headers::new().map_err(|_| Self::failure())?;
        for (name, value) in request.headers() {
            headers.set(name, value).map_err(|_| Self::failure())?;
        }
        init.set_headers_headers(&headers);
        if let Some(body) = request.body() {
            init.set_body_opt_str(Some(body));
        }
        Ok(init)
    }

    async fn exchange(
        window: &Window,
        request: &ProtonRequest,
        signal: &AbortSignal,
    ) -> Result<Zeroizing<Vec<u8>>, JsError> {
        ImportResource::ProtonPass(request)
            .fetch(window, &Self::init(request)?, signal)
            .await
            .map_err(|_| Self::failure())
    }
}

impl NookVaultManager {
    pub(super) async fn import_proton_pass_cloud_js(
        &mut self,
        source: NookProtonPassCloudImport,
        signal: &AbortSignal,
    ) -> Result<NookImportResult, JsValue> {
        let NookProtonPassCloudImport {
            destination,
            mut plan,
        } = source;
        let access = CloudWriteAdmission {
            grant: destination.grant,
            signal: signal.clone(),
        };
        access.check_lock().map_err(JsError::from)?;
        access
            .grant
            .revalidate(
                &ExtensionPairingDatabase::read_all()
                    .await
                    .map_err(JsError::from)?,
            )
            .map_err(|_| NookProtonPassCloudImport::failure())?;
        self.admit_cloud_destination(&access.grant).await?;
        access.check_lock().map_err(JsError::from)?;
        let source = SecretImportSource::ProtonPass;
        self.prepare_secret_import(mem::take(&mut plan.items), source)
            .await?
            .commit(
                self,
                source,
                plan.skipped_unsupported,
                ImportWriteAdmission::Cloud(access),
            )
            .await
            .map(|result| {
                result.with_cloud_exclusions(
                    SecretImportUnsupportedRecordCount::default(),
                    plan.skipped_deleted,
                )
            })
            .map_err(Into::into)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser {
    use super::*;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use wasm_bindgen_test::wasm_bindgen_test;
    use web_sys::{AbortController, RequestCache, RequestCredentials, RequestRedirect};

    const VERSION: &str = "3.5.27";
    const SESSION: &str = "https://pass-api.proton.me/account/v4/personal-access-token/session";
    const SHARES: &str = "https://pass-api.proton.me/pass/v1/share";
    const LOGOUT: &str = "https://pass-api.proton.me/auth/v4";
    const LOCAL: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";

    struct Fixture;
    impl Fixture {
        fn import() -> Result<ProtonImport, JsError> {
            ProtonImport::start(&format!("pst_{}::{LOCAL}", "A".repeat(64)))
                .map_err(|_| NookProtonPassCloudImport::failure())
        }

        fn controller() -> Result<AbortController, JsError> {
            AbortController::new().map_err(|_| NookProtonPassCloudImport::failure())
        }
    }

    #[wasm_bindgen_test]
    fn session_request_keeps_local_key_private_and_follows_lock() -> Result<(), JsError> {
        let import = Fixture::import()?;
        let request = import
            .request(VERSION)
            .map_err(|_| NookProtonPassCloudImport::failure())?
            .ok_or_else(NookProtonPassCloudImport::failure)?;
        let controller = Fixture::controller()?;
        let init = NookProtonPassCloudImport::init(&request)?;
        let outbound = ImportResource::ProtonPass(&request).request(&init, &controller.signal())?;
        assert_eq!(outbound.url(), SESSION);
        assert_eq!(outbound.method(), "POST");
        assert_eq!(outbound.credentials(), RequestCredentials::Omit);
        assert_eq!(outbound.redirect(), RequestRedirect::Error);
        assert_eq!(outbound.cache(), RequestCache::NoStore);
        assert!(outbound.referrer().is_empty());
        assert_eq!(
            outbound
                .headers()
                .get("x-pm-appversion")
                .map_err(|_| NookProtonPassCloudImport::failure())?
                .as_deref(),
            Some("nook@3.5.27")
        );
        assert!(request.body().is_some_and(|body| !body.contains(LOCAL)));
        assert!(request.headers().all(|(_, value)| !value.contains(LOCAL)));
        controller.abort();
        assert!(outbound.signal().aborted());
        assert!(
            ImportResource::ProtonPass(&request)
                .request(&init, &controller.signal())
                .is_err()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn failed_share_read_ends_only_the_issued_session() -> Result<(), JsError> {
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "POST",
                SESSION,
                r#"{"Code":1000,"Session":{"SessionUID":"test-uid","AccessToken":"test-access"}}"#,
            ),
            FetchRoute::failing("GET", SHARES, 403),
            FetchRoute::ok("DELETE", LOGOUT, r#"{"Code":1000}"#),
        ])?;
        let mut import = Fixture::import()?;
        let window = web_sys::window().ok_or_else(NookProtonPassCloudImport::failure)?;
        assert!(
            NookProtonPassCloudImport::download(
                &window,
                &mut import,
                VERSION,
                &Fixture::controller()?.signal()
            )
            .await
            .is_err()
        );
        assert_eq!(
            stub.calls(),
            [
                format!("POST {SESSION}"),
                format!("GET {SHARES}"),
                format!("DELETE {LOGOUT}")
            ]
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn completed_download_requires_acknowledged_sign_out() -> Result<(), JsError> {
        let window = web_sys::window().ok_or_else(NookProtonPassCloudImport::failure)?;
        for (status, body, acknowledged) in [
            (204, "", true),
            (200, r#"{"Code":1000}"#, true),
            (200, r#"{"Code":9001}"#, false),
            (200, "", false),
            (403, "{}", false),
        ] {
            let stub = FetchStub::install(vec![
                FetchRoute::ok(
                    "POST",
                    SESSION,
                    r#"{"Code":1000,"Session":{"SessionUID":"test-uid","AccessToken":"test-access"}}"#,
                ),
                FetchRoute::ok("GET", SHARES, r#"{"Code":1000,"Shares":[]}"#),
                FetchRoute {
                    method: "DELETE",
                    url_contains: LOGOUT.into(),
                    status,
                    body: body.into(),
                },
            ])?;
            let mut import = Fixture::import()?;
            let result = NookProtonPassCloudImport::download(
                &window,
                &mut import,
                VERSION,
                &Fixture::controller()?.signal(),
            )
            .await;
            assert_eq!(result.is_ok(), acknowledged);
            assert_eq!(
                stub.calls(),
                [
                    format!("POST {SESSION}"),
                    format!("GET {SHARES}"),
                    format!("DELETE {LOGOUT}")
                ]
            );
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn locked_session_makes_no_authentication_request() -> Result<(), JsError> {
        let stub = FetchStub::install(Vec::new())?;
        let mut import = Fixture::import()?;
        let window = web_sys::window().ok_or_else(NookProtonPassCloudImport::failure)?;
        let controller = Fixture::controller()?;
        controller.abort();
        assert!(
            NookProtonPassCloudImport::download(
                &window,
                &mut import,
                VERSION,
                &controller.signal()
            )
            .await
            .is_err()
        );
        assert!(stub.calls().is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn denied_token_never_reads_shares_or_revokes_the_token() -> Result<(), JsError> {
        let stub = FetchStub::install(vec![FetchRoute::failing("POST", SESSION, 401)])?;
        let mut import = Fixture::import()?;
        let window = web_sys::window().ok_or_else(NookProtonPassCloudImport::failure)?;
        assert!(
            NookProtonPassCloudImport::download(
                &window,
                &mut import,
                VERSION,
                &Fixture::controller()?.signal()
            )
            .await
            .is_err()
        );
        assert_eq!(stub.calls(), [format!("POST {SESSION}")]);
        Ok(())
    }
}
