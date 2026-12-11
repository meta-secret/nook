#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]
//! An encrypted, single-use Bitwarden cloud snapshot. Only a paired extension
//! vault may decrypt it, following explicit confirmation in the extension.
use super::{ImportWriteAdmission, NookImportResult, NookVaultManager, SecretImportSource};
use crate::storage::browser_lock::BrowserStorageLock;
use crate::storage::event_db::{EventAppend, VaultEventPersistence};
use crate::storage::identity_record::ProtectedIdentityLookup;
use crate::{ExtensionPairingDatabase, NookDatabase, NookError};
use js_sys::{Array, Uint8Array};
use nook_companion_core::BitwardenImportGrant;
use nook_core::{DeviceProtectionStatus, StoreId};
use nook_core::{EventId, VaultOperation};
use nook_i18n::keys;
use nook_integrations::bitwarden::{
    BitwardenDirectImportError, BitwardenVaultSync,
    protocol::{Endpoint, PasswordPrelogin, PersonalKeyRequest, PersonalToken, Region},
};
use nook_integrations::proton_pass::ProtonRequest;
use serde::{Deserialize, Serialize};
use std::mem;
use wasm_bindgen::{JsCast, JsError, prelude::wasm_bindgen};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortSignal, Headers, ReadableStreamDefaultReader, ReadableStreamReadResult, Request,
    RequestCache, RequestCredentials, RequestInit, RequestRedirect, Response, UrlSearchParams,
    Window,
};
use zeroize::Zeroizing;

mod envelope;
mod proton_pass;

#[wasm_bindgen]
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum NookBitwardenCloudRegion {
    Us,
    Eu,
}

/// Only these two failure categories cross the extension boundary.
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookBitwardenCloudFailure {
    UnsupportedUnlock,
    Rejected,
}

impl From<BitwardenDirectImportError> for NookBitwardenCloudFailure {
    fn from(error: BitwardenDirectImportError) -> Self {
        match error {
            BitwardenDirectImportError::UnsupportedUnlock => Self::UnsupportedUnlock,
            BitwardenDirectImportError::InvalidResponse
            | BitwardenDirectImportError::AccountMismatch
            | BitwardenDirectImportError::DecryptionFailed => Self::Rejected,
        }
    }
}

impl From<JsError> for NookBitwardenCloudFailure {
    fn from(_: JsError) -> Self {
        Self::Rejected
    }
}

impl From<NookError> for NookBitwardenCloudFailure {
    fn from(_: NookError) -> Self {
        Self::Rejected
    }
}

pub(super) struct CloudWriteAdmission {
    grant: BitwardenImportGrant,
    signal: AbortSignal,
}

impl CloudWriteAdmission {
    fn check_lock(&self) -> Result<(), NookError> {
        if self.signal.aborted() {
            return Err(NookError::Database(
                "The protected import session expired.".into(),
            ));
        }
        Ok(())
    }

    async fn validate(&self) -> Result<(), NookError> {
        self.check_lock()?;
        self.grant
            .revalidate(&ExtensionPairingDatabase::read_all().await?)
            .map_err(|_| NookError::Database("The selected extension grant changed.".into()))?;
        let ProtectedIdentityLookup::Configured(identity) =
            NookDatabase::load_wrapped_device_identity_for_app_id(self.grant.device_id.as_str())
                .await?
        else {
            return Err(NookError::Database(
                "The protected device is unavailable.".into(),
            ));
        };
        if !matches!(
            DeviceProtectionStatus::from_persisted(identity.wrapped_identity.protection_mode()),
            Ok(DeviceProtectionStatus::Pin | DeviceProtectionStatus::Passkey)
        ) {
            return Err(NookError::Database(
                "The device is no longer protected.".into(),
            ));
        }
        self.check_lock()
    }

    pub(super) async fn append(
        self,
        manager: &mut NookVaultManager,
        operations: Vec<VaultOperation>,
    ) -> Result<EventId, NookError> {
        self.check_lock()?;
        let built = manager.prepare_vault_operations_event(operations).await?;
        // Pairing metadata and signed events live in distinct databases. Serialize the final
        // check and durable append with all extension grant writes, including replacement.
        let (event, heads) = BrowserStorageLock::ExtensionPairing
            .run(async move {
                self.validate().await?;
                let heads = VaultEventPersistence::new(self.grant.vault_store_id.as_str())
                    .append_while_unlocked(
                        EventAppend {
                            event: &built.event,
                            bytes: &built.bytes,
                        },
                        &self.signal,
                    )
                    .await?;
                Ok((built, heads))
            })
            .await?;
        manager.apply_persisted_vault_event(event, heads).await
    }
}

/// A destination admitted by the unlocked extension manager before contacting a provider.
pub(super) struct NookCloudImportDestination {
    grant: BitwardenImportGrant,
}

impl NookCloudImportDestination {
    async fn extension_window(&self) -> Result<Window, JsError> {
        let window = web_sys::window().ok_or_else(NookBitwardenCloudFailure::failure)?;
        if window
            .location()
            .protocol()
            .map_err(|_| NookBitwardenCloudFailure::failure())?
            != "chrome-extension:"
        {
            return Err(NookBitwardenCloudFailure::failure());
        }
        self.grant
            .revalidate(&ExtensionPairingDatabase::read_all().await?)
            .map_err(|_| NookBitwardenCloudFailure::failure())?;
        Ok(window)
    }
}

/// An access token is never retained in a snapshot.
pub(super) struct NookBitwardenCloudImport {
    grant: BitwardenImportGrant,
    snapshot: EncryptedBitwardenSnapshot,
}

struct EncryptedBitwardenSnapshot {
    client_id: Zeroizing<String>,
    prelogin: Zeroizing<Vec<u8>>,
    sync: Zeroizing<Vec<u8>>,
}

impl NookBitwardenCloudFailure {
    fn failure() -> JsError {
        // Never propagate provider bodies, errors containing a request, or account identifiers.
        JsError::new(keys::BitwardenImportKey::Failed.as_str())
    }
}

impl From<NookBitwardenCloudRegion> for Region {
    fn from(region: NookBitwardenCloudRegion) -> Self {
        match region {
            NookBitwardenCloudRegion::Us => Self::Us,
            NookBitwardenCloudRegion::Eu => Self::Eu,
        }
    }
}

enum ImportResource<'a> {
    ProtonPass(&'a ProtonRequest),
    Manifest,
    Cloud(NookBitwardenCloudRegion, Endpoint),
}

impl ImportResource<'_> {
    fn request(&self, init: &RequestInit, signal: &AbortSignal) -> Result<Request, JsError> {
        let (method, url) = match *self {
            Self::ProtonPass(request) => (request.method(), request.url()),
            Self::Manifest => ("GET", "/manifest.json"),
            Self::Cloud(region, endpoint) => (endpoint.method(), endpoint.url(region.into())),
        };
        init.set_method(method);
        // The user chooses between fixed provider origins. Neither a 307 redirect nor a
        // session cookie may transfer the user's personal API secret or access token.
        init.set_redirect(RequestRedirect::Error);
        init.set_credentials(RequestCredentials::Omit);
        init.set_cache(RequestCache::NoStore);
        init.set_referrer("");
        if signal.aborted() {
            return Err(NookBitwardenCloudFailure::failure());
        }
        let deadline = AbortSignal::timeout_with_u32(120_000);
        let combined = AbortSignal::any(&Array::of2(signal, &deadline));
        init.set_signal(Some(&combined));
        Request::new_with_str_and_init(url, init).map_err(|_| NookBitwardenCloudFailure::failure())
    }

    async fn fetch(
        self,
        window: &Window,
        init: &RequestInit,
        signal: &AbortSignal,
    ) -> Result<Zeroizing<Vec<u8>>, JsError> {
        let request = self.request(init, signal)?;
        let byte_limit = match self {
            Self::ProtonPass(request) => usize::from(request.byte_limit()),
            Self::Manifest => 64 * 1024,
            Self::Cloud(_, endpoint) => usize::from(endpoint.byte_limit()),
        };
        let response: Response = JsFuture::from(window.fetch_with_request(&request))
            .await
            .map_err(|_| NookBitwardenCloudFailure::failure())?
            .dyn_into()
            .map_err(|_| NookBitwardenCloudFailure::failure())?;
        // Authentication and human-verification challenges stop the operation.
        if !response.ok() || response.redirected() {
            return Err(NookBitwardenCloudFailure::failure());
        }
        let signing_out =
            matches!(self, Self::ProtonPass(endpoint) if endpoint.method() == "DELETE");
        if signing_out {
            match response.status() {
                204 => return Ok(Zeroizing::new(Vec::new())),
                200 => {}
                _ => return Err(NookBitwardenCloudFailure::failure()),
            }
        }
        let body = response
            .body()
            .ok_or_else(NookBitwardenCloudFailure::failure)?;
        let reader = ReadableStreamDefaultReader::new(&body)
            .map_err(|_| NookBitwardenCloudFailure::failure())?;
        let mut bytes = Zeroizing::new(Vec::new());
        loop {
            let read: ReadableStreamReadResult = JsFuture::from(reader.read())
                .await
                .map_err(|_| NookBitwardenCloudFailure::failure())?
                .unchecked_into();
            if read.get_done() == Some(true) {
                if signing_out && bytes.is_empty() {
                    return Err(NookBitwardenCloudFailure::failure());
                }
                return Ok(bytes);
            }
            let chunk = read
                .get_value()
                .dyn_into::<Uint8Array>()
                .map_err(|_| NookBitwardenCloudFailure::failure())?;
            let offset = bytes.len();
            let new_len = offset.saturating_add(
                usize::try_from(chunk.length())
                    .map_err(|_| NookBitwardenCloudFailure::failure())?,
            );
            if new_len > byte_limit {
                let _cancelled = JsFuture::from(reader.cancel()).await;
                return Err(NookBitwardenCloudFailure::failure());
            }
            bytes.resize(new_len, 0);
            chunk.copy_to(
                bytes
                    .get_mut(offset..)
                    .ok_or_else(NookBitwardenCloudFailure::failure)?,
            );
        }
    }
}

#[derive(Deserialize)]
struct ExtensionVersion {
    version: String,
}

impl ExtensionVersion {
    // Offscreen documents cannot call chrome.runtime.getManifest().
    async fn installed_version(window: &Window, signal: &AbortSignal) -> Result<String, JsError> {
        let manifest = ImportResource::Manifest
            .fetch(window, &RequestInit::new(), signal)
            .await?;
        let ExtensionVersion { version } =
            serde_json::from_slice(&manifest).map_err(|_| NookBitwardenCloudFailure::failure())?;
        let parts = version.split('.').collect::<Vec<_>>();
        if !(2..=4).contains(&parts.len())
            || !parts
                .iter()
                .all(|part| part.bytes().all(|b| b.is_ascii_digit()) && part.parse::<u16>().is_ok())
            || !version.bytes().any(|b| matches!(b, b'1'..=b'9'))
        {
            return Err(NookBitwardenCloudFailure::failure());
        }
        Ok(version)
    }
}

impl NookBitwardenCloudImport {
    /// Fetch encrypted personal vault data from the selected cloud region.
    /// This call has no access to the Bitwarden master password or destination keys.
    pub(super) async fn connect_js(
        region: NookBitwardenCloudRegion,
        client_id: String,
        client_secret: String,
        destination: NookCloudImportDestination,
        signal: &AbortSignal,
    ) -> Result<Self, NookBitwardenCloudFailure> {
        let client_id = Zeroizing::new(client_id);
        let client_secret = Zeroizing::new(client_secret);
        let window = destination.extension_window().await?;
        let grant = destination.grant;
        let snapshot = EncryptedBitwardenSnapshot::download(
            &ExtensionVersion::installed_version(&window, signal).await?,
            &window,
            region,
            client_id,
            client_secret,
            signal,
        )
        .await?;
        Ok(Self { grant, snapshot })
    }
}

impl EncryptedBitwardenSnapshot {
    async fn download(
        version: &str,
        window: &Window,
        region: NookBitwardenCloudRegion,
        client_id: Zeroizing<String>,
        client_secret: Zeroizing<String>,
        signal: &AbortSignal,
    ) -> Result<Self, NookBitwardenCloudFailure> {
        let token =
            Self::token(window, region, &client_id, &client_secret, version, signal).await?;
        drop(client_secret);
        let sync = Self::sync(window, region, &token, signal).await?;
        drop(token);
        // Prelogin is permitted only for the account identified by the authenticated sync.
        let account = PasswordPrelogin::from_sync(&client_id, &sync)?;
        let prelogin = Self::prelogin(window, region, &account, signal).await?;
        Ok(Self {
            client_id,
            prelogin,
            sync,
        })
    }

    fn token_headers(version: &str) -> Result<Headers, JsError> {
        let headers = Headers::new().map_err(|_| NookBitwardenCloudFailure::failure())?;
        for (name, value) in PersonalKeyRequest::headers(version) {
            headers
                .set(name, value)
                .map_err(|_| NookBitwardenCloudFailure::failure())?;
        }
        Ok(headers)
    }

    async fn token(
        window: &Window,
        region: NookBitwardenCloudRegion,
        client_id: &str,
        client_secret: &str,
        version: &str,
        signal: &AbortSignal,
    ) -> Result<PersonalToken, JsError> {
        let form = UrlSearchParams::new().map_err(|_| NookBitwardenCloudFailure::failure())?;
        let device = window
            .crypto()
            .map_err(|_| NookBitwardenCloudFailure::failure())?
            .random_uuid();
        let request = PersonalKeyRequest {
            client_id,
            client_secret,
            device_id: &device,
        };
        for (key, value) in request
            .form_fields()
            .map_err(|_| NookBitwardenCloudFailure::failure())?
        {
            form.append(key, value);
        }
        let init = RequestInit::new();
        init.set_headers_headers(&Self::token_headers(version)?);
        init.set_body_opt_url_search_params(Some(&form));
        let bytes = ImportResource::Cloud(region, Endpoint::Token)
            .fetch(window, &init, signal)
            .await?;
        serde_json::from_slice(&bytes).map_err(|_| NookBitwardenCloudFailure::failure())
    }

    async fn prelogin(
        window: &Window,
        region: NookBitwardenCloudRegion,
        account: &PasswordPrelogin,
        signal: &AbortSignal,
    ) -> Result<Zeroizing<Vec<u8>>, JsError> {
        let init = RequestInit::new();
        let headers = Headers::new().map_err(|_| NookBitwardenCloudFailure::failure())?;
        headers
            .set("content-type", "application/json")
            .map_err(|_| NookBitwardenCloudFailure::failure())?;
        init.set_headers_headers(&headers);
        let body = Zeroizing::new(
            serde_json::to_string(account).map_err(|_| NookBitwardenCloudFailure::failure())?,
        );
        init.set_body_opt_str(Some(&body));
        ImportResource::Cloud(region, Endpoint::Prelogin)
            .fetch(window, &init, signal)
            .await
    }

    async fn sync(
        window: &Window,
        region: NookBitwardenCloudRegion,
        token: &PersonalToken,
        signal: &AbortSignal,
    ) -> Result<Zeroizing<Vec<u8>>, JsError> {
        let init = RequestInit::new();
        let headers = Headers::new().map_err(|_| NookBitwardenCloudFailure::failure())?;
        headers
            .set("authorization", token.authorization())
            .map_err(|_| NookBitwardenCloudFailure::failure())?;
        init.set_headers_headers(&headers);
        ImportResource::Cloud(region, Endpoint::Sync)
            .fetch(window, &init, signal)
            .await
    }
}

impl NookVaultManager {
    async fn admit_cloud_destination(
        &mut self,
        grant: &BitwardenImportGrant,
    ) -> Result<(), JsError> {
        if !matches!(
            self.persisted_device_protection_status().await?,
            DeviceProtectionStatus::Passkey | DeviceProtectionStatus::Pin
        ) {
            return Err(NookBitwardenCloudFailure::failure());
        }
        self.open_extension_passkey_vault_js(
            grant.vault_store_id.as_str(),
            grant.device_id.as_str(),
            grant.device_public_key.as_str(),
            grant.device_signing_public_key.as_str(),
        )
        .await?;
        Ok(())
    }
}

impl NookVaultManager {
    /// Bind the user's destination to this protected extension device and its current approval.
    pub(super) async fn authorize_cloud_import(
        &mut self,
        expected_store_id: &str,
    ) -> Result<NookCloudImportDestination, JsError> {
        let store_id = StoreId::parse(expected_store_id)?;
        let grant =
            BitwardenImportGrant::resolve(&ExtensionPairingDatabase::read_all().await?, &store_id)
                .map_err(|_| NookBitwardenCloudFailure::failure())?;
        self.admit_cloud_destination(&grant).await?;
        Ok(NookCloudImportDestination { grant })
    }

    /// Consume a source snapshot into the explicitly selected, currently authorized destination.
    pub(super) async fn import_bitwarden_cloud_js(
        &mut self,
        source: NookBitwardenCloudImport,
        master_password: String,
        signal: &AbortSignal,
    ) -> Result<NookImportResult, NookBitwardenCloudFailure> {
        let password = Zeroizing::new(master_password);
        if signal.aborted() {
            return Err(NookBitwardenCloudFailure::Rejected);
        }
        let NookBitwardenCloudImport { grant, snapshot } = source;
        grant
            .revalidate(&ExtensionPairingDatabase::read_all().await?)
            .map_err(|_| NookBitwardenCloudFailure::Rejected)?;
        self.admit_cloud_destination(&grant).await?;
        let mut plan = BitwardenVaultSync {
            client_id: &snapshot.client_id,
            master_password: &password,
            prelogin_json: &snapshot.prelogin,
            sync_json: &snapshot.sync,
        }
        .plan()?;
        drop(password);
        drop(snapshot);
        let access = CloudWriteAdmission {
            grant,
            signal: signal.clone(),
        };
        access.check_lock()?;
        let items = mem::take(&mut plan.items);
        let source = SecretImportSource::Bitwarden;
        self.prepare_secret_import(items, source)
            .await?
            .commit(
                self,
                source,
                plan.skipped_unsupported,
                ImportWriteAdmission::Cloud(access),
            )
            .await
            .map(|result| {
                result.with_cloud_exclusions(plan.skipped_organization, plan.skipped_deleted)
            })
            .map_err(Into::into)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::{
        CloudWriteAdmission, EncryptedBitwardenSnapshot, Endpoint, ImportWriteAdmission,
        NookBitwardenCloudFailure, NookBitwardenCloudRegion, NookVaultManager, SecretImportSource,
    };
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::{ExtensionPairingDatabase, NookDatabase};
    use nook_companion_core::{
        ExtensionConnectScope, ExtensionPairingEntry, ExtensionPairingRecord,
        ExtensionPairingState, ExtensionPairingVaultType, StoredExtensionPairingGrant,
    };
    use nook_core::{SecretValue, SecureNoteSecret, StoreId, VaultApplication};
    use wasm_bindgen::JsError;
    use wasm_bindgen_test::wasm_bindgen_test;
    use web_sys::AbortController;
    use web_sys::{RequestCache, RequestCredentials, RequestInit, RequestRedirect};
    use zeroize::Zeroizing;

    #[wasm_bindgen_test]
    fn only_unsupported_unlock_gets_a_distinct_public_failure() {
        use nook_integrations::bitwarden::BitwardenDirectImportError;
        assert_eq!(
            NookBitwardenCloudFailure::from(BitwardenDirectImportError::UnsupportedUnlock),
            NookBitwardenCloudFailure::UnsupportedUnlock
        );
        for error in [
            BitwardenDirectImportError::AccountMismatch,
            BitwardenDirectImportError::InvalidResponse,
            BitwardenDirectImportError::DecryptionFailed,
        ] {
            assert_eq!(
                NookBitwardenCloudFailure::from(error),
                NookBitwardenCloudFailure::Rejected
            );
        }
        assert_eq!(
            NookBitwardenCloudFailure::from(JsError::new("synthetic provider detail")),
            NookBitwardenCloudFailure::Rejected
        );
    }

    struct CloudFixture;

    impl CloudFixture {
        async fn download() -> Result<EncryptedBitwardenSnapshot, NookBitwardenCloudFailure> {
            let window = web_sys::window().ok_or_else(NookBitwardenCloudFailure::failure)?;
            EncryptedBitwardenSnapshot::download(
                "3.5.0",
                &window,
                NookBitwardenCloudRegion::Eu,
                Zeroizing::new("user.00000000-0000-0000-0000-000000000001".to_owned()),
                Zeroizing::new("fixture-key".to_owned()),
                &AbortController::new()
                    .map_err(|_| NookBitwardenCloudFailure::failure())?
                    .signal(),
            )
            .await
        }
    }

    #[wasm_bindgen_test]
    async fn offscreen_version_uses_only_the_packaged_manifest() -> Result<(), JsError> {
        let window = web_sys::window().ok_or_else(NookBitwardenCloudFailure::failure)?;
        let signal = AbortController::new()
            .map_err(|_| NookBitwardenCloudFailure::failure())?
            .signal();
        for version in ["3.5.27", "latest", "0.0.0"] {
            let _stub = FetchStub::install(vec![FetchRoute::ok(
                "GET",
                "/manifest.json",
                &format!(r#"{{"version":"{version}"}}"#),
            )])?;
            let actual = super::ExtensionVersion::installed_version(&window, &signal).await;
            assert_eq!(
                actual.ok().as_deref(),
                (version == "3.5.27").then_some(version)
            );
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn token_identifies_the_installed_extension_version() -> Result<(), JsError> {
        let headers = EncryptedBitwardenSnapshot::token_headers("3.5.27")?;
        assert_eq!(
            headers
                .get("Bitwarden-Client-Version")
                .map_err(|_| NookBitwardenCloudFailure::failure())?
                .as_deref(),
            Some("3.5.27")
        );
        assert_eq!(
            headers
                .get("Bitwarden-Client-Name")
                .map_err(|_| NookBitwardenCloudFailure::failure())?
                .as_deref(),
            Some("Nook")
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn every_request_omits_cookies_and_rejects_redirects() -> Result<(), JsError> {
        for endpoint in [Endpoint::Token, Endpoint::Prelogin, Endpoint::Sync] {
            let controller =
                AbortController::new().map_err(|_| NookBitwardenCloudFailure::failure())?;
            let request = super::ImportResource::Cloud(NookBitwardenCloudRegion::Us, endpoint)
                .request(&RequestInit::new(), &controller.signal())?;
            assert!(!request.signal().aborted());
            controller.abort();
            assert!(request.signal().aborted());
            assert!(
                super::ImportResource::Cloud(NookBitwardenCloudRegion::Us, endpoint)
                    .request(&RequestInit::new(), &controller.signal())
                    .is_err()
            );
            assert_eq!(request.redirect(), RequestRedirect::Error);
            assert_eq!(request.credentials(), RequestCredentials::Omit);
            assert_eq!(request.cache(), RequestCache::NoStore);
            assert!(request.referrer().is_empty());
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn denied_personal_token_stops_before_requesting_vault_data() -> Result<(), JsError> {
        let stub = FetchStub::install(vec![FetchRoute::failing("POST", "/connect/token", 401)])?;
        assert!(CloudFixture::download().await.is_err());
        assert_eq!(
            stub.calls(),
            ["POST https://identity.bitwarden.eu/connect/token"]
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn oversized_token_response_stops_before_sync() -> Result<(), JsError> {
        let stub = FetchStub::install(vec![FetchRoute::ok(
            "POST",
            "/connect/token",
            &"x".repeat(usize::from(Endpoint::Token.byte_limit()) + 1),
        )])?;
        assert!(CloudFixture::download().await.is_err());
        assert_eq!(stub.calls().len(), 1);
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn mismatched_sync_profile_stops_before_prelogin() -> Result<(), JsError> {
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "POST",
                "/connect/token",
                r#"{"access_token":"fixture","token_type":"Bearer"}"#,
            ),
            FetchRoute::ok(
                "GET",
                "/sync?",
                r#"{"profile":{"id":"00000000-0000-0000-0000-000000000002","email":"other@example.invalid","key":"2.fixture"},"ciphers":[]}"#,
            ),
        ])?;
        assert!(matches!(
            CloudFixture::download().await,
            Err(NookBitwardenCloudFailure::Rejected)
        ));
        assert_eq!(
            stub.calls(),
            [
                "POST https://identity.bitwarden.eu/connect/token",
                "GET https://api.bitwarden.eu/sync?excludeDomains=true",
            ]
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn authorized_eu_request_returns_only_the_encrypted_snapshot() -> Result<(), JsError> {
        let sync = r#"{"profile":{"id":"00000000-0000-0000-0000-000000000001","email":"fixture@example.invalid","key":"2.fixture"},"ciphers":[]}"#;
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "POST",
                "/connect/token",
                r#"{"access_token":"fixture","token_type":"Bearer"}"#,
            ),
            FetchRoute::ok("GET", "/sync?", sync),
            FetchRoute::ok("POST", "/accounts/prelogin/password", r#"{"kdf":0}"#),
        ])?;
        let source = CloudFixture::download()
            .await
            .map_err(|_| JsError::new("fixture download failed"))?;
        assert_eq!(source.sync.as_slice(), sync.as_bytes());
        assert_eq!(
            stub.calls(),
            [
                "POST https://identity.bitwarden.eu/connect/token",
                "GET https://api.bitwarden.eu/sync?excludeDomains=true",
                "POST https://identity.bitwarden.eu/accounts/prelogin/password",
            ]
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn prepared_batch_fails_closed_after_lock_or_grant_removal() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.application = VaultApplication::Extension;
        manager
            .delete_local_browser_data()
            .await
            .map_err(|_| anyhow::anyhow!("reset test device"))?;
        manager
            .finish_pin_device_protection("synthetic import protection".to_owned())
            .await
            .map_err(|_| anyhow::anyhow!("protect test device"))?;
        let device = manager.device_identity()?;
        manager.initialize_genesis_vault(&device)?;
        let store_id = StoreId::generate()?;
        manager.vault.store_id = store_id.to_string();
        manager.bootstrap_event_log_genesis().await?;
        let key = StoredExtensionPairingGrant::storage_key_for(&store_id);
        let record = StoredExtensionPairingGrant {
            vault_type: ExtensionPairingVaultType::Simple,
            device_id: device.app_id().to_string(),
            device_public_key: device.public_key().to_string(),
            device_signing_public_key: manager
                .ensure_signing_identity()
                .await?
                .public_key()
                .to_string(),
            device_label: "Synthetic extension".to_owned(),
            vault_store_id: store_id.clone(),
            vault_name: "Import fixture".to_owned(),
            identity_label: "Test".to_owned(),
            approved_at: serde_json::from_str("1784937600000")?,
            scopes: vec![ExtensionConnectScope::VaultAccess],
            sync_provider_count: 0.into(),
            event_count: 1.into(),
            event_log_heads: manager.event_log.heads.clone(),
            last_local_sync_at: "2026-07-25T00:00:01.000Z".to_owned(),
        };
        let state = ExtensionPairingState {
            entries: vec![ExtensionPairingEntry {
                key: key.clone(),
                record: ExtensionPairingRecord::Grant(record),
            }],
        };
        let before = NookDatabase::load_local_event_store(store_id.as_str())
            .await?
            .event_ids();
        enum Activity {
            Locked,
            Revoked,
            Authorized,
        }
        for activity in [Activity::Locked, Activity::Revoked, Activity::Authorized] {
            ExtensionPairingDatabase::write_all(&state).await?;
            let destination = manager
                .authorize_cloud_import(store_id.as_str())
                .await
                .map_err(|err| anyhow::anyhow!("authorize fixture: {err:?}"))?;
            let controller = AbortController::new()
                .map_err(|_| anyhow::anyhow!("create cancellation signal"))?;
            let admission = CloudWriteAdmission {
                grant: destination.grant,
                signal: controller.signal(),
            };
            let items = vec![SecretValue::SecureNote(SecureNoteSecret {
                title: "Synthetic".into(),
                note: "fixture".into(),
            })];
            let prepared = manager
                .prepare_secret_import(items, SecretImportSource::Bitwarden)
                .await
                .map_err(|_| anyhow::anyhow!("prepare synthetic import"))?;
            match activity {
                Activity::Locked => controller.abort(),
                Activity::Revoked => {
                    ExtensionPairingDatabase::remove(std::slice::from_ref(&key)).await?
                }
                Activity::Authorized => (),
            }
            let result = prepared
                .commit(
                    &mut manager,
                    SecretImportSource::Bitwarden,
                    0.into(),
                    ImportWriteAdmission::Cloud(admission),
                )
                .await;
            let after = NookDatabase::load_local_event_store(store_id.as_str())
                .await?
                .event_ids();
            match activity {
                Activity::Locked | Activity::Revoked => {
                    assert!(result.is_err());
                    assert_eq!(after, before);
                }
                Activity::Authorized => {
                    assert_eq!(
                        result
                            .map_err(|e| anyhow::anyhow!("active grant rejected: {e:?}"))?
                            .imported(),
                        1
                    );
                    assert_eq!(after.len(), before.len() + 1);
                }
            }
        }
        ExtensionPairingDatabase::remove(&[key]).await?;
        Ok(())
    }
}
