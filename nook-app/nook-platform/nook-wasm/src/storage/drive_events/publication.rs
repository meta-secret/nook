//! Drive can create immutable event files, but has no folder-wide CAS.
//! Check the live change feed before publication and again before acknowledgement.
use super::{
    CheckedEventWrite, DriveCandidateSelection, DriveChecksum, DriveDiscovery, DriveEventFile,
    DriveEventStore, DriveFileId, EventId, ListedEvent, NookError,
};
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{DriveEventParent, Sha256Hex};
use nook_core::{DriveRequest, ProtocolViolation};
use reqwest::Body;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::str;

pub(super) struct DriveEventLookup {
    pub(super) selection: DriveCandidateSelection,
    pub(super) files: BTreeMap<DriveFileId, DriveChecksum>,
}

pub(super) struct VerifiedDriveWrite {
    pub(super) files: BTreeMap<DriveFileId, DriveChecksum>,
    pub(super) digest: Sha256Hex,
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

pub(super) struct DriveEventUpload<'a> {
    pub(super) parent: &'a DriveEventParent,
    pub(super) checked: &'a CheckedEventWrite<'a>,
}

impl DriveEventUpload<'_> {
    pub(super) const BOUNDARY: &'static str = "nook_event_boundary";

    pub(super) fn event_upload_body(&self) -> Result<Body, NookError> {
        let event_id = self.checked.event_id();
        let content = str::from_utf8(self.checked.bytes())
            .map_err(|e| NookError::Serialization(format!("Event YAML must be UTF-8: {e}")))?;
        let metadata = DriveEventMetadata {
            name: format!("{}.yaml", event_id.encoded_digest()),
            parents: [DriveEventStore::parent_id_for_create(self.parent)],
            app_properties: DriveEventProperties { event_id },
        };
        let boundary = Self::BOUNDARY;
        let mut body = String::new();
        body.push_str("--");
        body.push_str(boundary);
        body.push_str("\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n");
        body.push_str(
            &serde_json::to_string(&metadata)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
        );
        body.push_str("\r\n--");
        body.push_str(boundary);
        body.push_str("\r\nContent-Type: application/x-yaml\r\n\r\n");
        body.push_str(content);
        body.push_str("\r\n--");
        body.push_str(boundary);
        body.push_str("--");
        Ok(Body::from(body))
    }
}

#[derive(Deserialize)]
pub(super) struct CreatedDriveEvent {
    parents: Vec<String>,
    trashed: bool,
    #[serde(flatten)]
    metadata: DriveEventFile,
}

pub(super) struct ConfirmedDriveEvent {
    pub(super) file_id: DriveFileId,
    pub(super) digest: Sha256Hex,
}

impl CreatedDriveEvent {
    pub(super) fn confirm(
        self,
        upload: &DriveEventUpload<'_>,
    ) -> Result<ConfirmedDriveEvent, NookError> {
        let parent = upload.parent;
        let event_id = upload.checked.event_id();
        let digest = Sha256Hex::from_bytes(upload.checked.bytes());
        if self.trashed
            || !matches!(self.parents.as_slice(), [id] if id == &parent.folder_id)
            || self.metadata.id == *parent
            || DriveEventStore::drive_listed_event_id(&self.metadata)
                != ListedEvent::Event(event_id.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use nook_core::{EventLogLocation, StoreId};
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
        let location = EventLogLocation::Vault(StoreId::parse("store_testtoken11")?);
        let checked = event.checked(&location)?;
        let upload = DriveEventUpload {
            parent: &DriveEventParent::shared_folder_id("shared-folder"),
            checked: &checked,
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
        assert!(body.contains(r#""parents":["shared-folder"]"#));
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
        let location = EventLogLocation::Vault(StoreId::parse("store_testtoken11")?);
        let checked = event.checked(&location)?;
        let parent = DriveEventParent::shared_folder_id("vault");
        let upload = DriveEventUpload {
            parent: &parent,
            checked: &checked,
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
