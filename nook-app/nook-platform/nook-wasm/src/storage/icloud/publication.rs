//! Fresh discovery fences immutable creates. Only a checked replay of the
//! submitted bytes may appear remotely before the manager admits it.

use std::borrow::Cow;
use std::collections::BTreeSet;

use super::diagnostics::CloudKitRequest;
use super::event_write::CloudKitWrite;
use nook_core::{EventId, ICloudRequest, ICloudViolation, VaultPlacement};

use super::{
    ICLOUD_CONTAINER_ID, ICLOUD_ENVIRONMENT, ICloudDiscovery, ICloudDiscoveryRequest,
    ICloudEventStore, ICloudLocation,
};
use crate::NookError;
use crate::storage::checked_event_write::CheckedEventWrite;
use crate::storage::remote_event::ConfirmedHistory;

pub(crate) struct ICloudPublication<'a> {
    pub(crate) events: &'a [CheckedEventWrite<'a>],
    pub(crate) approved: &'a BTreeSet<EventId>,
    pub(crate) discovery: &'a mut ICloudDiscovery,
}

/// Stable, credential-free scope for the manager's denial-only floor.
pub(crate) struct ICloudFloorRef {
    pub(crate) target: String,
}

impl TryFrom<&ICloudLocation<'_>> for ICloudFloorRef {
    type Error = NookError;

    fn try_from(location: &ICloudLocation<'_>) -> Result<Self, Self::Error> {
        let target = serde_json::to_string(&(
            "icloud",
            ICLOUD_CONTAINER_ID,
            ICLOUD_ENVIRONMENT,
            location.share.as_ref(),
        ))
        .map_err(|_| ICloudRequest::ZoneLookup.violation(ICloudViolation::InvalidShareScope))?;
        Ok(Self { target })
    }
}

impl ICloudEventStore<'_> {
    pub(crate) async fn publish_events(
        &self,
        request: ICloudPublication<'_>,
    ) -> Result<ConfirmedHistory, NookError> {
        let confirmation = self.pending_publication(&request)?;
        let ICloudPublication {
            events,
            approved,
            discovery,
        } = request;
        let location = self.placed.location();
        let writes = events
            .iter()
            .map(|event| self.bind(event))
            .collect::<Result<Vec<_>, _>>()?;
        let submitted = writes
            .iter()
            .map(CloudKitWrite::event_id)
            .collect::<BTreeSet<_>>();
        if submitted.len() != events.len() {
            return Err(NookError::CloudInventoryConflict);
        }
        let cloud = ICloudLocation {
            token: self.web_auth_token,
            share: Cow::Borrowed(self.target),
        };
        let current = cloud
            .discover(ICloudDiscoveryRequest {
                location,
                discovery,
            })
            .await?;
        if matches!(&current.placement, VaultPlacement::Filed(placed) if placed != self.placed)
            || !approved.is_subset(&current.ids)
            || current
                .ids
                .difference(approved)
                .any(|id| !submitted.contains(id))
        {
            return Err(NookError::CloudInventoryConflict);
        }
        // Validate every replay before creating anything. A partial previous
        // attempt can only be resumed with the exact same checked events.
        let (replays, creates): (Vec<_>, Vec<_>) = writes
            .into_iter()
            .partition(|write| current.ids.contains(write.event_id()));
        for replay in replays {
            replay.confirm().await?;
        }
        for addition in creates {
            addition.create().await?;
        }
        // Do not advance a cursor from a modify acknowledgement. Drain the
        // feed again to detect concurrent publication and revoked access.
        let after = cloud
            .discover(ICloudDiscoveryRequest {
                location,
                discovery,
            })
            .await?;
        match after.placement {
            VaultPlacement::Filed(placed) if &placed == self.placed => {
                confirmation.confirm(after.ids)
            }
            _ => Err(NookError::CloudInventoryConflict),
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::super::wire::{ICloudCreate, ICloudCreateOperation, ZoneRequest};
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use nook_core::ProviderSecretText;
    use nook_core::{KeyringId, PlacedNamespace, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    fn floor_scope_keeps_the_stored_share_order_without_credentials() -> anyhow::Result<()> {
        let share = super::super::owner_share_fixture()?;
        let token = ProviderSecretText::try_from("fixture-credential".to_owned())?;
        let location = ICloudLocation {
            token: &token,
            share: Cow::Borrowed(&share),
        };
        let scope = ICloudFloorRef::try_from(&location)?;
        let container = serde_json::to_string(ICLOUD_CONTAINER_ID)?;
        let environment = serde_json::to_string(ICLOUD_ENVIRONMENT)?;
        assert_eq!(
            scope.target,
            format!(
                r#"["icloud",{container},{environment},{{"role":"owner","zoneName":"zone","ownerRecordName":"owner","rootRecordName":"root","shortGuid":"guid"}}]"#
            )
        );
        Ok(())
    }

    struct Reply;

    impl Reply {
        fn change(token: &str, rows: &str) -> FetchRoute {
            FetchRoute::ok(
                "POST",
                "changes/zone",
                &format!(
                    r#"{{"zones":[{{"zoneID":{{"zoneName":"zone","ownerRecordName":"owner"}},"syncToken":"{token}","moreComing":false,"records":[{rows}]}}]}}"#
                ),
            )
        }

        fn modify(rows: &str) -> FetchRoute {
            FetchRoute::ok(
                "POST",
                "records/modify",
                &format!(r#"{{"records":[{rows}]}}"#),
            )
        }

        fn record(store: &ICloudEventStore<'_>, fixture: &EventFixture) -> anyhow::Result<String> {
            let checked = fixture.checked(store.placed.location())?;
            let write = store.bind(&checked)?;
            let [ICloudCreateOperation::Create { record }] =
                ZoneRequest::<ICloudCreate<'_>>::try_from(&write)?
                    .payload
                    .operations;
            Ok(serde_json::to_string(&record)?)
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn publication_requires_verified_acknowledgement_and_fresh_membership()
    -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let placed = PlacedNamespace::vault(
            KeyringId::parse("idn_abcdefghijk")?,
            StoreId::parse("store_testtoken11")?,
        );
        let token = ProviderSecretText::try_from("web-token".to_owned())?;
        let store = ICloudEventStore {
            web_auth_token: &token,
            target: &super::super::owner_share_fixture()?,
            placed: &placed,
        };
        let record = Reply::record(&store, &fixture)?;
        let concurrent = Reply::record(&store, &EventFixture::new()?)?;
        let events = [fixture.checked(placed.location())?];
        let approved = BTreeSet::new();
        let root = r#"{"recordType":"NookLogEvent","recordName":"root","fields":{"location":{"value":"share-root"}}}"#;
        let mut discovery = ICloudDiscovery::default();
        let stub = FetchStub::install(vec![
            super::super::owner_caller_fixture(),
            Reply::change("first", root),
            Reply::modify(&record),
            Reply::change("second", &record),
            Reply::change("third", ""),
            FetchRoute::ok(
                "POST",
                "records/lookup",
                &format!(r#"{{"records":[{record}]}}"#),
            ),
            Reply::change("fourth", ""),
        ])?;
        for _ in 0..2 {
            store
                .publish_events(ICloudPublication {
                    events: &events,
                    approved: &approved,
                    discovery: &mut discovery,
                })
                .await?;
        }
        assert_eq!(stub.calls().len(), 7);
        assert!(
            stub.calls()
                .iter()
                .all(|call| !call.contains("records/query"))
        );
        drop(stub);

        for mut routes in [
            vec![Reply::change("first", &concurrent)],
            vec![Reply::change("first", root), Reply::modify("")],
            vec![
                Reply::change("first", root),
                Reply::modify(r#"{"serverErrorCode":"ACCESS_DENIED","recordName":"x"}"#),
            ],
            vec![Reply::change("first", root), Reply::modify(&concurrent)],
            vec![
                Reply::change("first", root),
                Reply::modify(&record),
                Reply::change("second", &format!("{record},{concurrent}")),
            ],
            vec![
                Reply::change("first", root),
                Reply::modify(&record),
                Reply::change("second", r#"{"recordName":"root","deleted":true}"#),
            ],
        ] {
            routes.insert(0, super::super::owner_caller_fixture());
            let count = routes.len();
            let stub = FetchStub::install(routes)?;
            assert!(
                store
                    .publish_events(ICloudPublication {
                        events: &events,
                        approved: &approved,
                        discovery: &mut ICloudDiscovery::default()
                    })
                    .await
                    .is_err()
            );
            assert_eq!(stub.calls().len(), count);
        }
        Ok(())
    }
}
