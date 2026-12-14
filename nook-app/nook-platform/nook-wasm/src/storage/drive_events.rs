//! Google Drive immutable event file adapter.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

mod changes;
mod publication;
use crate::storage::provider_request::ProviderRequestExt;
pub(crate) use changes::{DriveCheckpoint, DriveDiscovery, DriveProbe};
use nook_core::{AnswerDefect, DriveRequest, ProtocolViolation};
pub(crate) use publication::DrivePublication;
use publication::{DriveEventLookup, VerifiedDriveWrite};

use crate::DriveStorageClient;
use futures_util::{StreamExt, TryStreamExt, stream};
#[cfg(test)]
use nook_core::GenesisImportRequest;
use nook_core::ProviderSecretText;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::str;

use super::checked_event_write::{CheckedEventWrite, ParsedLogEvent};
use super::cloud_floor::CloudFloor;
use super::drive::wire::{CreatedTime, DrivePageRequest, PageAfter, PageCompletion};
use super::event_store::{EventStore, StoredEventRead};
use super::omittable_list::OmittableList;
use super::remote_event::RemoteEventRead;
use crate::NookError;

/// Boundary conversion: Drive's optional `appProperties`, read here as declared or unattested.
#[derive(Deserialize)]
#[serde(from = "Option<ReportedProperties>")]
enum EventAttestation {
    Declared(String),
    Unattested,
}
/// Other files in a Drive account can have an empty map or unrelated keys.
/// Decode only the Nook key. A present but non-string value remains invalid.
#[derive(Deserialize)]
struct ReportedProperties {
    #[serde(default)]
    event_id: ReportedEventId,
}
#[derive(Default, Deserialize)]
#[serde(from = "String")]
enum ReportedEventId {
    #[default]
    Absent,
    Present(String),
}
impl From<String> for ReportedEventId {
    fn from(value: String) -> Self {
        Self::Present(value)
    }
}
impl From<Option<ReportedProperties>> for EventAttestation {
    fn from(properties: Option<ReportedProperties>) -> Self {
        match properties {
            Some(ReportedProperties {
                event_id: ReportedEventId::Present(id),
            }) => Self::Declared(id),
            Some(ReportedProperties {
                event_id: ReportedEventId::Absent,
            })
            | None => Self::Unattested,
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
enum ListedEvent {
    Unrelated,
    Event(String),
}
struct DriveEventCandidates<'a, I: IntoIterator<Item = Vec<u8>>> {
    event_id: &'a EventId,
    location: &'a EventLogLocation,
    candidates: I,
}
struct AcceptedDriveEvent {
    event: ParsedLogEvent,
    bytes: EventStorageBytes,
}
enum DriveCandidateSelection {
    NoFiles,
    Malformed,
    Mismatched,
    Accepted(Box<AcceptedDriveEvent>),
}
impl DriveCandidateSelection {
    /// A matching copy takes precedence over junk. A decoded wrong ID
    /// provides more specific evidence than a parse failure, in either order.
    fn include(self, incoming: Self) -> Result<Self, NookError> {
        use nook_core::EventCopyComparison;
        let Self::Accepted(other) = incoming else {
            return Ok(match self {
                Self::NoFiles | Self::Malformed => incoming,
                Self::Accepted(_) | Self::Mismatched => self,
            });
        };
        let Self::Accepted(existing) = self else {
            return Ok(Self::Accepted(other));
        };
        match existing.event.compare_copy(&other.event) {
            EventCopyComparison::KeepExisting => Ok(Self::Accepted(existing)),
            EventCopyComparison::PreferIncoming => Ok(Self::Accepted(other)),
            EventCopyComparison::Diverged => {
                Err(DriveRequest::EventRead.protocol(ProtocolViolation::EventContentDiverged))
            }
        }
    }

    fn read(self) -> Result<RemoteEventRead, NookError> {
        match self {
            Self::NoFiles => Ok(RemoteEventRead::Unavailable),
            Self::Malformed => {
                Err(DriveRequest::EventRead.malformed(AnswerDefect::UnexpectedShape))
            }
            Self::Mismatched => {
                Err(DriveRequest::EventRead.protocol(ProtocolViolation::UnexpectedEvent))
            }
            Self::Accepted(event) => Ok(RemoteEventRead::Retrieved(event.bytes)),
        }
    }

    /// For create-only publication, only a matching copy counts as stored.
    fn stored_copy(self) -> RemoteEventRead {
        match self {
            Self::Accepted(event) => RemoteEventRead::Retrieved(event.bytes),
            Self::NoFiles | Self::Malformed | Self::Mismatched => RemoteEventRead::Unavailable,
        }
    }
}
/// One admitted event file of a listing: its event, when Drive created it,
/// and the file it downloads from.
struct ListedDriveEvent {
    event_id: EventId,
    created: CreatedTime,
    file_id: String,
    checksum: DriveChecksum,
}
/// One event of a listing to read, from the files the listing named for it.
struct ListedEventRead<'a> {
    client: &'a Client,
    event_id: EventId,
    file_ids: Vec<String>,
}

use nook_core::{DriveEventParent, EventId, EventLogLocation, EventStorageBytes, LocalEventWrite};

/// Event IO under an already resolved namespace parent; see `DriveNamespace`.
pub(crate) struct DriveEventStore<'a> {
    pub(crate) token: &'a ProviderSecretText,
    pub(crate) parent: DriveEventParent,
    pub(crate) location: &'a EventLogLocation,
}

/// One page of the event listing.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveEventListResponse {
    #[serde(default)]
    incomplete_search: bool,
    files: OmittableList<DriveEventFile>,
    next_page_token: PageCompletion,
}
/// An event file row with every field the listing asks for.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveEventFile {
    id: String,
    name: String,
    app_properties: EventAttestation,
    created_time: CreatedTime,
    #[serde(default)]
    sha256_checksum: DriveChecksum,
}

/// Drive computes a checksum for binary content when available. Absence is
/// never evidence that two revisions contain identical bytes.
#[derive(Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(from = "nook_core::Sha256Hex")]
enum DriveChecksum {
    #[default]
    Unknown,
    Known(nook_core::Sha256Hex),
}
impl From<nook_core::Sha256Hex> for DriveChecksum {
    fn from(value: nook_core::Sha256Hex) -> Self {
        Self::Known(value)
    }
}
#[derive(Serialize)]
struct DriveEventProperties {
    event_id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DriveEventMetadata<'a> {
    name: &'a str,
    parents: [&'a str; 1],
    app_properties: DriveEventProperties,
}

const SHA256_BASE64URL_LEN: usize = 43;

impl DriveEventStore<'_> {
    fn is_sha256_base64url_digest(digest: &str) -> bool {
        digest.len() == SHA256_BASE64URL_LEN
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    }
}

/// Accept Drive list rows only when the filename digest matches Nook's
/// `appProperties.event_id`. Name-only `{digest}.yaml` junk is ignored so assess
/// / sync do not download leftover non-event files.
impl DriveEventStore<'_> {
    fn drive_listed_event_id(file: &DriveEventFile) -> ListedEvent {
        let EventAttestation::Declared(id) = &file.app_properties else {
            return ListedEvent::Unrelated;
        };
        let name = &file.name;
        let Some(digest) = name.strip_suffix(".yaml") else {
            return ListedEvent::Unrelated;
        };
        if !Self::is_sha256_base64url_digest(digest) {
            return ListedEvent::Unrelated;
        }
        let expected = format!("sha256u:{digest}");
        if id == &expected {
            ListedEvent::Event(expected)
        } else {
            ListedEvent::Unrelated
        }
    }
    /// The admitted event files of one page's rows; the event id is parsed
    /// here, once.
    fn listed_events_from_rows(
        rows: Vec<DriveEventFile>,
    ) -> Result<Vec<ListedDriveEvent>, NookError> {
        let mut events = Vec::new();
        for file in rows {
            if let ListedEvent::Event(event_id) = Self::drive_listed_event_id(&file) {
                events.push(ListedDriveEvent {
                    event_id: EventId::parse(&event_id)?,
                    created: file.created_time,
                    file_id: file.id,
                    checksum: file.sha256_checksum,
                });
            }
        }
        Ok(events)
    }

    /// Each listed event with the files that hold it, duplicates together.
    fn files_by_event(listed: Vec<ListedDriveEvent>) -> BTreeMap<EventId, Vec<String>> {
        let mut files: BTreeMap<EventId, Vec<String>> = BTreeMap::new();
        for event in listed {
            files.entry(event.event_id).or_default().push(event.file_id);
        }
        files
    }
}

/// Select content-addressed event bytes from same-name Drive candidates.
///
/// Unreadable or wrong-id candidates are skipped so a junk/empty duplicate cannot
/// block a valid event file. Divergent valid events for one id are corruption.
impl DriveEventStore<'_> {
    fn select_matching_drive_event_bytes(
        request: DriveEventCandidates<'_, impl IntoIterator<Item = Vec<u8>>>,
    ) -> Result<DriveCandidateSelection, NookError> {
        let DriveEventCandidates {
            event_id,
            location,
            candidates,
        } = request;
        let mut selected = DriveCandidateSelection::NoFiles;
        for bytes in candidates {
            let Ok(event) = ParsedLogEvent::parse(&bytes, location) else {
                selected = selected.include(DriveCandidateSelection::Malformed)?;
                continue;
            };
            let candidate = match event.id() {
                Ok(id) if id == *event_id => {
                    DriveCandidateSelection::Accepted(Box::new(AcceptedDriveEvent {
                        event,
                        bytes: bytes.into(),
                    }))
                }
                Ok(_) => DriveCandidateSelection::Mismatched,
                Err(_) => DriveCandidateSelection::Malformed,
            };
            selected = selected.include(candidate)?;
        }
        Ok(selected)
    }

    fn parent_query_fragment(parent: &DriveEventParent) -> String {
        format!(
            "'{}' in parents",
            parent.folder_id.replace('\\', "\\\\").replace('\'', "\\'")
        )
    }

    fn parent_id_for_create(parent: &DriveEventParent) -> &str {
        parent.folder_id.as_str()
    }

    /// When Drive created each event file in this namespace: one entry per
    /// event, read from the listing alone. Duplicate files of one event
    /// count once.
    pub(crate) async fn list_drive_event_times(
        &self,
        floor: CloudFloor,
    ) -> Result<Vec<nook_core::ProviderVaultTime>, NookError> {
        let mut events = BTreeMap::new();
        for listed in self.list_drive_events().await? {
            events.entry(listed.event_id).or_insert(listed.created);
        }
        // Metadata can reveal rollback, but only a validated log may advance the floor.
        floor.check(&events.keys().cloned().collect()).await?;
        events.values().map(CreatedTime::provider_time).collect()
    }

    async fn list_drive_events(&self) -> Result<Vec<ListedDriveEvent>, NookError> {
        // Drive name contains is prefix-only. List this folder and validate
        // the digest, extension and app properties together in Rust.
        let query = format!(
            "{} and trashed=false",
            Self::parent_query_fragment(&self.parent)
        );
        self.list_query(&query).await
    }

    async fn list_query(&self, query: &str) -> Result<Vec<ListedDriveEvent>, NookError> {
        let token = self.token.expose();
        let url = format!(
            "https://www.googleapis.com/drive/v3/files?q={}&fields=nextPageToken,incompleteSearch,files(id,name,appProperties,createdTime,sha256Checksum)&pageSize=1000",
            urlencoding::encode(query)
        );
        let client = Client::new();
        let mut event_ids = Vec::new();
        let mut page_token = DrivePageRequest::FirstPage;
        let mut seen = BTreeSet::new();

        loop {
            let mut request_url = url.clone();
            if let DrivePageRequest::Continuation(page) = &page_token {
                request_url.push_str("&pageToken=");
                request_url.push_str(&urlencoding::encode(page));
            }

            let DriveEventListResponse {
                files,
                incomplete_search,
                next_page_token,
            } = DriveRequest::EventList
                .json(DriveStorageClient::fresh(client.get(&request_url)).bearer_auth(token))
                .await?;
            if incomplete_search {
                return Err(DriveRequest::EventList.protocol(ProtocolViolation::IncompleteListing));
            }
            event_ids.extend(Self::listed_events_from_rows(files.into_rows())?);
            if let PageCompletion::Continue(token) = &next_page_token
                && (token.trim().is_empty() || !seen.insert(token.clone()))
            {
                return Err(
                    DriveRequest::EventList.protocol(ProtocolViolation::InvalidContinuation)
                );
            }
            page_token = match DrivePageRequest::after(next_page_token) {
                PageAfter::Next(next) => next,
                PageAfter::Done => break,
            };
        }
        Ok(event_ids)
    }

    /// Every event in this namespace, from one listing: each event downloads
    /// from the files the listing names, several at a time, instead of one
    /// name lookup and one download per event in turn.
    async fn read_drive_events(&self) -> Result<Vec<StoredEventRead>, NookError> {
        let client = Client::new();
        stream::iter(Self::files_by_event(self.list_drive_events().await?))
            .map(|(event_id, file_ids)| {
                self.read_listed_event(ListedEventRead {
                    client: &client,
                    event_id,
                    file_ids,
                })
            })
            .buffered(<Self as EventStore>::READ_CONCURRENCY)
            .try_collect()
            .await
    }

    async fn read_listed_event(
        &self,
        read: ListedEventRead<'_>,
    ) -> Result<StoredEventRead, NookError> {
        let selected = self.select_listed_event(&read).await?;
        Ok(StoredEventRead {
            event_id: read.event_id,
            read: selected.read()?,
        })
    }

    async fn select_listed_event(
        &self,
        read: &ListedEventRead<'_>,
    ) -> Result<DriveCandidateSelection, NookError> {
        let token = self.token.expose();
        let mut candidates = Vec::with_capacity(read.file_ids.len());
        for file_id in &read.file_ids {
            candidates.push(Self::download_drive_event_file(read.client, token, file_id).await?);
        }
        Self::select_matching_drive_event_bytes(DriveEventCandidates {
            event_id: &read.event_id,
            location: self.location,
            candidates,
        })
    }

    async fn read_drive_event(&self, event_id: &EventId) -> Result<DriveEventLookup, NookError> {
        let query = format!(
            "name = '{}.yaml' and {} and trashed=false",
            event_id.encoded_digest(),
            Self::parent_query_fragment(&self.parent)
        );
        let listing = self.list_query(&query).await?;
        let mut files = BTreeMap::new();
        for event in listing {
            if event.event_id != *event_id
                || event.file_id.trim().is_empty()
                || files.insert(event.file_id, event.checksum).is_some()
            {
                return Err(DriveRequest::EventList.protocol(ProtocolViolation::DuplicateId));
            }
        }
        let selection = self
            .select_listed_event(&ListedEventRead {
                client: &Client::new(),
                event_id: event_id.clone(),
                file_ids: files.keys().cloned().collect(),
            })
            .await?;
        Ok(DriveEventLookup { selection, files })
    }

    async fn download_drive_event_file(
        client: &reqwest::Client,
        token: &str,
        file_id: &str,
    ) -> Result<Vec<u8>, NookError> {
        let download_url = format!(
            "https://www.googleapis.com/drive/v3/files/{}?alt=media",
            urlencoding::encode(file_id)
        );
        let download = DriveRequest::EventRead
            .successful(DriveStorageClient::fresh(client.get(&download_url)).bearer_auth(token))
            .await?;
        let bytes = download
            .bytes()
            .await
            .map_err(|_| DriveRequest::EventRead.malformed(AnswerDefect::Unreadable))?;
        Ok(bytes.to_vec())
    }

    /// The same event already stored is a success; other bytes fail. The
    /// created file's id is required in Drive's answer.
    async fn put_drive_event(
        &self,
        checked: &CheckedEventWrite<'_>,
    ) -> Result<VerifiedDriveWrite, NookError> {
        if checked.location() != self.location {
            return Err(DriveRequest::EventCreate.protocol(ProtocolViolation::InvalidTarget));
        }
        let token = self.token.expose();
        let parent = &self.parent;
        let event_id = checked.event_id();
        let bytes = checked.bytes();
        let lookup = self.read_drive_event(event_id).await?;
        match lookup.selection.stored_copy() {
            RemoteEventRead::Retrieved(existing) if checked.matches(existing.as_ref()) => {
                return Ok(VerifiedDriveWrite {
                    files: lookup.files,
                    digest: nook_core::Sha256Hex::from_bytes(existing.as_ref()),
                });
            }
            RemoteEventRead::Retrieved(_) => {
                return Err(
                    DriveRequest::EventCreate.protocol(ProtocolViolation::EventContentDiverged)
                );
            }
            RemoteEventRead::Unavailable => {}
        }
        let file_name = format!("{}.yaml", event_id.encoded_digest());
        let content = str::from_utf8(bytes)
            .map_err(|e| NookError::Serialization(format!("Event YAML must be UTF-8: {e}")))?;
        let (boundary, body) = Self::event_upload_body(parent, event_id, &file_name, content)
            .map_err(|error| NookError::Serialization(error.to_string()))?;

        let client = Client::new();
        let created: publication::CreatedDriveEvent = DriveRequest::EventCreate
            .json(
                client
                    .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart")
                    .query(&[(
                        "fields",
                        "id,name,parents,trashed,appProperties,createdTime,sha256Checksum",
                    )])
                    .bearer_auth(token)
                    .header(
                        "Content-Type",
                        format!("multipart/related; boundary={boundary}"),
                    )
                    .body(body),
            )
            .await?;
        let digest = nook_core::Sha256Hex::from_bytes(bytes);
        let file_id = created.confirm(&self.parent, event_id, &digest)?;
        if Self::download_drive_event_file(&client, token, &file_id).await? != bytes {
            return Err(DriveRequest::EventRead.protocol(ProtocolViolation::EventContentDiverged));
        }
        let mut files = lookup.files;
        if files
            .insert(file_id, DriveChecksum::Known(digest.clone()))
            .is_some()
        {
            return Err(DriveRequest::EventCreate.protocol(ProtocolViolation::DuplicateId));
        }
        Ok(VerifiedDriveWrite { files, digest })
    }

    fn event_upload_body(
        parent: &DriveEventParent,
        event_id: &EventId,
        file_name: &str,
        content: &str,
    ) -> serde_json::Result<(String, String)> {
        let metadata = DriveEventMetadata {
            name: file_name,
            parents: [Self::parent_id_for_create(parent)],
            app_properties: DriveEventProperties {
                event_id: event_id.to_string(),
            },
        };
        let boundary = "nook_event_boundary";
        let mut body = String::new();
        body.push_str("--");
        body.push_str(boundary);
        body.push_str("\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n");
        body.push_str(&serde_json::to_string(&metadata)?);
        body.push_str("\r\n--");
        body.push_str(boundary);
        body.push_str("\r\nContent-Type: application/x-yaml\r\n\r\n");
        body.push_str(content);
        body.push_str("\r\n--");
        body.push_str(boundary);
        body.push_str("--");
        Ok((boundary.to_owned(), body))
    }
}

impl EventStore for DriveEventStore<'_> {
    async fn event_ids(&self) -> Result<BTreeSet<EventId>, NookError> {
        Ok(self
            .list_drive_events()
            .await?
            .into_iter()
            .map(|listed| listed.event_id)
            .collect())
    }

    /// No file of the event's name in the namespace folder reads as an
    /// event the namespace does not hold.
    async fn read(&self, event_id: &EventId) -> Result<RemoteEventRead, NookError> {
        self.read_drive_event(event_id).await?.selection.read()
    }

    /// Delete the namespace folder, which is this store's parent.
    async fn delete_events(&self) -> Result<(), NookError> {
        DriveRequest::NamespaceDelete
            .successful(
                Client::new()
                    .delete(format!(
                        "https://www.googleapis.com/drive/v3/files/{}",
                        urlencoding::encode(self.parent.folder_id.as_str())
                    ))
                    .bearer_auth(self.token.expose())
                    .query(&[("supportsAllDrives", "true")]),
            )
            .await?;
        Ok(())
    }

    /// One listing and several downloads at once, instead of one name lookup
    /// and one download per event.
    async fn events(&self) -> Result<Vec<LocalEventWrite>, NookError> {
        self.read_drive_events()
            .await?
            .into_iter()
            .map(|entry| match entry.read {
                RemoteEventRead::Retrieved(bytes) => Ok(LocalEventWrite {
                    event_id: entry.event_id,
                    bytes,
                }),
                RemoteEventRead::Unavailable => {
                    Err(DriveRequest::EventRead.protocol(ProtocolViolation::MissingEvent))
                }
            })
            .collect::<Result<Vec<_>, NookError>>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{
        Ed25519Signature, EventId, GenesisImportPayload, IsoTimestamp, SigningIdentity, StoreId,
        VaultEvent,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    struct EventFixture(EventId, VaultEvent, Vec<u8>);

    impl EventFixture {
        fn new() -> anyhow::Result<Self> {
            let (keyring, _seed) = SigningIdentity::generate()?;
            let event = VaultEvent::build_genesis_import_event(GenesisImportRequest {
                store_id: &StoreId::parse("store_testtoken11")?,
                actor_id: &keyring.actor_id()?,
                key_epoch: &EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?,
                payload: GenesisImportPayload {
                    source_content_hash: nook_auth2::Sha256Hex::from_trusted("deadbeef".repeat(8)),
                    secrets: vec![],
                },
                created_at: &IsoTimestamp::from_trusted("2026-06-28T00:00:00Z".to_owned()),
                signing_key: keyring.signing_key(),
            })?;
            let event_id = event.id()?;
            let bytes = VaultEvent::serialize_event_storage_yaml(&event)?.into();
            Ok(Self(event_id, event, bytes))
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
    fn select_matching_skips_unreadable_duplicate_and_keeps_valid_event() -> anyhow::Result<()> {
        let EventFixture(event_id, _, bytes) = EventFixture::new()?;
        let selected = DriveEventStore::select_matching_drive_event_bytes(DriveEventCandidates {
            location: &EventLogLocation::Vault(StoreId::parse("store_testtoken11")?),
            event_id: &event_id,
            candidates: [b"not yaml".to_vec(), bytes.clone(), Vec::new()],
        })?;
        assert_eq!(selected.read()?, RemoteEventRead::Retrieved(bytes.into()));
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
    fn a_malformed_group_is_not_a_missing_drive_event() -> anyhow::Result<()> {
        use nook_core::{ProviderFailure, ProviderFailureCause, ProviderRequest};
        let EventFixture(event_id, _, _) = EventFixture::new()?;
        let location = EventLogLocation::Keyring(nook_core::KeyringId::generate()?);
        let malformed = || {
            DriveEventStore::select_matching_drive_event_bytes(DriveEventCandidates {
                location: &location,
                event_id: &event_id,
                candidates: [b"not yaml".to_vec(), b"{bad:".to_vec()],
            })
        };
        assert_eq!(malformed()?.stored_copy(), RemoteEventRead::Unavailable);
        assert!(matches!(
            malformed()?.read(),
            Err(NookError::Provider(ProviderFailure {
                request: ProviderRequest::GoogleDrive(DriveRequest::EventRead),
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
            }))
        ));
        let absent = DriveEventStore::select_matching_drive_event_bytes(DriveEventCandidates {
            location: &location,
            event_id: &event_id,
            candidates: [],
        })?;
        assert_eq!(absent.read()?, RemoteEventRead::Unavailable);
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
    fn select_matching_accepts_identical_duplicates() -> anyhow::Result<()> {
        let EventFixture(event_id, _, bytes) = EventFixture::new()?;
        let selected = DriveEventStore::select_matching_drive_event_bytes(DriveEventCandidates {
            location: &EventLogLocation::Vault(StoreId::parse("store_testtoken11")?),
            event_id: &event_id,
            candidates: [bytes.clone(), bytes.clone()],
        })?;
        assert_eq!(selected.read()?, RemoteEventRead::Retrieved(bytes.into()));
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
    fn select_matching_rejects_same_id_divergent_envelopes() -> anyhow::Result<()> {
        let EventFixture(event_id, mut event, bytes) = EventFixture::new()?;
        event.signature = Ed25519Signature::from_trusted(format!("ed25519:{}", "11".repeat(64)));
        let divergent = VaultEvent::serialize_event_storage_yaml(&event)?.into();
        let err = DriveEventStore::select_matching_drive_event_bytes(DriveEventCandidates {
            location: &EventLogLocation::Vault(StoreId::parse("store_testtoken11")?),
            event_id: &event_id,
            candidates: [bytes, divergent],
        })
        .err()
        .ok_or_else(|| anyhow::anyhow!("expected divergent duplicate corruption"))?;
        assert!(
            matches!(
                err,
                NookError::Provider(nook_core::ProviderFailure {
                    cause: nook_core::ProviderFailureCause::Protocol(
                        ProtocolViolation::EventContentDiverged
                    ),
                    ..
                })
            ),
            "unexpected error: {err}"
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
    fn a_wrong_event_id_is_distinct_from_a_malformed_or_missing_event() -> anyhow::Result<()> {
        use nook_core::{ProviderFailure, ProviderFailureCause, ProviderRequest};
        let EventFixture(event_id, _, _) = EventFixture::new()?;
        let EventFixture(other_id, _, other_bytes) = EventFixture::new()?;
        assert_ne!(event_id, other_id);
        let selected = DriveEventStore::select_matching_drive_event_bytes(DriveEventCandidates {
            location: &EventLogLocation::Vault(StoreId::parse("store_testtoken11")?),
            event_id: &event_id,
            candidates: [other_bytes, Vec::new()],
        })?;
        assert!(matches!(
            selected.read(),
            Err(NookError::Provider(ProviderFailure {
                request: ProviderRequest::GoogleDrive(DriveRequest::EventRead),
                cause: ProviderFailureCause::Protocol(ProtocolViolation::UnexpectedEvent),
            }))
        ));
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
    fn multipart_upload_body_preserves_parent_event_id_and_yaml() -> anyhow::Result<()> {
        let event_id = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        let parent = DriveEventParent::shared_folder_id("shared-folder");
        let (boundary, body) =
            DriveEventStore::event_upload_body(&parent, &event_id, "event.yaml", "event: yaml")?;
        assert_eq!(boundary, "nook_event_boundary");
        assert!(body.contains("\"name\":\"event.yaml\""));
        assert!(body.contains("\"parents\":[\"shared-folder\"]"));
        assert!(body.contains(&format!("\"event_id\":\"{}\"", event_id)));
        assert!(body.contains("Content-Type: application/x-yaml"));
        assert!(body.contains("\r\n\r\nevent: yaml\r\n--nook_event_boundary--"));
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
    fn shared_folder_queries_scope_to_the_vault_folder() {
        let shared = DriveEventParent::shared_folder_id("owner's-folder");
        assert_eq!(
            DriveEventStore::parent_query_fragment(&shared),
            "'owner\\'s-folder' in parents"
        );
        assert_eq!(
            DriveEventStore::parent_id_for_create(&shared),
            "owner's-folder"
        );
    }

    const FIRST: &str = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
    const SECOND: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

    fn row(id: &str, digest: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "name": format!("{digest}.yaml"),
            "appProperties": {"event_id": format!("sha256u:{digest}")},
            "createdTime": "2026-11-01T12:00:00Z",
        })
    }

    fn listed(page: DriveEventListResponse) -> anyhow::Result<Vec<String>> {
        Ok(
            DriveEventStore::listed_events_from_rows(page.files.into_rows())?
                .into_iter()
                .map(|listed| listed.event_id.to_string())
                .collect(),
        )
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn a_listing_admits_only_complete_rows_whose_name_and_property_agree() -> anyhow::Result<()> {
        let name = format!("{FIRST}.yaml");
        let unattested = serde_json::json!({
            "id": "plain", "name": name, "appProperties": null, "createdTime": "2026-11-01T12:00:00Z",
        });
        let wrong = serde_json::json!({
            "id": "wrong", "name": name, "appProperties": {"event_id": "wrong"},
            "createdTime": "2026-11-01T12:00:00Z",
        });
        let no_time = serde_json::json!({
            "id": "timeless", "name": name, "appProperties": {"event_id": format!("sha256u:{FIRST}")},
        });
        let page: DriveEventListResponse = serde_json::from_value(serde_json::json!({
            "files": [
                row("file-a", FIRST),
                unattested,
                wrong,
                {"id": "notes", "name": "notes.yaml", "createdTime": "2026-11-01T12:00:00Z"},
            ],
            "nextPageToken": "next",
        }))?;
        assert_eq!(
            page.next_page_token,
            PageCompletion::Continue("next".to_owned())
        );
        assert_eq!(listed(page)?, [format!("sha256u:{FIRST}")]);
        for invalid in [
            no_time,
            serde_json::json!({"name": 3}),
            serde_json::Value::Null,
        ] {
            let page = serde_json::json!({"files": [row("file-a", FIRST), invalid]});
            assert!(serde_json::from_value::<DriveEventListResponse>(page).is_err());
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
    fn a_last_page_may_omit_its_files_and_its_token() -> anyhow::Result<()> {
        let page: DriveEventListResponse = serde_json::from_str("{}")?;
        assert_eq!(page.next_page_token, PageCompletion::Complete);
        assert!(listed(page)?.is_empty());
        assert!(serde_json::from_str::<DriveEventListResponse>(r#"{"nextPageToken":2}"#).is_err());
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
    fn one_listing_names_every_file_each_event_downloads_from() -> anyhow::Result<()> {
        let page: DriveEventListResponse = serde_json::from_value(serde_json::json!({
            "files": [row("file-a", FIRST), row("file-b", SECOND), row("file-a-copy", FIRST)],
        }))?;
        let files = DriveEventStore::files_by_event(DriveEventStore::listed_events_from_rows(
            page.files.into_rows(),
        )?);
        let by_event: Vec<(String, Vec<String>)> = files
            .into_iter()
            .map(|(event_id, ids)| (event_id.to_string(), ids))
            .collect();
        assert_eq!(
            by_event,
            vec![
                (format!("sha256u:{SECOND}"), vec!["file-b".to_owned()]),
                (
                    format!("sha256u:{FIRST}"),
                    vec!["file-a".to_owned(), "file-a-copy".to_owned()]
                ),
            ]
        );
        assert!(DriveEventStore::is_sha256_base64url_digest(FIRST));
        assert!(!DriveEventStore::is_sha256_base64url_digest("short"));
        Ok(())
    }
}
