//! A vault has one deterministic owner claim, independent of publisher.
//! Retrying an interrupted bootstrap must prove the same placement.
use super::{S3EventStore, S3Storage};
use crate::NookError;
use nook_core::{
    S3HeadPayload, S3ObjectWrite, S3Placement, S3PlacementClaim, S3PlacementRemoval,
    S3RequestFailure, StoreId, VaultPlacement,
};
use reqwest::StatusCode;

impl S3Storage<'_> {
    pub(crate) async fn vault_placement(
        &self,
        store: &StoreId,
    ) -> Result<VaultPlacement, NookError> {
        let request = S3PlacementClaim::lookup(self.signer(), store)?;
        let response = Self::receive_head(request, S3HeadPayload::Marker).await?;
        Ok(S3PlacementClaim::resolve(store, response)?)
    }
}

impl S3EventStore<'_> {
    pub(super) async fn ensure_placement(&self) -> Result<(), NookError> {
        let S3Placement::Vault(claim) = self.head_namespace().placement() else {
            return Ok(());
        };
        for _ in 0..3 {
            let response = S3Storage::head_status(claim.create(self.storage.signer())?).await?;
            if response.status == StatusCode::CONFLICT {
                continue;
            }
            if response.into_object_write()? == S3ObjectWrite::AlreadyExists {
                let get = claim.read(self.storage.signer())?;
                claim.verify(S3Storage::receive_head(get, S3HeadPayload::Marker).await?)?;
            }
            return Ok(());
        }
        Err(S3RequestFailure::ManifestConflict.into())
    }

    pub(super) async fn remove_placement(&self) -> Result<(), NookError> {
        let S3Placement::Vault(claim) = self.head_namespace().placement() else {
            return Ok(());
        };
        let request = self.storage.signer().list_objects(&claim.listing())?;
        let listing = S3Storage::receive_head(request, S3HeadPayload::Listing).await?;
        let S3PlacementRemoval::Present(removal) = claim.removal(listing)? else {
            return Ok(());
        };
        let get = removal.read(self.storage.signer())?;
        let proof = S3Storage::receive_head(get, S3HeadPayload::Marker).await?;
        let delete = removal.delete(self.storage.signer(), proof)?;
        S3Storage::head_status(delete)
            .await?
            .into_object_deletion()?;
        Ok(())
    }
}
