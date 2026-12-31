//! `CloudKit` credentials are only used to build requests. Never inspect an
//! arbitrary response body for diagnostics or include record names in logs.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{ICLOUD_API_TOKEN, ICloudEventStore};
use crate::NookError;
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{
    CloudKitWebAuthToken, ICloudRequest, ICloudViolation, ProtocolViolation, ProviderSecretText,
};
use reqwest::{RequestBuilder, Response};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub(super) struct CloudKitQuery<'a> {
    #[serde(rename = "ckAPIToken")]
    api_token: &'static str,
    #[serde(rename = "ckWebAuthToken")]
    web_auth_token: CloudKitWebAuthToken<'a>,
}

impl ICloudEventStore<'_> {
    pub(super) fn icloud_auth_query(web_auth_token: &ProviderSecretText) -> CloudKitQuery<'_> {
        CloudKitQuery {
            api_token: ICLOUD_API_TOKEN,
            web_auth_token: web_auth_token.into(),
        }
    }
}

pub(super) trait CloudKitRequest {
    async fn send(self, request: RequestBuilder) -> Result<Response, NookError>;
    fn violation(self, violation: ICloudViolation) -> NookError;
}

impl CloudKitRequest for ICloudRequest {
    async fn send(self, request: RequestBuilder) -> Result<Response, NookError> {
        tracing::info!(scope = "wasm-icloud", operation = ?self, "CloudKit request started");
        let response = request
            .send()
            .await
            .map_err(|error| self.transport(error))?;
        tracing::info!(
            scope = "wasm-icloud",
            operation = ?self,
            status = %response.status(),
            "CloudKit response received"
        );
        Ok(response)
    }

    fn violation(self, violation: ICloudViolation) -> NookError {
        self.protocol(ProtocolViolation::ICloud(violation))
    }
}

/// Known `CloudKit` server codes. Unknown codes never pass through verbatim.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum ServerError {
    ChangeTokenExpired,
    SyncTokenExpired,
    ZoneNotFound,
    AccessDenied,
    NotFound,
    Exists,
    AlreadyExists,
    Conflict,
    ServerRecordChanged,
    #[serde(other)]
    Other,
}

impl From<ServerError> for ICloudViolation {
    fn from(error: ServerError) -> Self {
        match error {
            ServerError::ChangeTokenExpired | ServerError::SyncTokenExpired => {
                Self::ChangeTokenExpired
            }
            ServerError::ZoneNotFound => Self::ZoneNotFound,
            ServerError::AccessDenied => Self::AccessDenied,
            ServerError::NotFound
            | ServerError::Exists
            | ServerError::AlreadyExists
            | ServerError::Conflict
            | ServerError::ServerRecordChanged
            | ServerError::Other => Self::RequestRefused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{NookFailure, ProviderFailure, ProviderFailureCause, ProviderRequest};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn server_errors_retain_safe_codes_only() -> anyhow::Result<()> {
        let code: ServerError = serde_json::from_str(r#""ACCESS_DENIED""#)?;
        let error = ICloudRequest::RecordQuery.violation(code.into());
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::ICloud(ICloudRequest::RecordQuery),
                cause: ProviderFailureCause::Protocol(ProtocolViolation::ICloud(
                    ICloudViolation::AccessDenied
                )),
            })
        );
        let foreign: ServerError = serde_json::from_str(r#""sensitive provider text""#)?;
        assert_eq!(
            ICloudViolation::from(foreign),
            ICloudViolation::RequestRefused
        );
        Ok(())
    }
}
