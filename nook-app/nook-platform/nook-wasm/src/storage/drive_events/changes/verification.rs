//! A file name and event ID do not identify the signature. Retain one
//! whole-file checksum per observed event, not a vote from each duplicate.
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{DriveRequest, ProtocolViolation};
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

use crate::NookDatabase;
use nook_core::{EventId, LocalEventBytes, Sha256Hex};
use reqwest::Client;

use super::{
    DiscoveryState, DriveChecksum, DriveDiscovery, DriveEventStore, DriveIndex, IndexedEvent,
    NookError,
};
use crate::storage::drive_events::{
    ListedEventFiles, ListedEventRead, LogDocument, VerifiedDriveWrite,
};

struct Copies {
    files: ListedEventFiles,
    shared_checksum: DriveChecksum,
}

impl DriveChecksum {
    /// A group can skip the downloads only if every copy reports the same digest.
    #[must_use]
    fn shared_with(&self, other: &Self) -> Self {
        match self {
            Self::Known(_) if self == other => self.clone(),
            Self::Known(_) | Self::Unknown => Self::Unknown,
        }
    }
}

impl DriveDiscovery {
    // The create response and direct read-back can precede the feed entry.
    // Apply the observed file before the feed so later moves and removals win.
    pub(in crate::storage::drive_events) fn with_verified_write(
        self,
        write: VerifiedDriveWrite,
    ) -> Result<Self, NookError> {
        let id = write.event_id().clone();
        let DiscoveryState::Current(mut index) = self.0 else {
            return Err(NookError::CloudInventoryConflict);
        };
        if index
            .verified
            .get(&id)
            .is_some_and(|prior| prior != write.digest())
        {
            return Err(DriveRequest::ChangesList.protocol(ProtocolViolation::EventContentDiverged));
        }
        index.verified.insert(id.clone(), write.digest().clone());
        for (file, checksum) in write.into_files() {
            if index
                .files
                .insert(
                    file,
                    IndexedEvent {
                        id: id.clone(),
                        checksum,
                    },
                )
                .is_some_and(|prior| prior.id != id)
            {
                return Err(NookError::CloudInventoryConflict);
            }
        }
        Ok(Self(DiscoveryState::Current(index)))
    }
}

impl DriveIndex {
    pub(super) async fn verified_changes(
        mut self,
        store: &DriveEventStore<'_>,
        dirty: &BTreeSet<EventId>,
    ) -> Result<Self, NookError> {
        if dirty.is_empty() {
            return Ok(self);
        }
        let mut groups = BTreeMap::<EventId, Copies>::new();
        for (file_id, file) in self
            .files
            .iter()
            .filter(|(_, file)| dirty.contains(&file.id))
        {
            match groups.entry(file.id.clone()) {
                Entry::Vacant(entry) => {
                    entry.insert(Copies {
                        files: file_id.clone().into(),
                        shared_checksum: file.checksum.clone(),
                    });
                }
                Entry::Occupied(entry) => {
                    let copies = entry.into_mut();
                    copies.files.additional.push(file_id.clone());
                    copies.shared_checksum = copies.shared_checksum.shared_with(&file.checksum);
                }
            }
        }
        for id in dirty {
            let Some(copies) = groups.remove(id) else {
                if self.verified.contains_key(id) {
                    return Err(DriveRequest::ChangesList.protocol(ProtocolViolation::MissingEvent));
                }
                continue;
            };
            let local =
                NookDatabase::local_event_bytes(store.target.placement().location(), id).await?;
            let digest = copies.resolve(store, id, local).await?;
            if let Some(prior) = self.verified.insert(id.clone(), digest.clone())
                && prior != digest
            {
                return Err(
                    DriveRequest::ChangesList.protocol(ProtocolViolation::EventContentDiverged)
                );
            }
        }
        Ok(self)
    }
}

impl Copies {
    /// Only equal, present checksums can stand in for complete reads. For
    /// mixed duplicates, reject differing signed events and ignore junk
    /// exactly as the ordinary per-event read does.
    async fn resolve(
        self,
        store: &DriveEventStore<'_>,
        id: &EventId,
        local: LocalEventBytes,
    ) -> Result<Sha256Hex, NookError> {
        if let DriveChecksum::Known(digest) = self.shared_checksum
            && match &local {
                LocalEventBytes::UnknownEvent => true,
                LocalEventBytes::Stored(bytes) => Sha256Hex::from(bytes) == digest,
            }
        {
            return Ok(digest);
        }
        let bytes = store
            .read_listed_event(ListedEventRead {
                client: &Client::new(),
                event_id: id.clone(),
                file_ids: self.files,
            })
            .await?
            .bytes;
        if let LocalEventBytes::Stored(local) = local
            && (LogDocument {
                bytes: &local,
                location: store.target.placement().location(),
            })
            .current()?
            .compare_copy(
                &LogDocument {
                    bytes: &bytes,
                    location: store.target.placement().location(),
                }
                .provider()?,
            ) == nook_core::EventCopyComparison::Diverged
        {
            return Err(DriveRequest::EventRead.protocol(ProtocolViolation::EventContentDiverged));
        }
        Ok(Sha256Hex::from(&bytes))
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::drive_events::DriveFileId;
    use crate::storage::drive_namespace::ResolvedDriveFolder;
    use crate::storage::event_db::EventDbSaveEventBytes;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::test_fixtures::WasmFixture;
    use nook_core::{
        DriveEventParent, Ed25519Signature, EventLogLocation, KeyringId, PlacedNamespace, StoreId,
        VaultEvent,
    };
    use std::str;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn a_removal_before_the_creation_echo_invalidates_the_verified_upload()
    -> anyhow::Result<()> {
        use super::super::tests::Fixture;
        let fixture = Fixture::new()?;
        let store = fixture.store("vault");
        let mut discovery = DriveDiscovery::default();
        let event = EventFixture::new()?;
        let stub = FetchStub::install(vec![
            Fixture::start()?,
            Fixture::empty()?,
            Fixture::idle("initial")?,
            Fixture::empty()?,
            Fixture::created_event(&event)?,
            FetchRoute::ok(
                "GET",
                "files/created?alt=media",
                str::from_utf8(&event.bytes)?,
            ),
            Fixture::remove("warm", "created", "after")?,
        ])?;
        assert!(matches!(
            store
                .publish_events(crate::storage::drive_events::DrivePublication {
                    events: &[event.checked(store.target.placement().location())?],
                    approved: &BTreeSet::new(),
                    discovery: &mut discovery,
                })
                .await,
            Err(NookError::Provider(nook_core::ProviderFailure {
                cause: nook_core::ProviderFailureCause::Protocol(ProtocolViolation::MissingEvent),
                ..
            }))
        ));
        assert_eq!(stub.calls().len(), 7);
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
    async fn a_pending_local_event_rejects_signature_replacement_even_without_a_provider_checksum()
    -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let store_id = StoreId::parse("store_testtoken11")?;
        let location = EventLogLocation::Vault(store_id.clone());
        let token = WasmFixture::secret("drive-test")?;
        let store = DriveEventStore {
            token: &token,
            target: ResolvedDriveFolder::fixture(
                &DriveEventParent::shared_folder_id("root-folder"),
                &PlacedNamespace::vault(KeyringId::parse("idn_abcdefghijk")?, store_id.clone()),
                "vault",
            ),
        };
        NookDatabase::save_event_bytes(EventDbSaveEventBytes {
            store_id: store_id.as_str(),
            event_id: fixture.event_id.as_str(),
            bytes: &fixture.bytes,
        })
        .await?;
        let signed = NookDatabase::local_event_bytes(&location, &fixture.event_id).await?;
        let other = EventLogLocation::Vault(StoreId::generate()?);
        assert_eq!(
            NookDatabase::local_event_bytes(&other, &fixture.event_id).await?,
            LocalEventBytes::UnknownEvent
        );
        NookDatabase::clear_local_event_store(store_id.as_str()).await?;
        let mut edited = fixture.event;
        edited.signature = Ed25519Signature::from_trusted(format!("ed25519:{}", "11".repeat(64)));
        let bytes = VaultEvent::serialize_event_storage_yaml(&edited)?;
        assert_eq!(edited.id()?, fixture.event_id);
        let stub = FetchStub::install(vec![FetchRoute::ok(
            "GET",
            "files/edited?alt=media",
            str::from_utf8(bytes.as_ref())?,
        )])?;
        let copies = Copies {
            files: ListedEventFiles::from(DriveFileId::try_from("edited".to_owned())?),
            shared_checksum: DriveChecksum::Unknown,
        };
        let result = copies.resolve(&store, &fixture.event_id, signed).await;
        assert!(matches!(result, Err(NookError::Provider(_))));
        assert_eq!(stub.calls().len(), 1);
        Ok(())
    }
}
