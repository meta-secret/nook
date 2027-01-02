//! Drive can create immutable event files, but has no folder-wide CAS.
//! Check the live change feed before publication and again before acknowledgement.
use super::DriveDownload;
use super::changes::IndexedEvent;
use super::{
    CheckedEventWrite, DriveCandidateSelection, DriveChecksum, DriveDiscovery, DriveEventFile,
    DriveEventStore, DriveFileId, EventId, ListedEvent, NookError,
};
use crate::DriveStorageClient;
use crate::storage::provider_request::{ProviderOperationError, ProviderRequestExt, ResponseError};
use crate::storage::remote_event::{ConfirmedHistory, RemoteEventRead};
use nook_core::{DriveRequest, ProtocolViolation};
use nook_core::{EventCopyComparison, EventStorageText, MultipartEvent, Sha256Hex};
use reqwest::Body;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::mem;
#[cfg(test)]
use std::str;

pub(super) struct DriveEventLookup {
    pub(super) selection: DriveCandidateSelection,
    pub(super) files: BTreeMap<DriveFileId, DriveChecksum>,
}

/// Produced only by comparison with a stored event or a create followed
/// by exact readback. The verified address travels with the file evidence.
pub(super) struct VerifiedDriveWrite {
    event_id: EventId,
    files: BTreeMap<DriveFileId, DriveChecksum>,
    digest: Sha256Hex,
}

impl VerifiedDriveWrite {
    pub(super) fn event_id(&self) -> &EventId {
        &self.event_id
    }

    pub(super) fn digest(&self) -> &Sha256Hex {
        &self.digest
    }

    pub(super) fn record_files(
        self,
        index: &mut BTreeMap<DriveFileId, IndexedEvent>,
    ) -> Result<(), NookError> {
        for (file, checksum) in self.files {
            let entry = IndexedEvent {
                id: self.event_id.clone(),
                checksum,
            };
            if index
                .insert(file, entry)
                .is_some_and(|prior| prior.id != self.event_id)
            {
                return Err(NookError::CloudInventoryConflict);
            }
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct DriveEventProperties<'a> {
    event_id: &'a EventId,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DriveEventMetadata<'a> {
    name: String,
    parents: [&'a str; 1],
    app_properties: DriveEventProperties<'a>,
}

struct DriveWrite<'a> {
    store: &'a DriveEventStore<'a>,
    checked: &'a CheckedEventWrite<'a>,
}

impl DriveEventStore<'_> {
    fn bind<'b>(&'b self, checked: &'b CheckedEventWrite<'b>) -> Result<DriveWrite<'b>, NookError> {
        match checked.location() {
            location if location == self.target.placement().location() => Ok(DriveWrite {
                store: self,
                checked,
            }),
            _ => Err(DriveRequest::EventCreate.protocol(ProtocolViolation::InvalidTarget)),
        }
    }
}

impl DriveWrite<'_> {
    /// A matching stored copy settles this write. Only a lookup without
    /// a usable copy can reach multipart creation.
    async fn settle(self) -> Result<VerifiedDriveWrite, NookError> {
        let Self { store, checked } = self;
        let event_id = checked.event_id();
        let DriveEventLookup { selection, files } = store.read_drive_event(event_id).await?;
        let digest = match selection.stored_copy() {
            RemoteEventRead::Retrieved(existing) => {
                match checked.compare(&existing).map_err(|source| {
                    DriveRequest::EventCreate.response_error(ResponseError::Diverged(source))
                })? {
                    EventCopyComparison::Diverged => {
                        return Err(DriveRequest::EventCreate
                            .protocol(ProtocolViolation::EventContentDiverged));
                    }
                    EventCopyComparison::KeepExisting | EventCopyComparison::PreferIncoming => {
                        Sha256Hex::from(&existing)
                    }
                }
            }
            RemoteEventRead::Unavailable => {
                return DriveEventUpload { write: self, files }.create().await;
            }
        };
        Ok(VerifiedDriveWrite {
            event_id: event_id.clone(),
            files,
            digest,
        })
    }
}

struct DriveEventUpload<'a> {
    write: DriveWrite<'a>,
    files: BTreeMap<DriveFileId, DriveChecksum>,
}

impl DriveEventUpload<'_> {
    const BOUNDARY: &'static str = "nook_event_boundary";

    fn event_upload_body(&self) -> Result<Body, NookError> {
        let event_id = self.write.checked.event_id();
        let content = EventStorageText::try_from(self.write.checked.storage())
            .map_err(ProviderOperationError::DriveEvent)?;
        let metadata = DriveEventMetadata {
            name: format!("{}.yaml", event_id.encoded_digest()),
            parents: [&self.write.store.target.event_parent().folder_id],
            app_properties: DriveEventProperties { event_id },
        };
        let boundary = Self::BOUNDARY;
        let metadata = serde_json::to_string(&metadata).map_err(NookError::JsonEncoding)?;
        let part = MultipartEvent {
            boundary,
            document: content,
        };
        Ok(Body::from(format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}{part}"
        )))
    }

    async fn create(mut self) -> Result<VerifiedDriveWrite, NookError> {
        let drive = DriveStorageClient::new(self.write.store.token);
        let request = drive
            .client
            .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart")
            .query(&[(
                "fields",
                "id,name,parents,trashed,appProperties,createdTime,sha256Checksum",
            )]);
        let created: CreatedDriveEvent = DriveRequest::EventCreate
            .json(
                drive
                    .authorize(request)
                    .header(
                        "Content-Type",
                        format!("multipart/related; boundary={}", Self::BOUNDARY),
                    )
                    .body(self.event_upload_body()?),
            )
            .await?;
        let confirmed = created.confirm(&self)?;
        let stored = self
            .write
            .store
            .download_drive_event_file(DriveDownload {
                client: &drive.client,
                file_id: &confirmed.file_id,
            })
            .await?;
        if &stored != self.write.checked.storage() {
            return Err(DriveRequest::EventRead.protocol(ProtocolViolation::EventContentDiverged));
        }
        let ConfirmedDriveEvent { file_id, digest } = confirmed;
        match self.files.entry(file_id) {
            Entry::Occupied(_) => {
                Err(DriveRequest::EventCreate.protocol(ProtocolViolation::DuplicateId))
            }
            Entry::Vacant(slot) => {
                slot.insert(DriveChecksum::Known(digest.clone()));
                Ok(VerifiedDriveWrite {
                    event_id: self.write.checked.event_id().clone(),
                    files: self.files,
                    digest,
                })
            }
        }
    }
}

#[derive(Deserialize)]
struct CreatedDriveEvent {
    parents: Vec<String>,
    trashed: bool,
    #[serde(flatten)]
    metadata: DriveEventFile,
}

struct ConfirmedDriveEvent {
    file_id: DriveFileId,
    digest: Sha256Hex,
}

impl CreatedDriveEvent {
    fn confirm(self, upload: &DriveEventUpload<'_>) -> Result<ConfirmedDriveEvent, NookError> {
        let parent = upload.write.store.target.event_parent();
        let event_id = upload.write.checked.event_id();
        let digest = Sha256Hex::from(upload.write.checked.storage());
        if self.trashed
            || !matches!(self.parents.as_slice(), [id] if id == &parent.folder_id)
            || self.metadata.id == *parent
            || !matches!(ListedEvent::try_from(&self.metadata)
                .map_err(|source| DriveRequest::EventCreate.response_error(ResponseError::Attestation(source)))?,
                ListedEvent::Event(id) if &id == event_id)
            || matches!(self.metadata.sha256_checksum, DriveChecksum::Known(value) if value != digest)
        {
            return Err(DriveRequest::EventCreate.protocol(ProtocolViolation::UnexpectedEvent));
        }
        Ok(ConfirmedDriveEvent {
            file_id: self.metadata.id,
            digest,
        })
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
    ) -> Result<ConfirmedHistory, NookError> {
        let confirmation = self.pending_publication(&request);
        let DrivePublication {
            events,
            approved,
            discovery,
        } = request;
        let writes = events
            .iter()
            .map(|event| self.bind(event))
            .collect::<Result<Vec<_>, _>>()?;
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
        for pending in writes {
            let write = pending.settle().await?;
            let event_id = write.event_id.clone();
            let digest = write.digest.clone();
            *discovery = mem::take(discovery).with_verified_write(write)?;
            expected.insert(event_id.clone());
            current = self.discover_event_ids(discovery).await?;
            if !expected.is_subset(&current) || !discovery.confirms(&event_id, &digest) {
                return Err(
                    DriveRequest::ChangesList.protocol(ProtocolViolation::EventConflictUnresolved)
                );
            }
            if current != expected {
                return Err(NookError::CloudInventoryConflict);
            }
        }
        confirmation.confirm(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::drive_namespace::DriveFolderFixture;
    use nook_core::{DriveEventParent, KeyringId, PlacedNamespace, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn multipart_upload_body_preserves_parent_event_id_and_yaml() -> anyhow::Result<()> {
        let event = EventFixture::new()?;
        let placed = PlacedNamespace::vault(
            KeyringId::parse("idn_abcdefghijk")?,
            StoreId::parse("store_testtoken11")?,
        );
        let checked = event.checked(placed.location())?;
        let store = DriveEventStore {
            token: &nook_core::ProviderSecretText::try_from("test-token".to_owned())?,
            target: DriveFolderFixture {
                root: &DriveEventParent::shared_folder_id("root-folder"),
                placed: &placed,
                folder: "owner's-folder",
            }
            .into(),
        };
        let upload = DriveEventUpload {
            write: store.bind(&checked)?,
            files: BTreeMap::new(),
        };
        let body = upload.event_upload_body()?;
        let Some(bytes) = body.as_bytes() else {
            anyhow::bail!("Expected a buffered multipart body")
        };
        let body = str::from_utf8(bytes)?;
        assert_eq!(DriveEventUpload::BOUNDARY, "nook_event_boundary");
        assert!(body.contains(&format!(
            r#""name":"{}.yaml""#,
            event.event_id.encoded_digest()
        )));
        assert!(body.contains(r#""parents":["owner's-folder"]"#));
        assert!(body.contains(&format!(r#""event_id":"{}""#, event.event_id)));
        assert!(body.contains("Content-Type: application/x-yaml"));
        assert!(body.ends_with(&format!(
            "\r\n\r\n{}\r\n--nook_event_boundary--",
            str::from_utf8(&event.bytes)?
        )));
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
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
        let placed = PlacedNamespace::vault(
            KeyringId::parse("idn_abcdefghijk")?,
            StoreId::parse("store_testtoken11")?,
        );
        let checked = event.checked(placed.location())?;
        let store = DriveEventStore {
            token: &nook_core::ProviderSecretText::try_from("test-token".to_owned())?,
            target: DriveFolderFixture {
                root: &DriveEventParent::shared_folder_id("root-folder"),
                placed: &placed,
                folder: "vault",
            }
            .into(),
        };
        let upload = DriveEventUpload {
            write: store.bind(&checked)?,
            files: BTreeMap::new(),
        };
        let created = serde_json::json!({
            "id": "created", "parents": ["vault"], "trashed": false,
            "name": format!("{}.yaml", event.event_id.encoded_digest()),
            "appProperties": { "event_id": event.event_id },
            "createdTime": "2026-11-01T12:00:00Z"
        });
        let confirmed =
            serde_json::from_value::<CreatedDriveEvent>(created.clone())?.confirm(&upload)?;
        assert!(confirmed.file_id == DriveFileId::try_from("created".to_owned())?);
        assert_eq!(confirmed.digest, Sha256Hex::from_bytes(&event.bytes));
        let mut blank_id = created.clone();
        blank_id["id"] = serde_json::json!("");
        assert!(serde_json::from_value::<CreatedDriveEvent>(blank_id).is_err());
        for (field, value) in [
            ("parents", serde_json::json!(["other"])),
            ("trashed", serde_json::json!(true)),
            ("appProperties", serde_json::json!({})),
            ("name", serde_json::json!("other.yaml")),
            (
                "sha256Checksum",
                serde_json::to_value(Sha256Hex::from_bytes(b"other"))?,
            ),
        ] {
            let mut wrong = created.clone();
            wrong[field] = value;
            assert!(
                serde_json::from_value::<CreatedDriveEvent>(wrong)?
                    .confirm(&upload)
                    .is_err(),
                "{field}"
            );
        }
        Ok(())
    }
}
