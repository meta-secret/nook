//! A vault has one deterministic owner claim, independent of publisher.
//! Retrying an interrupted bootstrap must prove the same placement.
use super::transport::{Classified, SignedFor, SignedRequest};
use super::{S3EventStore, S3Storage};
use crate::NookError;
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{
    S3HeadNamespace, S3HeadPayload, S3ListObjects, S3ObjectWrite, S3Placement, S3PlacementClaim,
    S3PlacementRemoval, S3Request, S3RequestFailure, S3VerifiedPlacementDelete, StoreId,
    VaultPlacement,
};
use reqwest::StatusCode;

pub(super) enum PlacementRemoval {
    KeyringLog,
    Vault(Box<SignedRequest>),
}

impl S3Storage<'_> {
    pub(crate) async fn vault_placement(
        &self,
        store: &StoreId,
    ) -> Result<VaultPlacement, NookError> {
        let request =
            S3PlacementClaim::lookup(self.signer(), store).signed_for(S3Request::PlacementRead)?;
        let response = request.receive_head(S3HeadPayload::Marker).await?;
        S3PlacementClaim::resolve(store, response).at(S3Request::PlacementRead)
    }
}

impl S3EventStore<'_> {
    pub(super) async fn verify_placement(&self) -> Result<(), NookError> {
        if let S3Placement::Vault(claim) = S3Placement::from(S3HeadNamespace::from(self)) {
            let request = claim
                .read(self.storage.signer())
                .signed_for(S3Request::PlacementRead)?;
            claim
                .verify(request.receive_head(S3HeadPayload::Marker).await?)
                .at(S3Request::PlacementRead)?;
        }
        Ok(())
    }

    pub(super) async fn ensure_placement(&self) -> Result<(), NookError> {
        let S3Placement::Vault(claim) = S3Placement::from(S3HeadNamespace::from(self)) else {
            return Ok(());
        };
        let get = claim
            .read(self.storage.signer())
            .signed_for(S3Request::PlacementRead)?;
        let response = get.receive_head(S3HeadPayload::Marker).await?;
        if response.status != StatusCode::NOT_FOUND {
            claim.verify(response).at(S3Request::PlacementRead)?;
            return Ok(());
        }
        for _ in 0..3 {
            let response = claim
                .create(self.storage.signer())
                .signed_for(S3Request::PlacementWrite)?
                .head_status()
                .await?;
            if response.status == StatusCode::CONFLICT {
                continue;
            }
            if S3ObjectWrite::try_from(response).at(S3Request::PlacementWrite)?
                == S3ObjectWrite::AlreadyExists
            {
                let get = claim
                    .read(self.storage.signer())
                    .signed_for(S3Request::PlacementRead)?;
                claim
                    .verify(get.receive_head(S3HeadPayload::Marker).await?)
                    .at(S3Request::PlacementRead)?;
            }
            return Ok(());
        }
        Err(NookError::S3Request {
            request: S3Request::PlacementWrite,
            failure: S3RequestFailure::ManifestConflict,
        })
    }

    pub(super) async fn placement_removal(&self) -> Result<PlacementRemoval, NookError> {
        let S3Placement::Vault(claim) = S3Placement::from(S3HeadNamespace::from(self)) else {
            return Ok(PlacementRemoval::KeyringLog);
        };
        let request = self
            .storage
            .signer()
            .list_objects(&S3ListObjects::from(&claim))
            .signed_for(S3Request::ObjectList)?;
        let listing = request.receive_head(S3HeadPayload::Listing).await?;
        let S3PlacementRemoval::Present(removal) =
            claim.removal(listing).at(S3Request::ObjectList)?
        else {
            return Err(NookError::S3Request {
                request: S3Request::ObjectList,
                failure: S3RequestFailure::ManifestRollback,
            });
        };
        let read = removal
            .read(self.storage.signer())
            .map_err(|reason| NookError::S3Signing {
                request: S3Request::PlacementRead,
                reason,
            })?;
        let answer = read
            .receive(async |request| {
                let get = Ok(request).signed_for(S3Request::PlacementRead)?;
                let response = get.receive_head(S3HeadPayload::Marker).await?;
                if !response.status.is_success() {
                    return Err(S3Request::PlacementRead.answered(response.status));
                }
                Ok(response)
            })
            .await?;
        Ok(PlacementRemoval::Vault(Box::new(
            S3VerifiedPlacementDelete::try_from(answer)
                .and_then(S3VerifiedPlacementDelete::delete)
                .signed_for(S3Request::ObjectDelete)?,
        )))
    }
}
