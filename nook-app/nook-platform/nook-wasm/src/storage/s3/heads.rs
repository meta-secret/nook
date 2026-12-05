//! Optional interactive probes. No marker read or write replaces an event operation.
use futures_util::{
    TryStreamExt,
    future::{Either, select},
};
use gloo_timers::future::TimeoutFuture;
use nook_core::{
    EventId, S3HeadNamespace, S3HeadPayload, S3HttpRequest, S3RequestFailure, S3Response,
};
use std::collections::BTreeSet;

use super::{S3EventStore, S3HeadPublication, S3PublisherHeads, S3Storage};
use crate::NookError;

impl S3Storage<'_> {
    /// Drop the in-flight fetch (including its abort guard) on expiry. One
    /// deadline covers the whole batch, irrespective of publisher count.
    async fn bounded_hint<T>(
        operation: impl Future<Output = Result<T, NookError>>,
    ) -> Result<T, NookError> {
        const TIMEOUT_MS: u32 = 3_000;
        match select(Box::pin(operation), TimeoutFuture::new(TIMEOUT_MS)).await {
            Either::Left((result, _)) => result,
            Either::Right(_) => Err(S3RequestFailure::HeadTimeout.into()),
        }
    }

    /// Abort an oversized response even when Content-Length is absent or inaccurate.
    async fn receive_head(
        request: S3HttpRequest,
        payload: S3HeadPayload,
    ) -> Result<S3Response, NookError> {
        let response = Self::execute(request).await?;
        let status = response.status();
        let mut body = Vec::new();
        if status.is_success() {
            let mut stream = response.bytes_stream();
            while let Some(chunk) = stream
                .try_next()
                .await
                .map_err(|error| NookError::Network(error.without_url()))?
            {
                payload.check_chunk(&body, &chunk)?;
                body.extend_from_slice(&chunk);
            }
        }
        Ok(S3Response {
            status,
            body: body.into(),
        })
    }

    /// Neither PUT nor DELETE needs an untrusted response body.
    async fn head_status(request: S3HttpRequest) -> Result<S3Response, NookError> {
        Ok(S3Response {
            status: Self::execute(request).await?.status(),
            body: Vec::new().into(),
        })
    }
}

impl S3EventStore<'_> {
    fn head_namespace(&self) -> S3HeadNamespace<'_> {
        S3HeadNamespace {
            connection: self.storage.connection,
            placed: self.placed,
        }
    }

    pub(crate) fn matches_scope(&self, prior: &S3PublisherHeads) -> bool {
        self.head_namespace().matches_scope(prior)
    }

    pub(crate) async fn publisher_heads(&self) -> Result<S3PublisherHeads, NookError> {
        S3Storage::bounded_hint(self.list_heads()).await
    }

    async fn list_heads(&self) -> Result<S3PublisherHeads, NookError> {
        let namespace = self.head_namespace();
        let request = self.storage.signer().list_objects(&namespace.listing())?;
        Ok(namespace.inventory(S3Storage::receive_head(request, S3HeadPayload::Listing).await?)?)
    }

    pub(crate) async fn read_changed(
        &self,
        latest: &S3PublisherHeads,
        previous: &S3PublisherHeads,
    ) -> Result<BTreeSet<EventId>, NookError> {
        S3Storage::bounded_hint(async {
            let mut candidates = Vec::new();
            for marker in self.head_namespace().changed(latest, previous)? {
                let request = marker.read(self.storage.signer())?;
                candidates = marker.collect(
                    S3Storage::receive_head(request, S3HeadPayload::Marker).await?,
                    candidates,
                )?;
            }
            Ok(candidates.into_iter().collect())
        })
        .await
    }

    pub(crate) async fn publish_head(
        &self,
        request: S3HeadPublication<'_>,
    ) -> Result<(), NookError> {
        let put = self.storage.signer().publish_head(self.placed, request)?;
        S3Storage::bounded_hint(S3Storage::head_status(put))
            .await?
            .into_head_publication()?;
        Ok(())
    }

    pub(super) async fn remove_heads(&self) -> Result<(), NookError> {
        S3Storage::bounded_hint(async {
            let current = self.list_heads().await?;
            let mut result = Ok(());
            for marker in self.head_namespace().removal(&current)? {
                let request = marker.delete(self.storage.signer())?;
                let deletion = S3Storage::head_status(request).await.and_then(|reply| {
                    reply
                        .into_object_deletion()
                        .map(drop)
                        .map_err(NookError::from)
                });
                result = result.and(deletion);
            }
            result
        })
        .await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use std::{future::pending, rc::Rc};

    use super::{NookError, S3RequestFailure, S3Storage};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn an_unresponsive_publisher_releases_its_in_flight_operation() {
        let resource = Rc::new(());
        let retained = Rc::clone(&resource);
        let result = S3Storage::bounded_hint(async move {
            pending::<()>().await;
            Ok(retained)
        })
        .await;
        assert!(matches!(
            result,
            Err(NookError::S3Request(S3RequestFailure::HeadTimeout))
        ));
        assert_eq!(Rc::strong_count(&resource), 1);
    }
}
