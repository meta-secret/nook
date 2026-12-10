//! An encrypted, single-use Bitwarden cloud snapshot. Only a paired extension
//! vault may decrypt it, following explicit confirmation in the extension.
use super::{NookImportResult, NookVaultManager, SecretImportSource};
use crate::ExtensionPairingDatabase;
use js_sys::Uint8Array;
use nook_companion_core::BitwardenImportGrant;
use nook_core::{BitwardenDirectImportError, BitwardenVaultSync, DeviceProtectionStatus, StoreId};
use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use std::mem;
use wasm_bindgen::{JsCast, JsError, JsValue, prelude::wasm_bindgen};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortSignal, Headers, ReadableStreamDefaultReader, ReadableStreamReadResult, Request,
    RequestCache, RequestCredentials, RequestInit, RequestRedirect, Response, UrlSearchParams,
    Window,
};
use zeroize::{Zeroize, Zeroizing};

mod envelope;

#[wasm_bindgen]
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum NookBitwardenCloudRegion {
    Us,
    Eu,
}

/// A recognized, locally classified incompatibility. Provider error bodies never reach the UI.
#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum NookBitwardenCloudFailure {
    UnsupportedUnlock,
}

impl NookBitwardenCloudFailure {
    fn from_plan_error(error: BitwardenDirectImportError) -> JsValue {
        match error {
            BitwardenDirectImportError::UnsupportedUnlock => Self::UnsupportedUnlock.into(),
            BitwardenDirectImportError::InvalidResponse
            | BitwardenDirectImportError::AccountMismatch
            | BitwardenDirectImportError::DecryptionFailed => Endpoint::failure().into(),
        }
    }
}

/// A destination admitted by the unlocked extension manager before contacting Bitwarden.
#[wasm_bindgen]
pub struct NookBitwardenImportDestination {
    grant: BitwardenImportGrant,
}

/// An access token is never retained in a snapshot.
#[wasm_bindgen]
pub struct NookBitwardenCloudImport {
    grant: BitwardenImportGrant,
    snapshot: EncryptedBitwardenSnapshot,
}

struct EncryptedBitwardenSnapshot {
    email: Zeroizing<String>,
    client_id: Zeroizing<String>,
    prelogin: Zeroizing<Vec<u8>>,
    sync: Zeroizing<Vec<u8>>,
}

#[derive(Serialize)]
struct PasswordPrelogin<'a> {
    email: &'a str,
}

#[derive(Deserialize, Zeroize)]
#[zeroize(drop)]
struct PersonalToken {
    access_token: String,
    token_type: String,
}

enum Endpoint {
    Prelogin,
    Token,
    Sync,
}

impl Endpoint {
    fn url(&self, region: NookBitwardenCloudRegion) -> &'static str {
        use NookBitwardenCloudRegion::{Eu, Us};
        match (self, region) {
            (Self::Prelogin, Us) => "https://identity.bitwarden.com/accounts/prelogin/password",
            (Self::Prelogin, Eu) => "https://identity.bitwarden.eu/accounts/prelogin/password",
            (Self::Token, Us) => "https://identity.bitwarden.com/connect/token",
            (Self::Token, Eu) => "https://identity.bitwarden.eu/connect/token",
            (Self::Sync, Us) => "https://api.bitwarden.com/sync?excludeDomains=true",
            (Self::Sync, Eu) => "https://api.bitwarden.eu/sync?excludeDomains=true",
        }
    }

    fn byte_limit(&self) -> usize {
        match self {
            Self::Prelogin => 16 * 1024,
            Self::Token => 64 * 1024,
            Self::Sync => 32 * 1024 * 1024,
        }
    }

    fn failure() -> JsError {
        // Never propagate provider bodies, errors containing a request, or account identifiers.
        JsError::new(keys::BitwardenImportKey::Failed.as_str())
    }

    fn request(
        &self,
        region: NookBitwardenCloudRegion,
        init: &RequestInit,
    ) -> Result<Request, JsError> {
        init.set_method(match self {
            Self::Prelogin | Self::Token => "POST",
            Self::Sync => "GET",
        });
        // The user chooses between fixed provider origins. Neither a 307 redirect nor a
        // session cookie may transfer the user's personal API secret or access token.
        init.set_redirect(RequestRedirect::Error);
        init.set_credentials(RequestCredentials::Omit);
        init.set_cache(RequestCache::NoStore);
        init.set_referrer("");
        init.set_signal(Some(&AbortSignal::timeout_with_u32(120_000)));
        Request::new_with_str_and_init(self.url(region), init).map_err(|_| Self::failure())
    }

    async fn fetch(
        &self,
        window: &Window,
        region: NookBitwardenCloudRegion,
        init: &RequestInit,
    ) -> Result<Zeroizing<Vec<u8>>, JsError> {
        let request = self.request(region, init)?;
        let response: Response = JsFuture::from(window.fetch_with_request(&request))
            .await
            .map_err(|_| Self::failure())?
            .dyn_into()
            .map_err(|_| Self::failure())?;
        // Authentication and human-verification challenges stop the operation.
        if !response.ok() || response.redirected() {
            return Err(Self::failure());
        }
        let body = response.body().ok_or_else(Self::failure)?;
        let reader = ReadableStreamDefaultReader::new(&body).map_err(|_| Self::failure())?;
        let mut bytes = Zeroizing::new(Vec::new());
        loop {
            let read: ReadableStreamReadResult = JsFuture::from(reader.read())
                .await
                .map_err(|_| Self::failure())?
                .unchecked_into();
            if read.get_done() == Some(true) {
                return Ok(bytes);
            }
            let chunk = read
                .get_value()
                .dyn_into::<Uint8Array>()
                .map_err(|_| Self::failure())?;
            let offset = bytes.len();
            let new_len = offset
                .saturating_add(usize::try_from(chunk.length()).map_err(|_| Self::failure())?);
            if new_len > self.byte_limit() {
                let _cancelled = JsFuture::from(reader.cancel()).await;
                return Err(Self::failure());
            }
            bytes.resize(new_len, 0);
            chunk.copy_to(bytes.get_mut(offset..).ok_or_else(Self::failure)?);
        }
    }
}

#[wasm_bindgen]
impl NookBitwardenCloudImport {
    /// Fetch encrypted personal vault data from the selected cloud region.
    /// This call has no access to the Bitwarden master password or destination keys.
    #[wasm_bindgen]
    pub async fn connect_js(
        region: NookBitwardenCloudRegion,
        email: String,
        client_id: String,
        client_secret: String,
        destination: NookBitwardenImportDestination,
    ) -> Result<Self, JsError> {
        let email = Zeroizing::new(email);
        let client_id = Zeroizing::new(client_id);
        let client_secret = Zeroizing::new(client_secret);
        let window = web_sys::window().ok_or_else(Endpoint::failure)?;
        if window
            .location()
            .protocol()
            .map_err(|_| Endpoint::failure())?
            != "chrome-extension:"
        {
            return Err(Endpoint::failure());
        }
        let grant = destination.grant;
        grant
            .revalidate(&ExtensionPairingDatabase::read_all().await?)
            .map_err(|_| Endpoint::failure())?;
        let snapshot =
            EncryptedBitwardenSnapshot::download(&window, region, email, client_id, client_secret)
                .await?;
        Ok(Self { grant, snapshot })
    }
}

impl EncryptedBitwardenSnapshot {
    async fn download(
        window: &Window,
        region: NookBitwardenCloudRegion,
        email: Zeroizing<String>,
        client_id: Zeroizing<String>,
        client_secret: Zeroizing<String>,
    ) -> Result<Self, JsError> {
        let personal_id = client_id
            .strip_prefix("user.")
            .ok_or_else(Endpoint::failure)?;
        if personal_id.is_empty()
            || client_id.len() > 256
            || client_secret.is_empty()
            || client_secret.len() > 4096
            || email.trim().is_empty()
            || email.len() > 256
        {
            return Err(Endpoint::failure());
        }
        let token = Self::token(window, region, &client_id, &client_secret).await?;
        drop(client_secret);
        let prelogin = Self::prelogin(window, region, &email).await?;
        let sync = Self::sync(window, region, &token).await?;
        Ok(Self {
            email,
            client_id,
            prelogin,
            sync,
        })
    }

    async fn token(
        window: &Window,
        region: NookBitwardenCloudRegion,
        client_id: &str,
        client_secret: &str,
    ) -> Result<PersonalToken, JsError> {
        let form = UrlSearchParams::new().map_err(|_| Endpoint::failure())?;
        form.append("grant_type", "client_credentials");
        form.append("scope", "api");
        form.append("client_id", client_id);
        form.append("client_secret", client_secret);
        // Bitwarden's device type 2 is a Chromium extension. Report our own app name.
        form.append("deviceType", "2");
        form.append("deviceName", "Nook browser extension");
        let device = window
            .crypto()
            .map_err(|_| Endpoint::failure())?
            .random_uuid();
        form.append("deviceIdentifier", &device);
        let init = RequestInit::new();
        init.set_body_opt_url_search_params(Some(&form));
        let bytes = Endpoint::Token.fetch(window, region, &init).await?;
        let token: PersonalToken =
            serde_json::from_slice(&bytes).map_err(|_| Endpoint::failure())?;
        if token.access_token.is_empty() || !token.token_type.eq_ignore_ascii_case("bearer") {
            return Err(Endpoint::failure());
        }
        Ok(token)
    }

    async fn prelogin(
        window: &Window,
        region: NookBitwardenCloudRegion,
        email: &str,
    ) -> Result<Zeroizing<Vec<u8>>, JsError> {
        let init = RequestInit::new();
        let headers = Headers::new().map_err(|_| Endpoint::failure())?;
        headers
            .set("content-type", "application/json")
            .map_err(|_| Endpoint::failure())?;
        init.set_headers_headers(&headers);
        let body = Zeroizing::new(
            serde_json::to_string(&PasswordPrelogin { email }).map_err(|_| Endpoint::failure())?,
        );
        init.set_body_opt_str(Some(&body));
        Endpoint::Prelogin.fetch(window, region, &init).await
    }

    async fn sync(
        window: &Window,
        region: NookBitwardenCloudRegion,
        token: &PersonalToken,
    ) -> Result<Zeroizing<Vec<u8>>, JsError> {
        let init = RequestInit::new();
        let headers = Headers::new().map_err(|_| Endpoint::failure())?;
        let bearer = Zeroizing::new(format!("Bearer {}", token.access_token));
        headers
            .set("authorization", &bearer)
            .map_err(|_| Endpoint::failure())?;
        init.set_headers_headers(&headers);
        Endpoint::Sync.fetch(window, region, &init).await
    }
}

impl NookVaultManager {
    async fn admit_bitwarden_destination(
        &mut self,
        grant: &BitwardenImportGrant,
    ) -> Result<(), JsError> {
        if !matches!(
            self.persisted_device_protection_status().await?,
            DeviceProtectionStatus::Passkey | DeviceProtectionStatus::Pin
        ) {
            return Err(Endpoint::failure());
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

#[wasm_bindgen]
impl NookVaultManager {
    /// Bind the user's destination to this protected extension device and its current approval.
    #[wasm_bindgen]
    pub async fn authorize_bitwarden_import_js(
        &mut self,
        expected_store_id: &str,
    ) -> Result<NookBitwardenImportDestination, JsError> {
        let store_id = StoreId::parse(expected_store_id)?;
        let grant =
            BitwardenImportGrant::resolve(&ExtensionPairingDatabase::read_all().await?, &store_id)
                .map_err(|_| Endpoint::failure())?;
        self.admit_bitwarden_destination(&grant).await?;
        Ok(NookBitwardenImportDestination { grant })
    }

    /// Consume a source snapshot into the explicitly selected, currently authorized destination.
    #[wasm_bindgen]
    pub async fn import_bitwarden_cloud_js(
        &mut self,
        source: NookBitwardenCloudImport,
        master_password: String,
    ) -> Result<NookImportResult, JsValue> {
        let password = Zeroizing::new(master_password);
        let NookBitwardenCloudImport { grant, snapshot } = source;
        grant
            .revalidate(
                &ExtensionPairingDatabase::read_all()
                    .await
                    .map_err(JsError::from)?,
            )
            .map_err(|_| Endpoint::failure())?;
        self.admit_bitwarden_destination(&grant).await?;
        let mut plan = BitwardenVaultSync {
            email: &snapshot.email,
            client_id: &snapshot.client_id,
            master_password: &password,
            prelogin_json: &snapshot.prelogin,
            sync_json: &snapshot.sync,
        }
        .plan()
        .map_err(NookBitwardenCloudFailure::from_plan_error)?;
        drop(password);
        drop(snapshot);
        grant
            .revalidate(
                &ExtensionPairingDatabase::read_all()
                    .await
                    .map_err(JsError::from)?,
            )
            .map_err(|_| Endpoint::failure())?;
        let items = mem::take(&mut plan.items);
        self.commit_secret_import(
            items,
            plan.skipped_unsupported,
            SecretImportSource::Bitwarden,
        )
        .await
        .map(|result| result.with_cloud_exclusions(plan.skipped_organization, plan.skipped_deleted))
        .map_err(Into::into)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::{EncryptedBitwardenSnapshot, Endpoint, NookBitwardenCloudRegion};
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use wasm_bindgen::JsError;
    use wasm_bindgen_test::wasm_bindgen_test;
    use web_sys::{RequestCache, RequestCredentials, RequestInit, RequestRedirect};
    use zeroize::Zeroizing;

    struct CloudFixture;

    impl CloudFixture {
        async fn download() -> Result<EncryptedBitwardenSnapshot, JsError> {
            let window = web_sys::window().ok_or_else(Endpoint::failure)?;
            EncryptedBitwardenSnapshot::download(
                &window,
                NookBitwardenCloudRegion::Eu,
                Zeroizing::new("fixture@example.invalid".to_owned()),
                Zeroizing::new("user.00000000-0000-0000-0000-000000000001".to_owned()),
                Zeroizing::new("fixture-key".to_owned()),
            )
            .await
        }
    }

    #[wasm_bindgen_test]
    fn every_request_omits_cookies_and_rejects_redirects() -> Result<(), JsError> {
        for endpoint in [Endpoint::Token, Endpoint::Prelogin, Endpoint::Sync] {
            let request = endpoint.request(NookBitwardenCloudRegion::Us, &RequestInit::new())?;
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
            &"x".repeat(Endpoint::Token.byte_limit() + 1),
        )])?;
        assert!(CloudFixture::download().await.is_err());
        assert_eq!(stub.calls().len(), 1);
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn authorized_eu_request_returns_only_the_encrypted_snapshot() -> Result<(), JsError> {
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "POST",
                "/connect/token",
                r#"{"access_token":"fixture","token_type":"Bearer"}"#,
            ),
            FetchRoute::ok("POST", "/accounts/prelogin/password", r#"{"kdf":0}"#),
            FetchRoute::ok("GET", "/sync?", r#"{"profile":{},"ciphers":[]}"#),
        ])?;
        let source = CloudFixture::download().await?;
        assert_eq!(source.sync.as_slice(), br#"{"profile":{},"ciphers":[]}"#);
        assert_eq!(
            stub.calls(),
            [
                "POST https://identity.bitwarden.eu/connect/token",
                "POST https://identity.bitwarden.eu/accounts/prelogin/password",
                "GET https://api.bitwarden.eu/sync?excludeDomains=true",
            ]
        );
        Ok(())
    }
}
