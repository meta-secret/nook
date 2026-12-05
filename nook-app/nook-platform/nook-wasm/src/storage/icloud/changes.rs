//! In-memory `CloudKit` custom-zone index. A cursor and the complete set of
//! candidates it describes move together. Neither is evidence of admission.

mod checkpoint;
use crate::storage::ResumeEvidence;
pub(crate) use checkpoint::ICloudCheckpoint;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::{Hash, Hasher};
use std::mem;

use nook_core::{
    EventId, EventLogLocation, ICloudShareRole, ICloudSharedTarget, PlacedNamespace,
    ProviderSecretText, VaultPlacement,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};

use super::ICloudLocation;
use super::wire::{EventIdentity, FieldText, ICloudRecord, ICloudRecordReference, ICloudZone};
use super::{
    ICLOUD_CONTENT_FIELD, ICLOUD_EVENT_ID_FIELD, ICLOUD_EVENT_RECORD_TYPE, ICLOUD_LOCATION_FIELD,
    ICloudEventStore,
};
use crate::NookError;
use crate::storage::event_store::EventStore;

pub(crate) struct ICloudDiscoveryRequest<'a> {
    pub(crate) location: &'a EventLogLocation,
    pub(crate) discovery: &'a mut ICloudDiscovery,
}

pub(crate) struct ICloudListing {
    pub(crate) placement: VaultPlacement,
    pub(crate) ids: BTreeSet<EventId>,
}

/// The manager drops discovery on a change of authenticated connection.
/// Within a connection a cursor is private to one share, role and logical log.
#[derive(Default)]
pub(crate) struct ICloudDiscovery(DiscoveryState);

#[derive(Default)]
enum DiscoveryState {
    #[default]
    Cold,
    Transient,
    Current(Box<ZoneIndex>),
    Restored(Box<ZoneIndex>),
}

struct ZoneIndex {
    target: ICloudSharedTarget,
    location: EventLogLocation,
    since: ZoneHistory,
    caller: ResumeEvidence<nook_core::Sha256Hex>,
    records: BTreeMap<PlacedNamespace, BTreeMap<RecordName, EventId>>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct RecordName(String);

#[derive(Serialize, PartialEq, Eq)]
#[serde(untagged)]
enum ZoneHistory {
    Full,
    Since(ProviderSecretText),
}

impl Hash for ZoneHistory {
    fn hash<H: Hasher>(&self, state: &mut H) {
        mem::discriminant(self).hash(state);
        if let Self::Since(token) = self {
            token.expose().hash(state);
        }
    }
}

impl ZoneHistory {
    fn is_full(&self) -> bool {
        matches!(self, Self::Full)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangesRequest<'a> {
    zones: [RequestedZone<'a>; 1],
    desired_keys: [&'static str; 3],
    desired_record_types: [&'static str; 1],
    results_limit: u16,
}

#[derive(Serialize)]
struct RequestedZone<'a> {
    #[serde(rename = "zoneID")]
    zone: ICloudZone,
    #[serde(rename = "syncToken", skip_serializing_if = "ZoneHistory::is_full")]
    since: &'a ZoneHistory,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ChangesResponse {
    Refused(Refusal),
    Fetched { zones: [ZoneResult; 1] },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ZoneResult {
    Refused(Refusal),
    Fetched(ZonePage),
}

#[derive(Deserialize)]
struct Refusal {
    #[serde(rename = "serverErrorCode")]
    code: ChangeError,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum ChangeError {
    ChangeTokenExpired,
    SyncTokenExpired,
    ZoneNotFound,
    AccessDenied,
    #[serde(other)]
    Other,
}

impl Refusal {
    fn error(self) -> NookError {
        let reason = match self.code {
            ChangeError::ChangeTokenExpired | ChangeError::SyncTokenExpired => {
                "change token expired"
            }
            ChangeError::ZoneNotFound => "zone not found",
            ChangeError::AccessDenied => "access denied",
            ChangeError::Other => "request refused",
        };
        NookError::ICloud(format!("CloudKit zone changes: {reason}"))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZonePage {
    #[serde(rename = "zoneID")]
    zone: ReturnedZone,
    sync_token: ProviderSecretText,
    more_coming: bool,
    records: Vec<RecordResult>,
}

/// `CloudKit` defaults an omitted owner to the current account. Only a
/// private-database lookup can therefore omit this field.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReturnedZone {
    zone_name: String,
    #[serde(default)]
    owner_record_name: ZoneOwner,
}

#[derive(Deserialize, Default)]
#[serde(untagged)]
enum ZoneOwner {
    Named(String),
    #[serde(skip)]
    #[default]
    CurrentAccount,
}

impl ReturnedZone {
    fn matches(&self, target: &ICloudSharedTarget) -> bool {
        self.zone_name == target.zone_name
            && match &self.owner_record_name {
                ZoneOwner::Named(name) => *name == target.owner_record_name,
                ZoneOwner::CurrentAccount => target.role == ICloudShareRole::Owner,
            }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RecordResult {
    Refused(Refusal),
    Changed(ChangedRecord),
}

#[derive(Deserialize)]
struct ChangedRecord {
    #[serde(rename = "recordType", default)]
    kind: RecordKind,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    parent: RecordParent,
    #[serde(flatten)]
    record: ICloudRecord,
}

#[derive(Default, Deserialize)]
#[serde(untagged)]
enum RecordParent {
    Named(ICloudRecordReference),
    #[serde(skip)]
    #[default]
    Missing,
}

impl ChangedRecord {
    /// An id excludes the signature. Verify the full signed envelope even
    /// after expiry or restart when the new feed repeats a known id.
    fn verify(
        record: &ICloudRecord,
        placed: &PlacedNamespace,
        expected: &EventId,
    ) -> Result<(), NookError> {
        let FieldText::Text(content) = record.content() else {
            return Err(NookError::CloudInventoryConflict);
        };
        let bytes = content.into_bytes().into();
        let id = match placed.location() {
            EventLogLocation::Identity(identity) => {
                nook_core::IdentityEvent::parse_storage_bytes(&bytes)
                    .and_then(|event| event.validate_envelope(identity))
            }
            EventLogLocation::Vault(store) => {
                nook_core::VaultEvent::parse_remote_event_storage_bytes(&bytes)
                    .and_then(|event| event.validate_envelope(store))
            }
        }
        .map_err(|_| NookError::CloudInventoryConflict)?;
        if &id != expected {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(())
    }
}

/// Tombstones can omit the type; live records must match the requested projection.
#[derive(Default, Deserialize)]
enum RecordKind {
    #[default]
    Unspecified,
    NookLogEvent,
}

impl ZoneIndex {
    fn start(
        target: &ICloudSharedTarget,
        location: &EventLogLocation,
        prior: ICloudDiscovery,
    ) -> Self {
        if let DiscoveryState::Current(index) = prior.0
            && index.target == *target
            && index.location == *location
        {
            return *index;
        }
        Self {
            target: target.clone(),
            location: location.clone(),
            since: ZoneHistory::Full,
            caller: ResumeEvidence::Cold,
            records: BTreeMap::new(),
        }
    }

    fn request(&self) -> ChangesRequest<'_> {
        ChangesRequest {
            zones: [RequestedZone {
                zone: ICloudEventStore::icloud_zone_id(&self.target),
                since: &self.since,
            }],
            desired_keys: [
                ICLOUD_LOCATION_FIELD,
                ICLOUD_EVENT_ID_FIELD,
                ICLOUD_CONTENT_FIELD,
            ],
            desired_record_types: [ICLOUD_EVENT_RECORD_TYPE],
            results_limit: 200,
        }
    }

    fn apply(mut self, page: ZonePage) -> Result<Self, NookError> {
        if !page.zone.matches(&self.target) {
            return Err(NookError::ICloud(
                "CloudKit returned a different zone".into(),
            ));
        }

        for result in page.records {
            let change = match result {
                RecordResult::Refused(failure) => return Err(failure.error()),
                RecordResult::Changed(change) => change,
            };
            let record = change.record;
            if change.deleted {
                if record.record_name == self.target.root_record_name {
                    return Err(NookError::CloudInventoryConflict);
                }
                let name = RecordName(record.record_name);
                for records in self.records.values_mut() {
                    records.remove(&name);
                }
                continue;
            }
            if !matches!(change.kind, RecordKind::NookLogEvent) {
                return Err(NookError::ICloud(
                    "CloudKit event is missing its record type".into(),
                ));
            }
            let FieldText::Text(location) = record.location() else {
                return Err(NookError::ICloud(
                    "CloudKit event is missing its location".into(),
                ));
            };
            // The SDK creates one NookLogEvent as the share root. It is
            // deliberately outside all event logs and has no event id.
            if record.record_name == self.target.root_record_name {
                if location == "share-root" && record.event_id() == EventIdentity::Missing {
                    continue;
                }
                return Err(NookError::CloudInventoryConflict);
            }
            let Some(placed) = PlacedNamespace::from_cloudkit_tag(&location) else {
                return Err(NookError::ICloud("Invalid CloudKit event location".into()));
            };

            let EventIdentity::Declared(id) = record.event_id() else {
                return Err(NookError::ICloud("CloudKit event is missing its id".into()));
            };
            let id = EventId::parse(&id)
                .map_err(|_| NookError::ICloud("Invalid CloudKit event id".into()))?;
            if record.record_name != ICloudEventStore::icloud_event_record_name(&location, &id) {
                return Err(NookError::ICloud(
                    "CloudKit event record name mismatch".into(),
                ));
            }
            if placed.location() != &self.location {
                continue;
            }
            if !matches!(change.parent, RecordParent::Named(parent) if parent.record_name == self.target.root_record_name)
            {
                return Err(NookError::CloudInventoryConflict);
            }
            ChangedRecord::verify(&record, &placed, &id)?;
            if self
                .records
                .entry(placed)
                .or_default()
                .insert(RecordName(record.record_name), id)
                .is_some()
            {
                // An immutable record may not be modified under a known id.
                return Err(NookError::CloudInventoryConflict);
            }
        }
        self.records.retain(|_, records| !records.is_empty());
        self.since = ZoneHistory::Since(page.sync_token);
        Ok(self)
    }

    fn listing(&self) -> Result<ICloudListing, NookError> {
        let placement = match &self.location {
            EventLogLocation::Identity(identity) => {
                VaultPlacement::Filed(PlacedNamespace::identity_log(identity.clone()))
            }
            EventLogLocation::Vault(store) => {
                VaultPlacement::of(store, self.records.keys().cloned().collect())?
            }
        };
        let ids = self
            .records
            .values()
            .flat_map(|records| records.values().cloned())
            .collect();
        Ok(ICloudListing { placement, ids })
    }
}

impl ICloudLocation<'_> {
    async fn change_page(
        &self,
        client: &Client,
        index: &ZoneIndex,
    ) -> Result<ZoneResult, NookError> {
        let request = client
            .post(ICloudEventStore::icloud_database_url(
                &self.share,
                "changes/zone",
            ))
            .query(&ICloudEventStore::icloud_auth_query(self.token.expose()))
            .json(&index.request());
        // Do not propagate reqwest's URL (it includes ckWebAuthToken), the
        // opaque change token, or a provider-supplied error body.
        let response = request
            .send()
            .await
            .map_err(|_| NookError::ICloud("CloudKit zone changes request failed".into()))?;
        let status = response.status();
        if !status.is_success()
            && !matches!(
                status,
                reqwest::StatusCode::GONE | reqwest::StatusCode::BAD_REQUEST
            )
        {
            return Err(ICloudEventStore::icloud_error(status, ""));
        }
        let reply: ChangesResponse = response
            .json()
            .await
            .map_err(|_| NookError::ICloud("Invalid CloudKit zone changes response".into()))?;
        match reply {
            ChangesResponse::Refused(error)
            | ChangesResponse::Fetched {
                zones: [ZoneResult::Refused(error)],
            } => Ok(ZoneResult::Refused(error)),
            ChangesResponse::Fetched {
                zones: [ZoneResult::Fetched(page)],
            } if status.is_success() => Ok(ZoneResult::Fetched(page)),
            ChangesResponse::Fetched { .. } => Err(ICloudEventStore::icloud_error(status, "")),
        }
    }

    /// The default zone does not expose `CloudKit` change history.
    async fn query_listing(&self, location: &EventLogLocation) -> Result<ICloudListing, NookError> {
        let placement = match location {
            EventLogLocation::Identity(identity) => {
                VaultPlacement::Filed(PlacedNamespace::identity_log(identity.clone()))
            }
            EventLogLocation::Vault(store) => VaultPlacement::of(
                store,
                ICloudEventStore::find_icloud_vault(self.token, &self.share, store).await?,
            )?,
        };
        let ids = match &placement {
            VaultPlacement::Filed(placed) => self.store(placed).event_ids().await?,
            VaultPlacement::Unfiled => BTreeSet::new(),
        };
        Ok(ICloudListing { placement, ids })
    }

    pub(crate) async fn discover(
        &self,
        request: ICloudDiscoveryRequest<'_>,
    ) -> Result<ICloudListing, NookError> {
        let ICloudDiscoveryRequest {
            location,
            discovery,
        } = request;
        // Taking the previous index first leaves a cold start on any error,
        // including expiry, loss of access or cancellation between pages.
        let prior = mem::take(discovery);
        if self.share.zone_name == "_defaultZone" {
            if matches!(prior.0, DiscoveryState::Restored(_)) {
                return Err(NookError::CloudInventoryConflict);
            }
            return self.query_listing(location).await;
        }
        let client = Client::new();
        let mut restored = matches!(prior.0, DiscoveryState::Restored(_));
        let mut index = self.authorized_index(&client, location, prior).await?;
        let mut previous = HashSet::new();
        loop {
            let page = match self.change_page(&client, &index).await? {
                ZoneResult::Fetched(page) => page,
                ZoneResult::Refused(Refusal {
                    code: ChangeError::ChangeTokenExpired | ChangeError::SyncTokenExpired,
                }) if restored && !index.since.is_full() => {
                    // Restart only once, only for an explicitly expired
                    // restored token, with the same live caller and floor.
                    restored = false;
                    index.since = ZoneHistory::Full;
                    index.records.clear();
                    previous.clear();
                    continue;
                }
                ZoneResult::Refused(error) => return Err(error.error()),
            };
            let more = page.more_coming;
            if more {
                previous.insert(mem::replace(&mut index.since, ZoneHistory::Full));
            }
            index = index.apply(page)?;
            if !more {
                let listing = index.listing()?;
                discovery.0 = DiscoveryState::Current(Box::new(index));
                return Ok(listing);
            }
            if previous.contains(&index.since) {
                return Err(NookError::ICloud(
                    "CloudKit zone changes did not advance".into(),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::storage::icloud::wire::ICloudTextField;
    use nook_core::{IdentityId, StoreId};
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Serialize)]
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    struct Answer {
        zones: [Page; 1],
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Page {
        #[serde(rename = "zoneID")]
        zone: ICloudZone,
        sync_token: &'static str,
        more_coming: bool,
        records: Vec<Change>,
    }

    #[derive(Serialize)]
    #[serde(untagged)]
    enum Change {
        Event {
            #[serde(rename = "recordName")]
            name: String,
            #[serde(rename = "recordType")]
            kind: &'static str,
            fields: Metadata,
            parent: ICloudRecordReference,
        },
        Removed {
            #[serde(rename = "recordName")]
            name: String,
            deleted: bool,
        },
    }

    #[derive(Serialize)]
    struct Metadata {
        location: ICloudTextField,
        event_id: ICloudTextField,
        content: ICloudTextField,
    }

    struct Fixture {
        target: ICloudSharedTarget,
        vault: PlacedNamespace,
        event: EventId,
        body: String,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            let event = crate::storage::checked_event_write::tests::EventFixture::new()?;
            Ok(Self {
                target: ICloudSharedTarget::new(
                    ICloudShareRole::Owner,
                    "zone",
                    "owner",
                    "root",
                    "guid",
                )?,
                vault: PlacedNamespace::vault(
                    IdentityId::parse("idn_abcdefghijk")?,
                    StoreId::parse("store_testtoken11")?,
                ),
                event: event.event_id,
                body: String::from_utf8(event.bytes)?,
            })
        }

        fn event(&self, placed: &PlacedNamespace) -> Change {
            let tag = placed.cloudkit_tag();
            Change::Event {
                name: ICloudEventStore::icloud_event_record_name(&tag, &self.event),
                kind: ICLOUD_EVENT_RECORD_TYPE,
                parent: ICloudRecordReference {
                    record_name: self.target.root_record_name.clone(),
                },
                fields: Metadata {
                    content: ICloudTextField {
                        value: self.body.clone(),
                    },
                    location: ICloudTextField { value: tag },
                    event_id: ICloudTextField {
                        value: self.event.to_string(),
                    },
                },
            }
        }

        fn deletion(&self) -> Change {
            Change::Removed {
                name: ICloudEventStore::icloud_event_record_name(
                    &self.vault.cloudkit_tag(),
                    &self.event,
                ),
                deleted: true,
            }
        }

        fn page(&self, token: &'static str, records: Vec<Change>) -> Page {
            Page {
                zone: ICloudEventStore::icloud_zone_id(&self.target),
                sync_token: token,
                more_coming: false,
                records,
            }
        }

        fn decode(page: &Page) -> anyhow::Result<ZonePage> {
            Ok(serde_json::from_str(&serde_json::to_string(page)?)?)
        }

        fn start(&self) -> ZoneIndex {
            ZoneIndex::start(
                &self.target,
                self.vault.location(),
                ICloudDiscovery::default(),
            )
        }
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn change_history_is_bound_to_its_share_and_log() -> anyhow::Result<()> {
        let f = Fixture::new()?;
        let index = f.start();
        let initial = serde_json::to_string(&index.request())?;
        assert!(initial.contains(r#""desiredKeys":["location","event_id","content"]"#));
        assert!(initial.contains(r#""desiredRecordTypes":["NookLogEvent"]"#));
        assert!(
            initial
                .contains(r#""zones":[{"zoneID":{"zoneName":"zone","ownerRecordName":"owner"}}"#)
        );
        assert!(!initial.contains("syncToken"));
        let identity = PlacedNamespace::identity_log(f.vault.identity().clone());
        let index = index.apply(Fixture::decode(
            &f.page("next", vec![f.event(&identity), f.event(&f.vault)]),
        )?)?;
        let warm = ICloudDiscovery(DiscoveryState::Current(Box::new(index)));
        let index = ZoneIndex::start(&f.target, f.vault.location(), warm);
        assert!(serde_json::to_string(&index.request())?.contains(r#""syncToken":"next""#));
        let listing = index.listing()?;
        assert_eq!(listing.placement, VaultPlacement::Filed(f.vault.clone()));
        assert_eq!(listing.ids, BTreeSet::from([f.event.clone()]));
        let index = index.apply(Fixture::decode(&f.page("later", vec![f.deletion()]))?)?;
        assert_eq!(index.listing()?.placement, VaultPlacement::Unfiled);
        assert!(index.listing()?.ids.is_empty());
        let warm = ICloudDiscovery(DiscoveryState::Current(Box::new(index)));
        let index = ZoneIndex::start(&f.target, identity.location(), warm);
        assert!(index.since.is_full());
        assert_eq!(index.listing()?.placement, VaultPlacement::Filed(identity));
        let mut participant = f.target.clone();
        participant.role = ICloudShareRole::Participant;
        let own_zone: ReturnedZone = serde_json::from_str(r#"{"zoneName":"zone"}"#)?;
        assert!(own_zone.matches(&f.target));
        assert!(!own_zone.matches(&participant));
        let current = f
            .start()
            .apply(Fixture::decode(&f.page("next", vec![f.event(&f.vault)]))?)?;
        let warm = ICloudDiscovery(DiscoveryState::Current(Box::new(current)));
        let switched = ZoneIndex::start(&participant, f.vault.location(), warm);
        assert!(switched.since.is_full());
        assert!(switched.records.is_empty());
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn ambiguous_or_incomplete_changes_do_not_produce_a_listing() -> anyhow::Result<()> {
        let f = Fixture::new()?;
        let other = PlacedNamespace::vault(
            IdentityId::parse("idn_zyxwvutsrqp")?,
            StoreId::parse("store_testtoken11")?,
        );
        let index = f.start().apply(Fixture::decode(
            &f.page("next", vec![f.event(&f.vault), f.event(&other)]),
        )?)?;
        assert!(index.listing().is_err());
        let mut page = f.page("next", vec![]);
        page.zone.owner_record_name = "another".to_owned();
        assert!(f.start().apply(Fixture::decode(&page)?).is_err());
        assert!(Fixture::decode(&f.page(" ", vec![])).is_err());
        assert!(serde_json::from_str::<ChangesResponse>(r#"{"zones":[]}"#).is_err());
        assert!(serde_json::from_str::<ChangesResponse>(r#"{"zones":[{"zoneID":{"zoneName":"zone","ownerRecordName":"owner"},"syncToken":"next","moreComing":false}]}"#).is_err());
        let mut forged = f.event(&f.vault);
        if let Change::Event { fields, .. } = &mut forged {
            fields.content.value = Fixture::new()?.body;
        }
        let history = f
            .start()
            .apply(Fixture::decode(&f.page("before", vec![f.event(&f.vault)]))?)?;
        assert!(
            history
                .apply(Fixture::decode(
                    &f.page("after", vec![f.deletion(), forged])
                )?)
                .is_err()
        );

        let mut foreign = f.event(&f.vault);
        if let Change::Event { parent, .. } = &mut foreign {
            parent.record_name = "unrelated-root".into();
        }
        assert!(
            f.start()
                .apply(Fixture::decode(&f.page("next", vec![foreign]))?)
                .is_err()
        );
        let mut bad = f.event(&f.vault);
        if let Change::Event { name, .. } = &mut bad {
            *name = "unexpected".into();
        }
        assert!(
            f.start()
                .apply(Fixture::decode(&f.page("next", vec![bad]))?)
                .is_err()
        );
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    impl Page {
        fn route(self) -> anyhow::Result<FetchRoute> {
            Ok(FetchRoute::ok(
                "POST",
                "/changes/zone",
                &serde_json::to_string(&Answer { zones: [self] })?,
            ))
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
    async fn changes_drain_pages_retain_candidates_apply_deletes_and_expire() -> anyhow::Result<()>
    {
        use crate::test_fixtures::WasmFixture;
        use std::borrow::Cow;

        let f = Fixture::new()?;
        let token = WasmFixture::secret("web-token")?;
        let cloud = ICloudLocation {
            token: &token,
            share: Cow::Borrowed(&f.target),
        };
        let mut first = f.page("p1", vec![f.event(&f.vault)]);
        first.more_coming = true;
        let mut partial = f.page("p4", vec![f.event(&f.vault)]);
        partial.more_coming = true;
        let stub = FetchStub::install(vec![
            super::super::owner_caller_fixture(),
            first.route()?,
            f.page("p2", vec![]).route()?,
            f.page("p2", vec![]).route()?,
            f.page("p3", vec![f.deletion()]).route()?,
            partial.route()?,
            FetchRoute::ok(
                "POST",
                "/changes/zone",
                r#"{"zones":[{"zoneID":{"zoneName":"zone","ownerRecordName":"owner"},"serverErrorCode":"CHANGE_TOKEN_EXPIRED"}]}"#,
            ),
            super::super::owner_caller_fixture(),
            f.page("new", vec![]).route()?,
            FetchRoute::failing("POST", "/changes/zone", 403),
        ])?;
        let mut discovery = ICloudDiscovery::default();
        let location = f.vault.location();
        for requests in [3, 4] {
            let listing = cloud
                .discover(ICloudDiscoveryRequest {
                    location,
                    discovery: &mut discovery,
                })
                .await?;
            assert_eq!(listing.ids, BTreeSet::from([f.event.clone()]));
            assert_eq!(stub.calls().len(), requests);
        }
        let removed = cloud
            .discover(ICloudDiscoveryRequest {
                location,
                discovery: &mut discovery,
            })
            .await?;
        assert!(removed.ids.is_empty());
        assert_eq!(removed.placement, VaultPlacement::Unfiled);
        let expired = cloud
            .discover(ICloudDiscoveryRequest {
                location,
                discovery: &mut discovery,
            })
            .await;
        assert!(matches!(expired, Err(NookError::ICloud(reason)) if reason.contains("expired")));
        assert!(matches!(discovery.0, DiscoveryState::Cold));
        assert_eq!(stub.calls().len(), 7);
        let fresh = cloud
            .discover(ICloudDiscoveryRequest {
                location,
                discovery: &mut discovery,
            })
            .await?;
        assert!(fresh.ids.is_empty());
        assert!(
            cloud
                .discover(ICloudDiscoveryRequest {
                    location,
                    discovery: &mut discovery
                })
                .await
                .is_err()
        );
        assert!(matches!(discovery.0, DiscoveryState::Cold));
        assert_eq!(stub.calls().len(), 10);
        assert!(
            stub.calls()
                .iter()
                .all(|call| call.contains("/private/changes/zone")
                    || call.contains("/public/users/caller"))
        );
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
    async fn shared_and_default_zones_stop_on_nonadvancing_pages() -> anyhow::Result<()> {
        use crate::test_fixtures::WasmFixture;
        use std::borrow::Cow;

        let mut f = Fixture::new()?;
        f.target.role = ICloudShareRole::Participant;
        let token = WasmFixture::secret("test-web-token")?;
        let mut discovery = ICloudDiscovery::default();
        let mut repeated = f.page("repeat", Vec::new());
        repeated.more_coming = true;
        let mut start = f.page("repeat", Vec::new());
        start.more_coming = true;
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "GET",
                "/public/users/caller",
                r#"{"users":[{"userRecordName":"participant"}]}"#,
            ),
            start.route()?,
            repeated.route()?,
        ])?;
        let cloud = ICloudLocation {
            token: &token,
            share: Cow::Borrowed(&f.target),
        };
        let result = cloud
            .discover(ICloudDiscoveryRequest {
                location: f.vault.location(),
                discovery: &mut discovery,
            })
            .await;
        assert!(result.is_err());
        assert!(matches!(discovery.0, DiscoveryState::Cold));
        assert_eq!(stub.calls().len(), 3);
        assert!(
            stub.calls()
                .iter()
                .all(|call| call.contains("/shared/changes/zone")
                    || call.contains("/public/users/caller"))
        );
        drop(stub);

        let mut target = f.target;
        target.role = ICloudShareRole::Owner;
        target.zone_name = "_defaultZone".into();
        let cloud = ICloudLocation {
            token: &token,
            share: Cow::Borrowed(&target),
        };
        let identity = PlacedNamespace::identity_log(f.vault.identity().clone());
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "POST",
                "/records/query",
                r#"{"continuationMarker":"again"}"#,
            ),
            FetchRoute::ok(
                "POST",
                "/records/query",
                r#"{"continuationMarker":"again"}"#,
            ),
            FetchRoute::ok("POST", "/records/query", r#"{"continuationMarker":" "}"#),
            FetchRoute::ok(
                "POST",
                "/records/query",
                r#"{"serverErrorCode":"ACCESS_DENIED"}"#,
            ),
            FetchRoute::ok("POST", "/records/query", r#"{"records":[]}"#),
        ])?;
        for location in [f.vault.location(), identity.location(), identity.location()] {
            assert!(
                cloud
                    .discover(ICloudDiscoveryRequest {
                        location,
                        discovery: &mut discovery
                    })
                    .await
                    .is_err()
            );
            assert!(matches!(discovery.0, DiscoveryState::Cold));
        }
        let empty = cloud
            .discover(ICloudDiscoveryRequest {
                location: identity.location(),
                discovery: &mut discovery,
            })
            .await?;
        assert!(empty.ids.is_empty());
        assert_eq!(stub.calls().len(), 5);
        assert!(
            stub.calls()
                .iter()
                .all(|call| call.contains("/private/records/query"))
        );
        Ok(())
    }
}
