//! Classify HTTP failures at the adapter that knows the request. Only the
//! request kind and safe cause leave this module, never URLs, bodies or headers.

mod failure;
pub(super) mod folder;
pub(super) mod store;
use crate::NookError;
pub use failure::ProviderOperationError;
pub(crate) use failure::ResponseError;
pub(super) use failure::{HistoryError, InventoryError};
use nook_core::{
    AnswerDefect, DriveRequest, GitHubRequest, ICloudRequest, ProtocolViolation, ProviderAnswer,
    ProviderFailure, ProviderFailureCause, ProviderRequest, S3Request, TransportFailure,
};
use reqwest::{Error, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;

/// Classify reqwest failures here. Even a low-level source can hold the URL.
struct TransportObservation {
    kind: TransportFailure,
}

impl From<Error> for TransportObservation {
    fn from(error: Error) -> Self {
        let kind = match &error {
            e if e.is_timeout() => TransportFailure::Timeout,
            e if e.is_builder() => TransportFailure::Builder,
            #[cfg(not(target_arch = "wasm32"))]
            e if e.is_connect() => TransportFailure::Connect,
            e if e.is_redirect() => TransportFailure::Redirect,
            e if e.is_body() => TransportFailure::Body,
            e if e.is_decode() => TransportFailure::Decode,
            e if e.is_upgrade() => TransportFailure::Upgrade,
            _ => TransportFailure::Request,
        };
        Self { kind }
    }
}

impl From<Error> for ResponseError {
    fn from(error: Error) -> Self {
        Self::Unreadable(TransportObservation::from(error).kind)
    }
}

/// Some rejected requests can carry a protocol answer. When its body cannot
/// be decoded, keep the diagnostic internally and project the HTTP status.
#[derive(Clone, Copy)]
pub(crate) struct RejectedResponse {
    request: ProviderRequest,
    answer: ProviderAnswer,
}

impl RejectedResponse {
    pub(super) fn failed(self, cause: impl Into<ResponseError>) -> NookError {
        ProviderOperationError::RejectedBody {
            request: self.request,
            answer: self.answer,
            source: cause.into(),
        }
        .into()
    }
}

pub(crate) trait ProviderRequestExt: Copy + Into<ProviderRequest> {
    fn failure(self, cause: ProviderFailureCause) -> NookError {
        NookError::from(ProviderFailure {
            request: self.into(),
            cause,
        })
    }

    fn answered(self, status: StatusCode) -> NookError {
        self.failure(ProviderFailureCause::Answered(status.into()))
    }

    fn protocol(self, violation: ProtocolViolation) -> NookError {
        self.failure(ProviderFailureCause::Protocol(violation))
    }

    fn malformed(self, defect: AnswerDefect) -> NookError {
        self.failure(ProviderFailureCause::MalformedAnswer(defect))
    }

    fn response_error(self, cause: impl Into<ResponseError>) -> NookError {
        ProviderOperationError::Response {
            request: self.into(),
            source: cause.into(),
        }
        .into()
    }

    fn rejected(self, status: StatusCode) -> RejectedResponse {
        RejectedResponse {
            request: self.into(),
            answer: status.into(),
        }
    }

    fn transport(self, error: Error) -> NookError {
        if let Some(status) = error.status() {
            return self.answered(status);
        }
        self.failure(ProviderFailureCause::Transport(
            TransportObservation::from(error).kind,
        ))
    }

    /// GitHub callers decide whether a missing path is expected and whether
    /// a conflict denotes an empty repository. Reject other failures before
    /// reading any body.
    async fn response_text(self, response: Response) -> Result<String, NookError> {
        let status = response.status();
        match status {
            StatusCode::NOT_FOUND | StatusCode::CONFLICT => response
                .text()
                .await
                .map_err(|error| self.rejected(status).failed(error)),
            success if success.is_success() => {
                let body = response
                    .bytes()
                    .await
                    .map_err(|error| self.response_error(error))?;
                String::from_utf8(body.to_vec())
                    .map_err(|error| self.response_error(error.utf8_error()))
            }
            other => Err(self.answered(other)),
        }
    }

    /// Use for endpoints where any success is accepted, before reading a body.
    async fn successful(self, request: RequestBuilder) -> Result<Response, NookError> {
        let response = request
            .send()
            .await
            .map_err(|error| self.transport(error))?;
        match response.status() {
            status if status.is_success() => Ok(response),
            status => Err(self.answered(status)),
        }
    }

    async fn decode<T: DeserializeOwned>(self, response: Response) -> Result<T, NookError> {
        let status = response.status();
        let failure = |cause: ResponseError| match status {
            success if success.is_success() => self.response_error(cause),
            rejected => self.rejected(rejected).failed(cause),
        };
        let bytes = response
            .bytes()
            .await
            .map_err(|source| failure(source.into()))?;
        serde_json::from_slice(&bytes).map_err(|source| failure(source.into()))
    }

    async fn json<T: DeserializeOwned>(self, request: RequestBuilder) -> Result<T, NookError> {
        self.decode(self.successful(request).await?).await
    }
}

impl ProviderRequestExt for DriveRequest {}

impl ProviderRequestExt for GitHubRequest {}

impl ProviderRequestExt for ICloudRequest {}

impl ProviderRequestExt for S3Request {}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::NookFailure;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn request_construction_does_not_expose_a_sensitive_url() -> anyhow::Result<()> {
        let Err(source) = reqwest::Client::new().get("relative/secret-url").build() else {
            anyhow::bail!("relative URL was accepted without a base")
        };
        let error = DriveRequest::About.transport(source);
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GoogleDrive(DriveRequest::About),
                cause: ProviderFailureCause::Transport(TransportFailure::Builder),
            })
        );
        assert!(!error.to_string().contains("secret-url"));
        Ok(())
    }

    #[wasm_bindgen_test]
    fn about_and_permissions_retain_their_own_http_answer() {
        for (operation, status) in [
            (DriveRequest::About, StatusCode::UNAUTHORIZED),
            (DriveRequest::PermissionCreate, StatusCode::FORBIDDEN),
            (
                DriveRequest::VaultFolderList,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ] {
            assert_eq!(
                NookFailure::from(&operation.answered(status)),
                NookFailure::Provider(ProviderFailure {
                    request: ProviderRequest::GoogleDrive(operation),
                    cause: ProviderFailureCause::Answered(status.into()),
                })
            );
        }
    }
}
