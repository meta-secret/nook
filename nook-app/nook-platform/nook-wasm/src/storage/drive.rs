//! Google Drive account verification for event-log sync.
pub(crate) mod invite;
pub(crate) mod wire;

use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{DriveRequest, ProtocolViolation};
use nook_core::{ProviderSecretText, Sha256Hex};
use reqwest::header::USER_AGENT;
use reqwest::{Client, RequestBuilder};

use crate::NookError;
pub(crate) struct DriveStorageClient<'a> {
    pub(super) client: Client,
    credential: &'a ProviderSecretText,
}
impl<'a> DriveStorageClient<'a> {
    pub(crate) fn new(credential: &'a ProviderSecretText) -> Self {
        Self {
            client: Client::new(),
            credential,
        }
    }
    pub(super) fn authorize(&self, request: RequestBuilder) -> RequestBuilder {
        request.bearer_auth(self.credential.expose())
    }

    /// The token every Drive request carries as its bearer credential.
    pub(super) fn as_str(&self) -> &'a str {
        self.credential.expose()
    }

    /// A raw token from the page, checked once: a blank one fails with
    /// `OauthAccessTokenEmpty`, as before.
    pub(crate) fn access_token(raw: &str) -> Result<ProviderSecretText, NookError> {
        let token = nook_core::OauthAccessToken::parse(raw)?;
        Ok(ProviderSecretText::try_from(token.into_inner())?)
    }
}

use serde::Deserialize;

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct DriveAbout {
    user: DriveUser,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
struct DriveUser {
    permission_id: String,
}

impl DriveStorageClient<'_> {
    /// Authorization, folder resolution and cursor checks must contact Drive
    /// even when the URL is identical to the previous session's probe.
    pub(super) fn fresh(request: RequestBuilder) -> RequestBuilder {
        #[cfg(target_arch = "wasm32")]
        let request = request.fetch_cache_no_store();
        request
    }
}

impl DriveStorageClient<'_> {
    pub(crate) async fn verify_drive_access(&self) -> Result<Sha256Hex, NookError> {
        let about: DriveAbout = DriveRequest::About
            .json(
                Self::fresh(self.client.get("https://www.googleapis.com/drive/v3/about"))
                    .query(&[("fields", "user(permissionId)")])
                    .bearer_auth(self.as_str())
                    .header(USER_AGENT, "nook-wasm"),
            )
            .await?;
        let id = about.user.permission_id;
        if id.is_empty() || id.trim() != id {
            return Err(DriveRequest::About.protocol(ProtocolViolation::InvalidAccount));
        }
        Ok(Sha256Hex::from_bytes(id.as_bytes()))
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    async fn account_scope_survives_token_rotation_but_rejects_missing_or_blank_identity()
    -> anyhow::Result<()> {
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        use crate::test_fixtures::WasmFixture;

        let mut routes = Vec::new();
        for id in ["10001", "10001", "10002", " "] {
            let about = DriveAbout {
                user: DriveUser {
                    permission_id: id.to_owned(),
                },
            };
            routes.push(FetchRoute::ok(
                "GET",
                "/about?fields=user",
                &serde_json::to_string(&about)?,
            ));
        }
        routes.push(FetchRoute::ok(
            "GET",
            "/about?fields=user",
            r#"{"user":{}}"#,
        ));
        let stub = FetchStub::install(routes)?;
        let first = WasmFixture::secret("initial")?;
        let next = WasmFixture::secret("rotated")?;
        let account = DriveStorageClient::new(&first)
            .verify_drive_access()
            .await?;
        let client = DriveStorageClient::new(&next);
        assert_eq!(account, Sha256Hex::from_bytes(b"10001"));
        assert_eq!(account, client.verify_drive_access().await?);
        assert_ne!(account, client.verify_drive_access().await?);
        assert!(client.verify_drive_access().await.is_err());
        assert!(client.verify_drive_access().await.is_err());
        assert_eq!(stub.calls().len(), 5);
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn about_rejection_preserves_request_and_status_but_drops_the_body() -> anyhow::Result<()>
    {
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        use crate::test_fixtures::WasmFixture;
        use nook_core::{NookFailure, ProviderFailure, ProviderFailureCause, ProviderRequest};
        use reqwest::StatusCode;

        let status = StatusCode::UNAUTHORIZED;
        let route = FetchRoute {
            body: "private provider response".to_owned(),
            ..FetchRoute::failing("GET", "/about?fields=user", status.as_u16())
        };
        let _stub = FetchStub::install(vec![route])?;
        let token = WasmFixture::secret("test-only-token")?;
        let Err(error) = DriveStorageClient::new(&token).verify_drive_access().await else {
            anyhow::bail!("Drive rejected access");
        };
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GoogleDrive(DriveRequest::About),
                cause: ProviderFailureCause::Answered(status.into()),
            })
        );
        assert!(!error.to_string().contains("private provider response"));
        assert!(!error.to_string().contains("test-only-token"));
        Ok(())
    }
}
