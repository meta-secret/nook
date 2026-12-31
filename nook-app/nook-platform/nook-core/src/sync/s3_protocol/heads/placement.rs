#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! A vault may be shared by multiple keyrings, but has only one event log.
//! Race the first writer on one immutable key, independent of filing keyring.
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
use crate::{KeyringId, PlacedNamespace, VaultPlacement};

pub enum S3Placement {
    Keyring,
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
    #[serde(rename = "identity")]
    keyring: KeyringId,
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

/// A matching, canonical owner claim has been read. The signer still has
/// to target the same provider and DELETE must carry the exact listed tag.
pub struct S3VerifiedPlacementDelete {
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
            EventLogLocation::Keyring(_) => S3Placement::Keyring,
            EventLogLocation::Vault(store) => S3Placement::Vault(S3PlacementClaim {
                provider: Address::provider(self.connection),
                key: S3PlacementClaim::key(self.connection, store),
                record: Record {
                    version: Version::V1,
                    store: store.clone(),
                    keyring: self.placed.keyring().clone(),
                },
            }),
        }
    }
}

impl S3PlacementClaim {
    fn key(connection: &S3Connection, store: &StoreId) -> String {
        format!(
            "{}placements/{}.json",
            connection.keyring_folders_listing(),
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
            record.keyring,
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
            VaultPlacement::Filed(placed) if placed.keyring() == &self.record.keyring => Ok(()),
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

    pub fn verify(self, response: S3Response) -> Result<S3VerifiedPlacementDelete, S3SigningError> {
        self.claim
            .verify(response)
            .map_err(|_| S3SigningError::Unsignable)?;
        Ok(S3VerifiedPlacementDelete {
            claim: self.claim,
            validator: self.validator,
        })
    }
}

impl S3VerifiedPlacementDelete {
    pub fn delete(self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        signer.sign(
            Request::delete(self.claim.url(signer)?)
                .header(IF_MATCH, self.validator.0)
                .body(Bytes::new()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::{HeaderValue, StatusCode};
    use std::time::{Duration, UNIX_EPOCH};

    struct Fixture {
        connection: S3Connection,
        store: StoreId,
        placement: PlacedNamespace,
    }
    impl Fixture {
        fn new(keyring: &str) -> anyhow::Result<Self> {
            let store = StoreId::parse("store_abcdefghijk")?;
            Ok(Self {
                connection: S3Connection::fixture()?,
                placement: PlacedNamespace::vault(KeyringId::parse(keyring)?, store.clone()),
                store,
            })
        }

        fn claim(&self) -> anyhow::Result<S3PlacementClaim> {
            let namespace = S3HeadNamespace {
                connection: &self.connection,
                placed: &self.placement,
            };
            match namespace.placement() {
                S3Placement::Vault(claim) => Ok(claim),
                S3Placement::Keyring => anyhow::bail!("missing vault claim"),
            }
        }

        fn signer(&self) -> S3RequestSigner<'_> {
            S3RequestSigner {
                connection: &self.connection,
                time: UNIX_EPOCH + Duration::from_secs(1_793_484_445),
            }
        }

        fn stored(&self) -> anyhow::Result<S3Response> {
            Ok(S3Response {
                status: StatusCode::OK,
                body: self.claim()?.create(self.signer())?.into_body(),
            })
        }

        fn listing(key: &str) -> S3Response {
            S3Response {
                status: StatusCode::OK,
                body: Bytes::from(format!(
                    "<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>{key}</Key><ETag>&quot;v1&quot;</ETag></Contents></ListBucketResult>"
                )),
            }
        }
        fn removal(&self) -> anyhow::Result<S3PlacementDelete> {
            let claim = self.claim()?;
            let listing = Self::listing(&claim.listing().prefix);
            match claim.removal(listing)? {
                S3PlacementRemoval::Absent => anyhow::bail!("missing claim"),
                S3PlacementRemoval::Present(delete) => Ok(delete),
            }
        }
    }

    #[test]
    fn first_writers_share_one_claim_key_and_only_the_same_placement_can_retry()
    -> anyhow::Result<()> {
        let winner = Fixture::new("idn_abcdefghijk")?;
        let competing = Fixture::new("idn_lmnopqrstuv")?;
        let create = winner.claim()?.create(winner.signer())?;
        // The provider claim has a fixed byte representation across client releases.
        assert_eq!(
            create.body().as_ref(),
            br#"{"version":"V1","store":"store_abcdefghijk","identity":"idn_abcdefghijk"}"#
        );
        assert_eq!(
            create.uri(),
            competing.claim()?.create(competing.signer())?.uri()
        );
        assert!(
            create
                .uri()
                .path()
                .ends_with("/meta-secret-nook/placements/store_abcdefghijk.json")
        );
        assert_eq!(
            create.headers().get(IF_NONE_MATCH),
            Some(&HeaderValue::from_static("*"))
        );
        assert_eq!(
            S3PlacementClaim::lookup(winner.signer(), &winner.store)?.uri(),
            create.uri()
        );
        assert_eq!(
            S3PlacementClaim::resolve(&winner.store, winner.stored()?)?,
            VaultPlacement::Filed(winner.placement.clone())
        );
        winner.claim()?.verify(winner.stored()?)?;
        assert!(matches!(
            competing.claim()?.verify(winner.stored()?),
            Err(S3RequestFailure::ManifestRollback)
        ));
        assert!(
            S3PlacementClaim::resolve(&StoreId::parse("store_lmnopqrstuv")?, winner.stored()?)
                .is_err()
        );
        assert_eq!(
            S3PlacementClaim::resolve(
                &winner.store,
                S3Response {
                    status: StatusCode::NOT_FOUND,
                    body: Bytes::new()
                }
            )?,
            VaultPlacement::Unfiled
        );
        Ok(())
    }

    #[test]
    fn deletion_is_scoped_to_the_owner_and_version_read_and_absent_is_idempotent()
    -> anyhow::Result<()> {
        let owner = Fixture::new("idn_abcdefghijk")?;
        let other = Fixture::new("idn_lmnopqrstuv")?;
        let removal = owner.removal()?;
        let read = removal.read(owner.signer())?;
        let delete = removal.verify(owner.stored()?)?.delete(owner.signer())?;
        assert_eq!(read.uri(), delete.uri());
        for request in [read, delete] {
            assert_eq!(
                request.headers().get(IF_MATCH),
                Some(&HeaderValue::from_static("\"v1\""))
            );
        }
        assert!(owner.removal()?.verify(other.stored()?).is_err());
        let mut draft = crate::S3ConnectionDraft::fixture();
        draft.bucket = "another-bucket".to_owned();
        let foreign = S3Connection::try_from(draft)?;
        let verified = owner.removal()?.verify(owner.stored()?)?;
        assert!(matches!(
            verified.delete(S3RequestSigner {
                connection: &foreign,
                ..owner.signer()
            }),
            Err(S3SigningError::Unsignable)
        ));
        assert!(
            owner
                .claim()?
                .removal(Fixture::listing("../unrelated.json"))
                .is_err()
        );
        assert!(matches!(
            owner.claim()?.removal(S3Response {
                status: StatusCode::OK,
                body: Bytes::from_static(
                    b"<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>"
                )
            })?,
            S3PlacementRemoval::Absent
        ));
        Ok(())
    }
}
