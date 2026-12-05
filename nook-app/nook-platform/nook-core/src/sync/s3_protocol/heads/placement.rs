#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! A vault may be shared by multiple identities, but has only one event log.
//! Race the first writer on one immutable key, independent of filing identity.
//! This record establishes a path, never authority to read or publish an event.
use bytes::Bytes;
use http::Request;
use http::header::{IF_MATCH, IF_NONE_MATCH};
use quick_xml::de;
use serde::{Deserialize, Serialize};

use super::{
    Address, DigestKey, EventLogLocation, S3Connection, S3HeadNamespace, S3HeadPayload,
    S3HttpRequest, S3ListObjects, S3ListPage, S3RequestFailure, S3RequestSigner, S3Response,
    S3SigningError, StoreId, Validator, Version,
};
use crate::{IdentityId, PlacedNamespace, VaultPlacement};

pub enum S3Placement {
    Identity,
    Vault(S3PlacementClaim),
}

pub struct S3PlacementClaim {
    provider: DigestKey,
    key: String,
    record: Record,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: Version,
    store: StoreId,
    identity: IdentityId,
}

pub enum S3PlacementRemoval {
    Absent,
    Present(S3PlacementDelete),
}

/// The exact entity tag obtained before the conditional GET and DELETE.
pub struct S3PlacementDelete {
    claim: S3PlacementClaim,
    validator: Validator,
}

#[derive(Deserialize)]
struct Listing {
    #[serde(rename = "IsTruncated")]
    truncated: bool,
    #[serde(rename = "Contents", default)]
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "Key")]
    key: String,
    #[serde(rename = "ETag")]
    tag: String,
}

impl S3HeadNamespace<'_> {
    #[must_use]
    pub fn placement(self) -> S3Placement {
        match self.placed.location() {
            EventLogLocation::Identity(_) => S3Placement::Identity,
            EventLogLocation::Vault(store) => S3Placement::Vault(S3PlacementClaim {
                provider: Address::provider(self.connection),
                key: S3PlacementClaim::key(self.connection, store),
                record: Record {
                    version: Version::V1,
                    store: store.clone(),
                    identity: self.placed.identity().clone(),
                },
            }),
        }
    }
}

impl S3PlacementClaim {
    fn key(connection: &S3Connection, store: &StoreId) -> String {
        format!(
            "{}placements/{}.json",
            connection.identity_folders_listing(),
            store.as_str()
        )
    }

    fn url(&self, signer: S3RequestSigner<'_>) -> Result<String, S3SigningError> {
        if Address::provider(signer.connection) != self.provider {
            return Err(S3SigningError::Unsignable);
        }
        Ok(signer.key_url(&self.key))
    }

    pub fn lookup(
        signer: S3RequestSigner<'_>,
        store: &StoreId,
    ) -> Result<S3HttpRequest, S3SigningError> {
        signer.sign(
            Request::get(signer.key_url(&Self::key(signer.connection, store))).body(Bytes::new()),
        )
    }

    pub fn resolve(
        store: &StoreId,
        response: S3Response,
    ) -> Result<VaultPlacement, S3RequestFailure> {
        if response.status.as_u16() == 404 {
            return Ok(VaultPlacement::Unfiled);
        }
        let body = response.successful_body()?;
        S3HeadPayload::Marker.check_chunk(&[], &body)?;
        let record: Record =
            serde_json::from_slice(&body).map_err(|_| S3RequestFailure::MalformedResponse)?;
        if record.store != *store
            || serde_json::to_vec(&record).map_err(|_| S3RequestFailure::MalformedResponse)?
                != body.as_ref()
        {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(VaultPlacement::Filed(PlacedNamespace::vault(
            record.identity,
            record.store,
        )))
    }

    pub fn create(&self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        let bytes = serde_json::to_vec(&self.record).map_err(|_| S3SigningError::Unsignable)?;
        signer.sign(
            Request::put(self.url(signer)?)
                .header(IF_NONE_MATCH, "*")
                .body(Bytes::from(bytes)),
        )
    }

    pub fn read(&self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        signer.sign(Request::get(self.url(signer)?).body(Bytes::new()))
    }

    pub fn verify(&self, response: S3Response) -> Result<(), S3RequestFailure> {
        match Self::resolve(&self.record.store, response)? {
            VaultPlacement::Filed(placed) if placed.identity() == &self.record.identity => Ok(()),
            VaultPlacement::Filed(_) | VaultPlacement::Unfiled => {
                Err(S3RequestFailure::ManifestRollback)
            }
        }
    }

    #[must_use]
    pub fn listing(&self) -> S3ListObjects {
        S3ListObjects {
            prefix: self.key.clone(),
            page: S3ListPage::First,
        }
    }

    pub fn removal(self, response: S3Response) -> Result<S3PlacementRemoval, S3RequestFailure> {
        let body = response.successful_body()?;
        S3HeadPayload::Listing.check_chunk(&[], &body)?;
        let mut listing: Listing =
            de::from_reader(body.as_ref()).map_err(|_| S3RequestFailure::MalformedResponse)?;
        if listing.truncated || listing.entries.len() > 1 {
            return Err(S3RequestFailure::MalformedResponse);
        }
        match listing.entries.pop() {
            None => Ok(S3PlacementRemoval::Absent),
            Some(entry) if entry.key == self.key => {
                Ok(S3PlacementRemoval::Present(S3PlacementDelete {
                    claim: self,
                    validator: Validator::try_from(entry.tag)?,
                }))
            }
            Some(_) => Err(S3RequestFailure::MalformedResponse),
        }
    }
}

impl S3PlacementDelete {
    pub fn read(&self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        signer.sign(
            Request::get(self.claim.url(signer)?)
                .header(IF_MATCH, self.validator.0.as_str())
                .body(Bytes::new()),
        )
    }

    pub fn delete(
        self,
        signer: S3RequestSigner<'_>,
        response: S3Response,
    ) -> Result<S3HttpRequest, S3SigningError> {
        self.claim
            .verify(response)
            .map_err(|_| S3SigningError::Unsignable)?;
        signer.sign(
            Request::delete(self.claim.url(signer)?)
                .header(IF_MATCH, self.validator.0)
                .body(Bytes::new()),
        )
    }
}
