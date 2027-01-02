//! A sealed cursor can identify a position, never authorize a read. Rebuild
//! record names from the independently admitted set and recheck the caller
//! before attaching this position to a live zone request.

use super::super::diagnostics::{CloudKitQuery, CloudKitRequest, ServerError};
use super::{
    DiscoveryState, ICloudDiscovery, ICloudEventStore, ICloudListing, ICloudLocation, RecordName,
    ZoneHistory, ZoneIndex,
};
use crate::NookError;
use crate::storage::icloud::{ICLOUD_CONTAINER_ID, ICLOUD_ENVIRONMENT};
use crate::storage::provider_request::{InventoryError, ProviderRequestExt};
use crate::storage::{ICloudResume, ResumeRevision};
use nook_core::ICloudRequest;
use nook_core::{
    EventId, EventLogLocation, ICloudShareRole, ICloudSharedTarget, PlacedNamespace,
    ProviderSecretText, Sha256Hex, VaultPlacement,
};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

#[derive(PartialEq, Eq)]
pub(super) enum ICloudCaller {
    Unidentified,
    Authenticated(Sha256Hex),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ICloudCheckpoint {
    target: ICloudSharedTarget,
    caller: Sha256Hex,
    scope: Sha256Hex,
    cursor: ProviderSecretText,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CallerResponse {
    Refused {
        #[serde(rename = "serverErrorCode")]
        code: ServerError,
    },
    Identified {
        users: [User; 1],
    },
    Unidentified {
        #[serde(rename = "users")]
        _users: [MissingCaller; 1],
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MissingCaller {}

#[derive(Deserialize)]
struct User {
    #[serde(rename = "userRecordName")]
    name: ProviderSecretText,
}

impl ICloudLocation<'_> {
    /// The caller endpoint is always in the container's public database,
    /// including when the requested record hierarchy is shared or private.
    async fn caller(&self, client: &Client) -> Result<ICloudCaller, NookError> {
        let endpoint = format!(
            "https://api.apple-cloudkit.com/database/1/{ICLOUD_CONTAINER_ID}/{ICLOUD_ENVIRONMENT}/public/users/caller"
        );
        let request = client.get(endpoint);
        #[cfg(target_arch = "wasm32")]
        let request = request.fetch_cache_no_store();
        let operation = ICloudRequest::AuthenticationCheck;
        let response = operation
            .send(request.query(&CloudKitQuery::from(self.token)))
            .await?;
        match response.status() {
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => {
                return Ok(ICloudCaller::Unidentified);
            }
            status if !status.is_success() => {
                return Err(operation.answered(status));
            }
            _ => {}
        }
        let user = match operation.decode::<CallerResponse>(response).await? {
            CallerResponse::Identified { users: [user] } => user,
            CallerResponse::Refused { code } => {
                return Err(operation.violation(code.into()));
            }
            // Without a stable keyring the session may still use the fresh
            // zone API, but no retained cursor is eligible for this caller.
            CallerResponse::Unidentified { .. } => return Ok(ICloudCaller::Unidentified),
        };
        if self.share.role == ICloudShareRole::Owner
            && user.name.expose() != self.share.owner_record_name
        {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(ICloudCaller::Authenticated(Sha256Hex::from_bytes(
            user.name.expose().as_bytes(),
        )))
    }

    pub(super) async fn authorized_index(
        &self,
        client: &Client,
        location: &EventLogLocation,
        prior: ICloudDiscovery,
    ) -> Result<ZoneIndex, NookError> {
        match prior.0 {
            DiscoveryState::Transient => Ok(ZoneIndex::start(&self.share, location, prior)),
            DiscoveryState::Restored(index) => {
                if self.share.as_ref() != &index.target || &index.location != location {
                    return Err(NookError::CloudInventoryConflict);
                }
                match self.caller(client).await? {
                    ICloudCaller::Unidentified => Ok(ZoneIndex::start(
                        &self.share,
                        location,
                        ICloudDiscovery::default(),
                    )),
                    caller @ ICloudCaller::Authenticated(_) if caller == index.caller => Ok(*index),
                    caller @ ICloudCaller::Authenticated(_) => {
                        // Another participant may be independently authorized
                        // for this share. Never send the previous user's token.
                        let mut fresh =
                            ZoneIndex::start(&self.share, location, ICloudDiscovery::default());
                        fresh.caller = caller;
                        Ok(fresh)
                    }
                }
            }
            DiscoveryState::Current(_) | DiscoveryState::Cold => {
                let mut index = ZoneIndex::start(&self.share, location, prior);
                if index.since.is_full() {
                    index.caller = self.caller(client).await?;
                }
                Ok(index)
            }
        }
    }
}

impl ICloudCheckpoint {
    fn scope(
        target: &ICloudSharedTarget,
        placed: &PlacedNamespace,
        ids: &BTreeSet<EventId>,
    ) -> Result<Sha256Hex, NookError> {
        let encoding = serde_json::to_vec(&(
            ICLOUD_CONTAINER_ID,
            ICLOUD_ENVIRONMENT,
            target,
            placed.cloudkit_tag(),
            ids,
        ))
        .map_err(InventoryError::Encoding)?;
        Ok(Sha256Hex::from_bytes(&encoding))
    }
}

impl ICloudDiscovery {
    /// A one-shot listing or deletion never saves a cursor.
    pub(in crate::storage::icloud) fn transient() -> Self {
        Self(DiscoveryState::Transient)
    }

    /// Coalesce unchanged checkpoints without reconstructing the ID set.
    pub(crate) fn revision(&self) -> ResumeRevision {
        let DiscoveryState::Current(index) = &self.0 else {
            return ResumeRevision::Cold;
        };
        let (ICloudCaller::Authenticated(caller), ZoneHistory::Since(cursor)) =
            (&index.caller, &index.since)
        else {
            return ResumeRevision::Cold;
        };
        let mut input = Zeroizing::new(caller.as_str().as_bytes().to_vec());
        input.extend_from_slice(cursor.expose().as_bytes());
        ResumeRevision::Available(Sha256Hex::from_bytes(&input))
    }

    pub(crate) fn checkpoint(&self) -> Result<ICloudResume, NookError> {
        let DiscoveryState::Current(index) = &self.0 else {
            return Ok(ICloudResume::Cold);
        };
        let (ICloudCaller::Authenticated(caller), ZoneHistory::Since(cursor)) =
            (&index.caller, &index.since)
        else {
            return Ok(ICloudResume::Cold);
        };
        let current = ICloudListing::try_from(index.as_ref())?;
        let VaultPlacement::Filed(placed) = current.placement else {
            return Ok(ICloudResume::Cold);
        };
        Ok(ICloudResume::Available(ICloudCheckpoint {
            scope: ICloudCheckpoint::scope(&index.target, &placed, &current.ids)?,
            target: index.target.clone(),
            caller: caller.clone(),
            cursor: cursor.clone(),
        }))
    }

    pub(crate) fn restore(
        checkpoint: ICloudCheckpoint,
        placed: &PlacedNamespace,
        ids: &BTreeSet<EventId>,
    ) -> Result<Self, NookError> {
        if checkpoint
            .target
            .zone_name
            .parse::<super::ReservedZone>()
            .is_ok()
            || checkpoint.scope != ICloudCheckpoint::scope(&checkpoint.target, placed, ids)?
        {
            return Err(NookError::CloudInventoryConflict);
        }
        let tag = placed.cloudkit_tag();
        let records = ids
            .iter()
            .map(|id| {
                (
                    RecordName(ICloudEventStore::icloud_event_record_name(&tag, id)),
                    id.clone(),
                )
            })
            .collect();
        Ok(Self(DiscoveryState::Restored(Box::new(ZoneIndex {
            target: checkpoint.target,
            location: placed.location().clone(),
            since: ZoneHistory::Since(checkpoint.cursor),
            caller: ICloudCaller::Authenticated(checkpoint.caller),
            records: BTreeMap::from([(placed.clone(), records)]),
        }))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{KeyringId, StoreId};
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test;

    struct Fixture {
        share: ICloudSharedTarget,
        placed: PlacedNamespace,
        ids: BTreeSet<EventId>,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                share: ICloudSharedTarget::new(
                    ICloudShareRole::Participant,
                    "zone",
                    "owner",
                    "root",
                    "guid",
                )?,
                placed: PlacedNamespace::vault(
                    KeyringId::parse("idn_abcdefghijk")?,
                    StoreId::parse("store_abcdefghijk")?,
                ),
                ids: BTreeSet::from([EventId::parse(
                    "sha256u:ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0",
                )?]),
            })
        }

        fn checkpoint(&self) -> anyhow::Result<ICloudCheckpoint> {
            Ok(ICloudCheckpoint {
                target: self.share.clone(),
                caller: Sha256Hex::from_bytes(b"caller-91"),
                scope: ICloudCheckpoint::scope(&self.share, &self.placed, &self.ids)?,
                cursor: ProviderSecretText::try_from("prior-position".to_owned())?,
            })
        }

        fn restored(&self) -> anyhow::Result<ICloudDiscovery> {
            let encoded = serde_json::to_vec(&self.checkpoint()?)?;
            Ok(ICloudDiscovery::restore(
                serde_json::from_slice(&encoded)?,
                &self.placed,
                &self.ids,
            )?)
        }
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn checkpoint_binds_placement_and_inventory_and_requires_live_verification()
    -> anyhow::Result<()> {
        let f = Fixture::new()?;
        assert!(ICloudDiscovery::restore(f.checkpoint()?, &f.placed, &BTreeSet::new()).is_err());
        let other = PlacedNamespace::from(f.placed.keyring().clone());
        assert!(ICloudDiscovery::restore(f.checkpoint()?, &other, &f.ids).is_err());
        let mut scope = f.checkpoint()?;
        scope.target.root_record_name = "new-root".into();
        assert!(ICloudDiscovery::restore(scope, &f.placed, &f.ids).is_err());
        let restored = f.restored()?;
        assert!(matches!(restored.revision(), ResumeRevision::Cold));
        assert!(matches!(restored.checkpoint()?, ICloudResume::Cold));
        let DiscoveryState::Restored(index) = restored.0 else {
            anyhow::bail!("missing provisional zone")
        };
        assert!(
            serde_json::to_string(&super::super::ChangesRequest::from(index.as_ref()))?
                .contains(r#""syncToken":"prior-position""#)
        );
        assert_eq!(ICloudListing::try_from(index.as_ref())?.ids, f.ids);
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    impl Fixture {
        fn caller() -> crate::storage::fetch_stub::FetchRoute {
            crate::storage::fetch_stub::FetchRoute::ok(
                "GET",
                "/public/users/caller",
                r#"{"users":[{"userRecordName":"caller-91"}]}"#,
            )
        }

        fn empty() -> crate::storage::fetch_stub::FetchRoute {
            crate::storage::fetch_stub::FetchRoute::ok(
                "POST",
                "/shared/changes/zone",
                r#"{"zones":[{"zoneID":{"zoneName":"zone","ownerRecordName":"owner"},"syncToken":"position","moreComing":false,"records":[]}]}"#,
            )
        }

        async fn refresh(
            &self,
            discovery: &mut ICloudDiscovery,
        ) -> Result<super::super::ICloudListing, NookError> {
            let token = ProviderSecretText::try_from("synthetic-web-auth".to_owned())?;
            ICloudLocation {
                token: &token,
                share: std::borrow::Cow::Borrowed(&self.share),
            }
            .discover(super::super::ICloudDiscoveryRequest {
                location: self.placed.location(),
                discovery,
            })
            .await
        }
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn resume_checks_the_caller_once_and_always_fetches_deltas() -> anyhow::Result<()> {
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        let f = Fixture::new()?;
        let mut discovery = f.restored()?;
        let stub = FetchStub::install(vec![Fixture::caller(), Fixture::empty(), Fixture::empty()])?;
        assert_eq!(f.refresh(&mut discovery).await?.ids, f.ids);
        let revision = discovery.revision();
        assert!(matches!(revision, ResumeRevision::Available(_)));
        assert_eq!(f.refresh(&mut discovery).await?.ids, f.ids);
        assert!(discovery.revision() == revision);
        let ICloudResume::Available(checkpoint) = discovery.checkpoint()? else {
            anyhow::bail!("checkpoint not available")
        };
        let body = serde_json::to_string(&checkpoint)?;
        assert!(!body.contains("synthetic-web-auth"));
        assert!(!body.contains("caller-91"));
        assert_eq!(checkpoint.cursor.expose(), "position");
        assert_eq!(stub.calls().len(), 3);
        assert!(
            stub.calls()
                .iter()
                .all(|call| !call.contains("records/query"))
        );
        drop(stub);

        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "GET",
                "/public/users/caller",
                r#"{"users":[{"userRecordName":"different"}]}"#,
            ),
            Fixture::empty(),
        ])?;
        let mut changed = f.restored()?;
        assert!(f.refresh(&mut changed).await?.ids.is_empty());
        assert_eq!(stub.calls().len(), 2);
        assert!(changed.revision() != revision);
        drop(stub);

        let stub = FetchStub::install(vec![
            Fixture::caller(),
            FetchRoute::failing("POST", "/shared/changes/zone", 403),
        ])?;
        let mut denied = f.restored()?;
        assert!(f.refresh(&mut denied).await.is_err());
        assert!(matches!(denied.0, DiscoveryState::Cold));
        assert_eq!(stub.calls().len(), 2);
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn expired_or_unprovable_positions_cannot_supply_missing_ids() -> anyhow::Result<()> {
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        let f = Fixture::new()?;
        let mut restored = f.restored()?;
        let stub = FetchStub::install(vec![
            Fixture::caller(),
            FetchRoute::ok(
                "POST",
                "/shared/changes/zone",
                r#"{"zones":[{"serverErrorCode":"CHANGE_TOKEN_EXPIRED"}]}"#,
            ),
            Fixture::empty(),
        ])?;
        assert!(f.refresh(&mut restored).await?.ids.is_empty());
        assert_eq!(stub.calls().len(), 3);
        drop(stub);
        let stub = FetchStub::install(vec![
            FetchRoute::ok("GET", "/public/users/caller", r#"{"users":[{}]}"#),
            Fixture::empty(),
        ])?;
        let mut unidentified = f.restored()?;
        assert!(f.refresh(&mut unidentified).await?.ids.is_empty());
        assert!(matches!(unidentified.checkpoint()?, ICloudResume::Cold));
        assert_eq!(stub.calls().len(), 2);
        drop(stub);
        let stub = FetchStub::install(vec![FetchRoute::ok(
            "GET",
            "/public/users/caller",
            "invalid",
        )])?;
        let mut malformed = f.restored()?;
        let Err(nook_core::NookFailure::Provider(failure)) = f
            .refresh(&mut malformed)
            .await
            .map_err(|error| nook_core::NookFailure::from(&error))
        else {
            anyhow::bail!("malformed caller response did not stop discovery");
        };
        assert_eq!(
            failure.request,
            nook_core::ProviderRequest::ICloud(ICloudRequest::AuthenticationCheck)
        );
        assert_eq!(
            failure.cause,
            nook_core::ProviderFailureCause::MalformedAnswer(
                nook_core::AnswerDefect::UnexpectedShape
            )
        );
        assert_eq!(stub.calls().len(), 1);
        Ok(())
    }
}
