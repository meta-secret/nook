//! Drive can create immutable event files, but has no folder-wide CAS.
//! Check the live change feed before publication and again before acknowledgement.
use super::{
    CheckedEventWrite, DriveCandidateSelection, DriveChecksum, DriveDiscovery, DriveEventFile,
    DriveEventStore, EventId, ListedEvent, NookError,
};
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{DriveEventParent, Sha256Hex};
use nook_core::{DriveRequest, ProtocolViolation};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::mem;

pub(super) struct DriveEventLookup {
    pub(super) selection: DriveCandidateSelection,
    pub(super) files: BTreeMap<String, DriveChecksum>,
}

pub(super) struct VerifiedDriveWrite {
    pub(super) files: BTreeMap<String, DriveChecksum>,
    pub(super) digest: Sha256Hex,
}

#[derive(Deserialize)]
pub(super) struct CreatedDriveEvent {
    parents: Vec<String>,
    trashed: bool,
    #[serde(flatten)]
    metadata: DriveEventFile,
}

impl CreatedDriveEvent {
    pub(super) fn confirm(
        self,
        parent: &DriveEventParent,
        event_id: &EventId,
        digest: &Sha256Hex,
    ) -> Result<String, NookError> {
        if self.trashed
            || !matches!(self.parents.as_slice(), [id] if id == &parent.folder_id)
            || self.metadata.id.trim().is_empty()
            || self.metadata.id == parent.folder_id
            || DriveEventStore::drive_listed_event_id(&self.metadata)
                != ListedEvent::Event(event_id.to_string())
            || matches!(self.metadata.sha256_checksum, DriveChecksum::Known(value) if &value != digest)
        {
            return Err(DriveRequest::EventCreate.protocol(ProtocolViolation::UnexpectedEvent));
        }
        Ok(self.metadata.id)
    }
}

pub(crate) struct DrivePublication<'a> {
    pub(crate) events: &'a [CheckedEventWrite<'a>],
    pub(crate) approved: &'a BTreeSet<EventId>,
    pub(crate) discovery: &'a mut DriveDiscovery,
}

impl DriveEventStore<'_> {
    pub(crate) async fn publish_events(
        &self,
        request: DrivePublication<'_>,
    ) -> Result<(), NookError> {
        let DrivePublication {
            events,
            approved,
            discovery,
        } = request;
        if events.iter().any(|event| event.location() != self.location) {
            return Err(DriveRequest::EventCreate.protocol(ProtocolViolation::InvalidTarget));
        }
        let mut expected = approved.clone();
        let mut current = self.discover_event_ids(discovery).await?;
        if !approved.is_subset(&current) {
            return Err(DriveRequest::ChangesList.protocol(ProtocolViolation::MissingEvent));
        }
        if current
            .difference(approved)
            .any(|id| !events.iter().any(|event| event.event_id() == id))
        {
            return Err(NookError::CloudInventoryConflict);
        }
        // Lost responses can leave submitted IDs visible. Recheck their
        // signed bytes with the same exact-name lookup as a new addition.
        expected.extend(current.difference(approved).cloned());
        for event in events {
            let write = self.put_drive_event(event).await?;
            let digest = write.digest.clone();
            *discovery = mem::take(discovery).with_verified_write(event.event_id(), write)?;
            expected.insert(event.event_id().clone());
            current = self.discover_event_ids(discovery).await?;
            if !expected.is_subset(&current) || !discovery.confirms(event.event_id(), &digest) {
                return Err(
                    DriveRequest::ChangesList.protocol(ProtocolViolation::EventConflictUnresolved)
                );
            }
            if current != expected {
                return Err(NookError::CloudInventoryConflict);
            }
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn create_response_must_attest_the_live_file_in_the_selected_folder() -> anyhow::Result<()> {
        let event = EventFixture::new()?;
        let digest = Sha256Hex::from_bytes(&event.bytes);
        let parent = DriveEventParent::shared_folder_id("vault");
        let created = serde_json::json!({
            "id": "created", "parents": ["vault"], "trashed": false,
            "name": format!("{}.yaml", event.event_id.encoded_digest()),
            "appProperties": { "event_id": event.event_id.as_str() },
            "createdTime": "2026-11-01T12:00:00Z"
        });
        assert_eq!(
            serde_json::from_value::<CreatedDriveEvent>(created.clone())?.confirm(
                &parent,
                &event.event_id,
                &digest
            )?,
            "created"
        );
        for (field, value) in [
            ("parents", serde_json::json!(["other"])),
            ("trashed", serde_json::json!(true)),
            ("appProperties", serde_json::json!({})),
            ("name", serde_json::json!("other.yaml")),
            ("id", serde_json::json!("")),
            (
                "sha256Checksum",
                serde_json::to_value(Sha256Hex::from_bytes(b"other"))?,
            ),
        ] {
            let mut wrong = created.clone();
            wrong[field] = value;
            assert!(
                serde_json::from_value::<CreatedDriveEvent>(wrong)?
                    .confirm(&parent, &event.event_id, &digest)
                    .is_err(),
                "{field}"
            );
        }
        Ok(())
    }
}
