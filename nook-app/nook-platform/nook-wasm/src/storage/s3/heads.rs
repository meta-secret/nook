//! Optional interactive probes. No marker read or write replaces an event operation.
use nook_core::{EventId, S3HeadNamespace};
use std::collections::BTreeSet;

use super::{S3EventStore, S3HeadPublication, S3PublisherHeads, S3Storage};
use crate::NookError;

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
        let namespace = self.head_namespace();
        let request = self.storage.signer().list_objects(&namespace.listing())?;
        Ok(namespace.inventory(S3Storage::send(request).await?)?)
    }

    pub(crate) async fn read_changed(
        &self,
        latest: &S3PublisherHeads,
        previous: &S3PublisherHeads,
    ) -> Result<BTreeSet<EventId>, NookError> {
        let mut candidates = BTreeSet::new();
        for marker in self.head_namespace().changed(latest, previous)? {
            let request = marker.read(self.storage.signer())?;
            candidates = marker.collect(S3Storage::send(request).await?, candidates)?;
        }
        Ok(candidates)
    }

    pub(crate) async fn publish_head(
        &self,
        request: S3HeadPublication<'_>,
    ) -> Result<(), NookError> {
        let put = self.storage.signer().publish_head(self.placed, request)?;
        S3Storage::send(put).await?.into_head_publication()?;
        Ok(())
    }
}
