//! Only the encrypted, authenticated manager envelope may supply this snapshot.
//! Its account, mounted root and placement are authenticated before restoration.
//! The live lookup independently checks the parent folder and drains the feed.
use super::{
    ChangeToken, DiscoveryState, DriveChecksum, DriveDiscovery, DriveFileId, DriveIndex,
    IndexedEvent,
};
use crate::storage::drive_events::files::CheckpointCopy;
use crate::storage::provider_request::ProviderRequestExt;
use crate::{
    NookError,
    storage::{DriveResume, ResumeRevision},
};
use nook_core::{
    DriveEventParent, EventId, EventLogLocation, KeyringId, PlacedNamespace, Sha256Hex, StoreId,
};
use nook_core::{DriveRequest, ProtocolViolation};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DriveCheckpoint {
    parent: String,
    log: CheckpointLog,
    cursor: ChangeToken,
    events: Vec<CheckpointEvent>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
enum CheckpointLog {
    Vault(StoreId),
    #[serde(rename = "Identity")]
    Keyring(KeyringId),
}

impl From<&EventLogLocation> for CheckpointLog {
    fn from(location: &EventLogLocation) -> Self {
        match location {
            EventLogLocation::Vault(id) => Self::Vault(id.clone()),
            EventLogLocation::Keyring(id) => Self::Keyring(id.clone()),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckpointEvent {
    id: EventId,
    digest: Sha256Hex,
    copies: Vec<CheckpointCopy>,
}

impl DriveCheckpoint {
    fn invalid() -> NookError {
        DriveRequest::ChangesList.protocol(ProtocolViolation::InvalidCheckpoint)
    }
}

impl DriveDiscovery {
    pub(crate) fn revision(&self) -> ResumeRevision {
        match &self.0 {
            DiscoveryState::Restored(_) | DiscoveryState::Cold => ResumeRevision::Cold,
            DiscoveryState::Current(index) => {
                // The cursor is account-wide. A replacement folder must refresh
                // the durable mapping even when the terminal token is unchanged.
                let scope = format!("{}:{}", index.cursor.revision(), index.parent.folder_id);
                ResumeRevision::Available(Sha256Hex::from_bytes(scope.as_bytes()))
            }
        }
    }

    pub(crate) fn checkpoint(&self) -> Result<DriveResume, NookError> {
        let DiscoveryState::Current(index) = &self.0 else {
            return Ok(DriveResume::Cold);
        };
        let mut grouped = BTreeMap::<&EventId, Vec<CheckpointCopy>>::new();
        for (file, event) in &index.files {
            grouped
                .entry(&event.id)
                .or_default()
                .push(file.clone().into());
        }
        let mut events = Vec::with_capacity(index.verified.len());
        for (id, digest) in &index.verified {
            events.push(CheckpointEvent {
                id: id.clone(),
                digest: digest.clone(),
                copies: grouped.remove(id).ok_or_else(DriveCheckpoint::invalid)?,
            });
        }
        if !grouped.is_empty() {
            return Err(DriveCheckpoint::invalid());
        }
        Ok(DriveResume::Available(DriveCheckpoint {
            parent: index.parent.folder_id.clone(),
            log: CheckpointLog::from(&index.location),
            cursor: index.cursor.clone(),
            events,
        }))
    }

    pub(crate) fn restore(
        checkpoint: DriveCheckpoint,
        placed: &PlacedNamespace,
        ids: &BTreeSet<EventId>,
    ) -> Result<Self, NookError> {
        let parent = DriveEventParent::parse_folder_id(&checkpoint.parent)?;
        if checkpoint.parent != parent.folder_id
            || checkpoint.log != CheckpointLog::from(placed.location())
            || checkpoint.events.len() != ids.len()
        {
            return Err(DriveCheckpoint::invalid());
        }
        let mut verified = BTreeMap::new();
        let mut files = BTreeMap::new();
        for event in checkpoint.events {
            if !ids.contains(&event.id)
                || event.copies.is_empty()
                || verified.insert(event.id.clone(), event.digest).is_some()
            {
                return Err(DriveCheckpoint::invalid());
            }
            for file in event.copies {
                // The accepted whole-file digest belongs to the event, not every
                // duplicate. Recheck surviving copies on the next relevant delta.
                let indexed = IndexedEvent {
                    id: event.id.clone(),
                    checksum: DriveChecksum::Unknown,
                };
                let file = DriveFileId::try_from(file)
                    .map_err(|error| DriveRequest::ChangesList.response_error(error))?;
                if file == parent || files.insert(file, indexed).is_some() {
                    return Err(DriveCheckpoint::invalid());
                }
            }
        }
        Ok(Self(DiscoveryState::Restored(DriveIndex {
            parent,
            location: placed.location().clone(),
            cursor: checkpoint.cursor,
            files,
            verified,
        })))
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::super::tests::{FIRST, Fixture};
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use std::str;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn keyring_checkpoint_keeps_its_persisted_tag() -> anyhow::Result<()> {
        let encoded = r#"{"Identity":"idn_abcdefghijk"}"#;
        let log: CheckpointLog = serde_json::from_str(encoded)?;
        assert!(matches!(&log, CheckpointLog::Keyring(id) if id.as_str() == "idn_abcdefghijk"));
        assert_eq!(serde_json::to_string(&log)?, encoded);
        Ok(())
    }

    impl Fixture {
        pub(in super::super) fn placement() -> anyhow::Result<PlacedNamespace> {
            Ok(PlacedNamespace::vault(
                KeyringId::parse("idn_abcdefghijk")?,
                StoreId::parse("store_testtoken11")?,
            ))
        }

        async fn snapshot(&self) -> anyhow::Result<DriveCheckpoint> {
            let stub =
                FetchStub::install(vec![Self::start()?, Self::list()?, Self::idle("initial")?])?;
            let mut discovery = DriveDiscovery::default();
            let ids = self
                .store("vault")
                .discover_event_ids(&mut discovery)
                .await?;
            assert_eq!(ids, Self::ids(&[FIRST])?);
            assert_eq!(stub.calls().len(), 3);
            let DriveResume::Available(saved) = discovery.checkpoint()? else {
                anyhow::bail!("Expected Drive checkpoint")
            };
            let encoded = serde_json::to_string(&saved)?;
            assert!(!encoded.contains("drive-test"));
            Ok(serde_json::from_str(&encoded)?)
        }

        pub(in super::super) async fn restart(&self) -> anyhow::Result<DriveDiscovery> {
            Ok(DriveDiscovery::restore(
                self.snapshot().await?,
                &Self::placement()?,
                &Self::ids(&[FIRST])?,
            )?)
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
    async fn restart_requires_live_changes_and_preserves_last_copy_protection() -> anyhow::Result<()>
    {
        let fixture = Fixture::new()?;
        let store = fixture.store("vault");
        let mut discovery = fixture.restart().await?;
        let ids = Fixture::ids(&[FIRST])?;
        let Some(id) = ids.first() else {
            anyhow::bail!("Expected fixture event")
        };
        let digest = Sha256Hex::from_bytes(FIRST.as_bytes());
        assert!(!discovery.confirms(id, &digest));
        assert!(matches!(discovery.revision(), ResumeRevision::Cold));
        assert!(matches!(discovery.checkpoint()?, DriveResume::Cold));
        let stub = FetchStub::install(vec![
            Fixture::idle("warm")?,
            Fixture::remove("warm", "a", "deleted")?,
        ])?;
        assert_eq!(store.discover_event_ids(&mut discovery).await?, ids);
        assert!(discovery.confirms(id, &digest));
        assert!(matches!(discovery.revision(), ResumeRevision::Available(_)));
        assert!(store.discover_event_ids(&mut discovery).await.is_err());
        assert!(matches!(discovery.checkpoint()?, DriveResume::Cold));
        assert_eq!(stub.calls().len(), 2);
        assert!(
            stub.calls()
                .iter()
                .all(|call| call.contains("changes?pageToken=warm&"))
        );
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
    async fn restart_revalidates_surviving_duplicate_bytes_after_removal() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let event = EventFixture::new()?;
        for body in [str::from_utf8(&event.bytes)?, "invalid"] {
            let mut saved = fixture.snapshot().await?;
            saved.events = vec![CheckpointEvent {
                id: event.event_id.clone(),
                digest: Sha256Hex::from_bytes(&event.bytes),
                copies: vec![
                    DriveFileId::try_from("a".to_owned())?.into(),
                    DriveFileId::try_from("b".to_owned())?.into(),
                ],
            }];
            let ids = BTreeSet::from([event.event_id.clone()]);
            let mut discovery = DriveDiscovery::restore(saved, &Fixture::placement()?, &ids)?;
            let stub = FetchStub::install(vec![
                Fixture::remove("warm", "a", "next")?,
                FetchRoute::ok("GET", "files/b?alt=media", body),
            ])?;
            let result = fixture
                .store("vault")
                .discover_event_ids(&mut discovery)
                .await;
            if body == "invalid" {
                assert!(result.is_err());
            } else {
                assert_eq!(result?, ids);
            }
            assert_eq!(stub.calls().len(), 2);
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
    async fn only_expiry_restarts_once_and_keeps_the_original_admitted_inventory()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = fixture.store("vault");
        for (listing, final_page, success) in [
            (Fixture::list()?, Fixture::idle("initial")?, true),
            (Fixture::empty()?, Fixture::idle("initial")?, false),
            (
                Fixture::list()?,
                FetchRoute::failing("GET", "pageToken=initial", 410),
                false,
            ),
        ] {
            let mut discovery = fixture.restart().await?;
            let stub = FetchStub::install(vec![
                Fixture::partial_removal()?,
                FetchRoute::failing("GET", "pageToken=last", 410),
                Fixture::start()?,
                listing,
                final_page,
            ])?;
            let result = store.discover_event_ids(&mut discovery).await;
            if success {
                assert_eq!(result?, Fixture::ids(&[FIRST])?);
            } else {
                assert!(result.is_err());
                assert!(matches!(discovery.revision(), ResumeRevision::Cold));
            }
            assert_eq!(stub.calls().len(), 5);
        }
        let mut discovery = fixture.restart().await?;
        let stub = FetchStub::install(vec![FetchRoute::failing("GET", "pageToken=warm", 403)])?;
        assert!(store.discover_event_ids(&mut discovery).await.is_err());
        assert_eq!(stub.calls().len(), 1);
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
    async fn restore_rejects_wrong_log_unadmitted_ids_and_duplicate_files_and_resolves_new_parent()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let placed = Fixture::placement()?;
        let ids = Fixture::ids(&[FIRST])?;
        let other = PlacedNamespace::from(placed.keyring().clone());
        assert!(DriveDiscovery::restore(fixture.snapshot().await?, &other, &ids).is_err());
        assert!(
            DriveDiscovery::restore(fixture.snapshot().await?, &placed, &BTreeSet::new()).is_err()
        );
        let mut snapshot = fixture.snapshot().await?;
        let Some(row) = snapshot.events.first_mut() else {
            anyhow::bail!("Missing expected copy")
        };
        assert_eq!(serde_json::to_value(&row.copies)?, serde_json::json!(["a"]));
        row.copies
            .push(DriveFileId::try_from("a".to_owned())?.into());
        assert!(DriveDiscovery::restore(snapshot, &placed, &ids).is_err());
        let mut restored_under_new_parent = fixture.restart().await?;
        let mut discovery = fixture.restart().await?;
        let stub = FetchStub::install(vec![
            Fixture::idle("warm")?,
            Fixture::start()?,
            Fixture::list()?,
            Fixture::idle("initial")?,
        ])?;
        fixture
            .store("vault")
            .discover_event_ids(&mut discovery)
            .await?;
        let prior = discovery.revision();
        assert_eq!(
            fixture
                .store("replaced")
                .discover_event_ids(&mut restored_under_new_parent)
                .await?,
            ids
        );
        assert_eq!(stub.calls().len(), 4);
        assert!(restored_under_new_parent.revision() != prior);
        assert_eq!(
            stub.calls()
                .iter()
                .filter(|url| url.contains("pageToken=warm"))
                .count(),
            1
        );
        Ok(())
    }
}
