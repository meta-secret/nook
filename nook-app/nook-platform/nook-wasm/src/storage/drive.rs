//! Google Drive account verification for event-log sync.
pub(crate) mod wire;

use nook_core::{ProviderSecretText, Sha256Hex};
use reqwest::header::USER_AGENT;
use reqwest::{Client, RequestBuilder, StatusCode};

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
    /// The token every Drive request carries as its bearer credential.
    pub(super) fn as_str(&self) -> &'a str {
        self.credential.expose()
    }

    /// A raw token from the page, checked once: a blank one fails with
    /// `OauthAccessTokenEmpty`, as before.
    pub(crate) fn access_token(raw: &str) -> Result<ProviderSecretText, NookError> {
        let token = nook_core::OauthAccessToken::parse(raw)?;
        Ok(ProviderSecretText::try_from(token.as_ref().to_owned())?)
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

    fn drive_error(request: DriveStorageClientDriveError<'_>) -> NookError {
        let DriveStorageClientDriveError { status, body } = request;
        if status == StatusCode::UNAUTHORIZED {
            return NookError::GoogleDriveSignInExpired;
        }
        NookError::Drive(format!(
            "Google Drive API responded with status {status}{}",
            if body.is_empty() {
                String::new()
            } else {
                format!(" — {body}")
            }
        ))
    }
}

impl DriveStorageClient<'_> {
    pub(crate) async fn verify_drive_access(&self) -> Result<Sha256Hex, NookError> {
        let response = Self::fresh(self.client.get("https://www.googleapis.com/drive/v3/about"))
            .query(&[("fields", "user(permissionId)")])
            .bearer_auth(self.as_str())
            .header(USER_AGENT, "nook-wasm")
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(DriveStorageClient::drive_error(
                DriveStorageClientDriveError {
                    status,
                    body: &body,
                },
            ));
        }
        let about: DriveAbout = response
            .json()
            .await
            .map_err(|e| NookError::Serialization(format!("Failed to parse Drive about: {e}")))?;
        let id = about.user.permission_id;
        if id.is_empty() || id.trim() != id {
            return Err(NookError::Drive(
                "Invalid Drive account identifier".to_owned(),
            ));
        }
        Ok(Sha256Hex::from_bytes(id.as_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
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
    fn errors_preserve_status_and_optional_body_without_leaking_empty_delimiters() {
        assert!(matches!(
            DriveStorageClient::drive_error(DriveStorageClientDriveError { status: StatusCode::BAD_REQUEST, body: "bad query" }),
            NookError::Drive(message)
                if message == "Google Drive API responded with status 400 Bad Request — bad query"
        ));
        assert!(matches!(
            DriveStorageClient::drive_error(DriveStorageClientDriveError { status: StatusCode::SERVICE_UNAVAILABLE, body: "" }),
            NookError::Drive(message)
                if message == "Google Drive API responded with status 503 Service Unavailable"
        ));
        assert!(matches!(
            DriveStorageClient::drive_error(DriveStorageClientDriveError {
                status: StatusCode::UNAUTHORIZED,
                body: "expired"
            }),
            NookError::GoogleDriveSignInExpired
        ));
    }
}
/// Named values required by `DriveStorageClient::drive_error`.
#[derive(Clone, Copy)]
pub(crate) struct DriveStorageClientDriveError<'a> {
    pub(crate) status: reqwest::StatusCode,
    pub(crate) body: &'a str,
}
