//! The Drive change feed spans the whole account. A folder change can be
//! an unrelated namespace creation or an ancestor losing access. Only a
//! fresh, unambiguous lookup can distinguish a still-mounted event folder.
use super::{ChangeToken, DriveEventStore, DriveIndex, FeedResult, IndexedEvent};
use crate::NookError;
use crate::storage::drive_namespace::DriveNamespace;
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{DriveEventParent, EventId, PlacedNamespace, Sha256Hex};
use nook_core::{DriveRequest, ProtocolViolation};
use reqwest::Client;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) enum DriveProbe<'a> {
    /// During a write, return contention to the owner of the signed plan.
    Publication,
    Mounted {
        root: &'a DriveEventParent,
        placed: &'a PlacedNamespace,
    },
}

impl DriveEventStore<'_> {
    pub(super) async fn reconcile_folder(
        &self,
        client: &Client,
        dirty: &mut BTreeSet<EventId>,
        index: DriveIndex,
        probe: DriveProbe<'_>,
    ) -> Result<FeedResult, NookError> {
        let DriveProbe::Mounted { root, placed } = probe else {
            return Err(NookError::CloudInventoryConflict);
        };
        // Capture before re-resolution so a second change during the scope
        // check or listing is still observed by the terminal drain.
        let cursor = self.drive_start(client).await?;
        let listed = DriveNamespace::list_folders(self.token, root, self.location.kind()).await?;
        let mut matches = listed
            .iter()
            .filter(|candidate| candidate.placed.location() == self.location);
        let Some(folder) = matches.next() else {
            return Err(DriveRequest::NamespaceLookup.protocol(ProtocolViolation::MissingNamespace));
        };
        if matches.next().is_some() || &folder.placed != placed || folder.folder != self.parent {
            return Err(
                DriveRequest::NamespaceLookup.protocol(ProtocolViolation::AmbiguousNamespace)
            );
        }
        match self
            .bootstrap(client, dirty, index.verified, cursor)
            .await?
        {
            FeedResult::InspectFolder(_) => {
                Err(DriveRequest::NamespaceLookup.protocol(ProtocolViolation::ManifestConflict))
            }
            result => Ok(result),
        }
    }

    pub(super) async fn bootstrap(
        &self,
        client: &Client,
        dirty: &mut BTreeSet<EventId>,
        verified: BTreeMap<EventId, Sha256Hex>,
        cursor: ChangeToken,
    ) -> Result<FeedResult, NookError> {
        dirty.extend(verified.keys().cloned());
        let listing = self.list_drive_events().await?;
        let mut files = BTreeMap::new();
        for event in listing {
            dirty.insert(event.event_id.clone());
            if event.file_id.trim().is_empty()
                || files
                    .insert(
                        event.file_id,
                        IndexedEvent {
                            id: event.event_id,
                            checksum: event.checksum,
                        },
                    )
                    .is_some()
            {
                return Err(DriveRequest::EventList.protocol(ProtocolViolation::DuplicateId));
            }
        }
        let index = DriveIndex {
            parent: self.parent.clone(),
            location: self.location.clone(),
            cursor,
            files,
            verified,
        };
        self.drain_changes(client, index, dirty).await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::super::tests::{FIRST, Fixture};
    use super::*;
    use crate::storage::ResumeEvidence;
    use crate::storage::drive_events::DriveDiscovery;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use serde::Serialize;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Folder<'a> {
        id: &'a str,
        name: &'a str,
        mime_type: &'static str,
        created_time: &'static str,
    }

    #[derive(Serialize)]
    struct Folders<'a> {
        files: Vec<Folder<'a>>,
    }

    impl Fixture {
        fn folders(parent: &str, entries: &[(&str, &str)]) -> anyhow::Result<FetchRoute> {
            let files = entries
                .iter()
                .map(|&(id, name)| Folder {
                    id,
                    name,
                    mime_type: "application/vnd.google-apps.folder",
                    created_time: "2026-11-01T12:00:00Z",
                })
                .collect();
            Ok(FetchRoute::ok(
                "GET",
                parent,
                &serde_json::to_string(&Folders { files })?,
            ))
        }

        fn recheck() -> anyhow::Result<Vec<FetchRoute>> {
            Ok(vec![
                Self::sibling("warm", "log")?,
                Self::start()?,
                Self::folders("root-folder", &[("identity-folder", "idn_abcdefghijk")])?,
                Self::folders(
                    "identity-folder",
                    &[("vault", "store_testtoken11"), ("sibling", "log")],
                )?,
            ])
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn sibling_creation_revalidates_mount_before_listing_then_resumes_deltas()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let placed = Fixture::placement()?;
        let root = DriveEventParent::shared_folder_id("root-folder");
        let store = fixture.store("vault");
        let mut discovery = fixture.restart().await?;
        let mut routes = Fixture::recheck()?;
        routes.extend([
            Fixture::list()?,
            Fixture::idle("initial")?,
            Fixture::idle("warm")?,
        ]);
        let stub = FetchStub::install(routes)?;
        for _ in 0..2 {
            assert_eq!(
                store
                    .discover_with_probe(
                        &mut discovery,
                        DriveProbe::Mounted {
                            root: &root,
                            placed: &placed
                        }
                    )
                    .await?,
                Fixture::ids(&[FIRST])?
            );
        }
        let calls = stub.calls();
        let [changed, cursor, identities, folders, listing, drain, warm] = calls.as_slice() else {
            anyhow::bail!("Expected a single bounded hierarchy check")
        };
        assert!(changed.contains("pageToken=warm"));
        assert!(cursor.contains("changes/startPageToken"));
        assert!(identities.contains("root-folder"));
        assert!(folders.contains("identity-folder"));
        assert!(listing.contains("vault"));
        assert!(drain.contains("pageToken=initial"));
        assert!(warm.contains("pageToken=warm"));
        assert!(calls.iter().all(|call| call.starts_with("GET ")));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn missing_replaced_duplicate_or_forbidden_mount_never_reads_or_recreates_events()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let placed = Fixture::placement()?;
        let root = DriveEventParent::shared_folder_id("root-folder");
        let store = fixture.store("vault");
        for failure in [
            Fixture::folders("identity-folder", &[])?,
            Fixture::folders("identity-folder", &[("different", "store_testtoken11")])?,
            Fixture::folders(
                "identity-folder",
                &[
                    ("vault", "store_testtoken11"),
                    ("second", "store_testtoken11"),
                ],
            )?,
            FetchRoute::failing("GET", "identity-folder", 403),
        ] {
            let mut discovery = fixture.restart().await?;
            let mut routes = Fixture::recheck()?;
            routes.pop();
            routes.push(failure);
            let stub = FetchStub::install(routes)?;
            let result = store
                .discover_with_probe(
                    &mut discovery,
                    DriveProbe::Mounted {
                        root: &root,
                        placed: &placed,
                    },
                )
                .await;
            assert!(matches!(result, Err(NookError::Provider(_))));
            assert!(matches!(discovery.revision(), ResumeEvidence::Cold));
            let calls = stub.calls();
            assert_eq!(calls.len(), 4);
            assert!(calls.iter().all(|call| call.starts_with("GET ")));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn folder_recheck_retains_admitted_digests_and_rejects_second_scope_change()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let placed = Fixture::placement()?;
        let root = DriveEventParent::shared_folder_id("root-folder");
        for (inventory, drain) in [
            (Fixture::empty()?, Fixture::idle("initial")?),
            (Fixture::list()?, Fixture::sibling("initial", "log")?),
        ] {
            let mut discovery = fixture.restart().await?;
            let mut routes = Fixture::recheck()?;
            routes.extend([inventory, drain]);
            let stub = FetchStub::install(routes)?;
            let result = fixture
                .store("vault")
                .discover_with_probe(
                    &mut discovery,
                    DriveProbe::Mounted {
                        root: &root,
                        placed: &placed,
                    },
                )
                .await;
            assert!(matches!(result, Err(NookError::Provider(_))));
            assert!(matches!(discovery.revision(), ResumeEvidence::Cold));
            assert_eq!(stub.calls().len(), 6);
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn creating_the_first_vault_does_not_discard_existing_identity_history()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let placed = PlacedNamespace::identity_log(Fixture::placement()?.identity().clone());
        let root = DriveEventParent::shared_folder_id("root-folder");
        let store = DriveEventStore {
            location: placed.location(),
            ..fixture.store("log-folder")
        };
        let mut discovery = DriveDiscovery::default();
        let stub = FetchStub::install(vec![
            Fixture::start()?,
            Fixture::list()?,
            Fixture::idle("initial")?,
            Fixture::sibling("warm", "store_testtoken11")?,
            Fixture::start()?,
            Fixture::folders("root-folder", &[("identity-folder", "idn_abcdefghijk")])?,
            Fixture::folders(
                "identity-folder",
                &[("log-folder", "log"), ("sibling", "store_testtoken11")],
            )?,
            Fixture::list()?,
            Fixture::idle("initial")?,
        ])?;
        for _ in 0..2 {
            assert_eq!(
                store
                    .discover_with_probe(
                        &mut discovery,
                        DriveProbe::Mounted {
                            root: &root,
                            placed: &placed
                        }
                    )
                    .await?,
                Fixture::ids(&[FIRST])?
            );
        }
        assert_eq!(stub.calls().len(), 9);
        Ok(())
    }
}
