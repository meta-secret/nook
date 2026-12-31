//! Keep the request site attached from signing through the response body.
//! A denied request needs only the HTTP status. Its body may contain secrets.

use futures_util::{
    TryStreamExt,
    future::{Either, select},
};
use gloo_timers::future::TimeoutFuture;
use nook_core::{
    AnswerDefect, S3HeadBody, S3HeadPayload, S3HttpRequest, S3Request, S3RequestFailure,
    S3Response, S3SigningError,
};
use reqwest::{Client, Request, Response};

use crate::NookError;
use crate::storage::provider_request::ProviderRequestExt;

#[derive(Clone)]
pub(super) struct SignedRequest {
    operation: S3Request,
    pub(super) http: S3HttpRequest,
}

pub(super) trait SignedFor {
    fn signed_for(self, operation: S3Request) -> Result<SignedRequest, NookError>;
}

impl SignedFor for Result<S3HttpRequest, S3SigningError> {
    fn signed_for(self, operation: S3Request) -> Result<SignedRequest, NookError> {
        let http = self.map_err(|reason| NookError::S3Signing(operation, reason))?;
        Ok(SignedRequest { operation, http })
    }
}

pub(super) trait Classified<T> {
    fn at(self, operation: S3Request) -> Result<T, NookError>;
}

impl<T> Classified<T> for Result<T, S3RequestFailure> {
    fn at(self, operation: S3Request) -> Result<T, NookError> {
        self.map_err(|failure| NookError::S3Request {
            request: operation,
            failure,
        })
    }
}

struct ManifestDeadline(S3Request);

impl ManifestDeadline {
    async fn run<T>(
        self,
        future: impl Future<Output = Result<T, NookError>>,
    ) -> Result<T, NookError> {
        const TIMEOUT_MS: u32 = 3_000;
        let Self(operation) = self;
        match select(Box::pin(future), TimeoutFuture::new(TIMEOUT_MS)).await {
            Either::Left((result, _)) => result,
            Either::Right(_) => Err(NookError::S3Request {
                request: operation,
                failure: S3RequestFailure::HeadTimeout,
            }),
        }
    }
}

impl SignedRequest {
    pub(super) async fn execute(self) -> Result<Response, NookError> {
        let request =
            Request::try_from(self.http).map_err(|error| self.operation.transport(error))?;
        Client::new()
            .execute(request)
            .await
            .map_err(|error| self.operation.transport(error))
    }

    pub(super) async fn send(self) -> Result<S3Response, NookError> {
        let operation = self.operation;
        let response = self.execute().await?;
        let status = response.status();
        let body = match status.as_u16() {
            200..=299 => response
                .bytes()
                .await
                .map_err(|_| operation.malformed(AnswerDefect::Unreadable))?,
            _ => Vec::new().into(),
        };
        Ok(S3Response { status, body })
    }

    /// Reject an oversized response even when Content-Length is absent or inaccurate.
    pub(super) async fn receive_head(
        self,
        payload: S3HeadPayload,
    ) -> Result<S3Response, NookError> {
        let operation = self.operation;
        ManifestDeadline(operation)
            .run(async {
                let response = self.execute().await?;
                let status = response.status();
                let mut body = S3HeadBody::from(payload);
                if let 200..=299 = status.as_u16() {
                    let mut stream = response.bytes_stream();
                    while let Some(chunk) = stream
                        .try_next()
                        .await
                        .map_err(|_| operation.malformed(AnswerDefect::Unreadable))?
                    {
                        body = body.with_chunk(&chunk).at(operation)?;
                    }
                }
                Ok(S3Response {
                    status,
                    body: body.into(),
                })
            })
            .await
    }

    pub(super) async fn head_status(self) -> Result<S3Response, NookError> {
        ManifestDeadline(self.operation)
            .run(async {
                Ok(S3Response {
                    status: self.execute().await?.status(),
                    body: Vec::new().into(),
                })
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{
        NookFailure, ProviderAnswer, ProviderFailure, ProviderFailureCause, ProviderRequest,
        S3ObjectWrite,
    };
    use reqwest::StatusCode;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn refused_segment_upload_retains_operation_and_status() -> anyhow::Result<()> {
        let reply = S3Response {
            status: StatusCode::FORBIDDEN,
            body: Vec::new().into(),
        };
        let Err(error) = S3ObjectWrite::try_from(reply).at(S3Request::SegmentWrite) else {
            anyhow::bail!("denied upload was accepted");
        };
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::S3(S3Request::SegmentWrite),
                cause: ProviderFailureCause::Answered(ProviderAnswer::from(StatusCode::FORBIDDEN)),
            })
        );
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn an_unresponsive_publisher_releases_its_in_flight_operation() {
        use std::{future::pending, rc::Rc};
        let resource = Rc::new(());
        let retained = Rc::clone(&resource);
        let result = ManifestDeadline(S3Request::HeadPublish)
            .run(async move {
                pending::<()>().await;
                Ok(retained)
            })
            .await;
        assert!(matches!(
            result,
            Err(NookError::S3Request {
                request: S3Request::HeadPublish,
                failure: S3RequestFailure::HeadTimeout
            })
        ));
        assert_eq!(Rc::strong_count(&resource), 1);
    }
}
