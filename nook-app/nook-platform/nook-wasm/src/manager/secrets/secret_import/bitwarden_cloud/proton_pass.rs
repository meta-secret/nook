//! One-shot Proton Pass migration. Provider state and locally decrypted records
//! never cross the WASM boundary. Only the approved destination may consume them.
use super::{
    CloudWriteAdmission, ExtensionVersion, ImportResource, ImportWriteAdmission,
    NookCloudImportDestination, NookImportResult, NookVaultManager, SecretImportSource,
};
use crate::ExtensionPairingDatabase;
use nook_i18n::keys;
use nook_integrations::proton_pass::{ProtonImport, ProtonImportPlan, ProtonRequest};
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
            Self::exchange(window, &logout, &cleanup).await?;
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
        self.prepare_secret_import(std::mem::take(&mut plan.items), source)
            .await?
            .commit(
                self,
                source,
                plan.skipped_unsupported,
                ImportWriteAdmission::Cloud(access),
            )
            .await
            .map(|result| result.with_cloud_exclusions(Default::default(), plan.skipped_deleted))
            .map_err(Into::into)
    }
}
