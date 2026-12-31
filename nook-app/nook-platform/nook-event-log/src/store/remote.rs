#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::LocalEventStore;
use super::transitions::StoredEvent;
use crate::graph::{SelectedVaultEvent, VerifiedGraphInsert, VerifiedVaultEvent};
use crate::{EventError, EventId, EventResult, EventStorageBytes, StoreId, VaultEvent};
use crate::{EventGraph, EventGraphInsertion, EventGraphRejection, LocalEventBytes};
use nook_auth2::ValidationKind;
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

struct RemoteRecord<'a> {
    id: &'a EventId,
    bytes: &'a EventStorageBytes,
}

/// Address verification precedes actor or vault selection checks.
struct AddressedRemoteEvent<'a> {
    record: RemoteRecord<'a>,
    event: VaultEvent,
}

impl<'a> TryFrom<RemoteRecord<'a>> for AddressedRemoteEvent<'a> {
    type Error = EventError;

    fn try_from(record: RemoteRecord<'a>) -> EventResult<Self> {
        let event = VaultEvent::parse_remote_event_storage_bytes(record.bytes)?;
        match event.id()? {
            id if id == *record.id => Ok(Self { record, event }),
            _ => Err(EventError::RemoteEventIdMismatch {
                event_id: record.id.clone(),
            }),
        }
    }
}

/// A remote envelope with a matching content ID, supported schema and actor signature.
/// Graph membership and security-epoch visibility are checked separately.
/// Callers cannot construct a checked envelope from an unchecked event.
///
/// ```compile_fail,E0451
/// use nook_event_log::{CheckedRemoteEvent, VaultEvent};
/// let forge = |event: VaultEvent| CheckedRemoteEvent { event };
/// ```
pub struct CheckedRemoteEvent {
    event: VaultEvent,
}

impl CheckedRemoteEvent {
    pub fn parse(event_id: &EventId, bytes: &EventStorageBytes) -> EventResult<Self> {
        let AddressedRemoteEvent { event, .. } = AddressedRemoteEvent::try_from(RemoteRecord {
            id: event_id,
            bytes,
        })?;
        event.validate_actor_signature()?;
        Ok(Self { event })
    }
    #[must_use]
    pub fn store_id(&self) -> &StoreId {
        &self.event.body.store_id
    }
    /// Traverse only links covered by this envelope's digest and signature.
    /// The graph still decides authorization and completeness at admission.
    #[must_use]
    pub fn parents(&self) -> &[EventId] {
        &self.event.body.parents
    }
}

impl From<CheckedRemoteEvent> for StoreId {
    fn from(checked: CheckedRemoteEvent) -> Self {
        checked.event.body.store_id
    }
}

/// Local selection against which a provider event batch is classified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteStoreIdentity<'a> {
    Empty,
    Identified(&'a str),
}

/// An invalid, nonblank selection is a conflicting vault, never permission
/// to adopt the remote one. Keep only the validation kind on this path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalStoreClaim {
    Assigned(StoreId),
    Malformed(ValidationKind),
}

impl From<StoreId> for LocalStoreClaim {
    fn from(store: StoreId) -> Self {
        Self::Assigned(store)
    }
}

impl From<&str> for LocalStoreClaim {
    fn from(raw: &str) -> Self {
        match StoreId::parse(raw) {
            Ok(id) => Self::Assigned(id),
            Err(error) => Self::Malformed(ValidationKind::from(&error)),
        }
    }
}

/// Classify an authenticated provider batch before any store mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteEventLogClassification {
    Empty,
    SameStore {
        store_id: StoreId,
    },
    DifferentStore {
        local_store_id: LocalStoreClaim,
        remote_store_id: StoreId,
    },
    MultipleStores {
        store_ids: Vec<StoreId>,
    },
}

/// Borrowed provider records; classification validates every envelope before reporting scope.
pub struct RemoteEventBatch<'a> {
    events: &'a [(EventId, EventStorageBytes)],
}
impl<'a> From<&'a [(EventId, EventStorageBytes)]> for RemoteEventBatch<'a> {
    fn from(events: &'a [(EventId, EventStorageBytes)]) -> Self {
        Self { events }
    }
}

impl RemoteEventBatch<'_> {
    pub fn classify(
        &self,
        active_store_id: RemoteStoreIdentity<'_>,
    ) -> EventResult<RemoteEventLogClassification> {
        let stores = self
            .events
            .iter()
            .map(|(id, bytes)| CheckedRemoteEvent::parse(id, bytes).map(StoreId::from))
            .collect::<EventResult<BTreeSet<_>>>()?
            .into_iter()
            .collect::<Vec<_>>();
        Ok(match stores.as_slice() {
            [] => RemoteEventLogClassification::Empty,
            [remote] => match active_store_id {
                RemoteStoreIdentity::Identified(local) if !local.trim().is_empty() => {
                    match LocalStoreClaim::from(local.trim()) {
                        LocalStoreClaim::Assigned(active) if &active == remote => {
                            RemoteEventLogClassification::SameStore { store_id: active }
                        }
                        local_store_id => RemoteEventLogClassification::DifferentStore {
                            local_store_id,
                            remote_store_id: remote.clone(),
                        },
                    }
                }
                RemoteStoreIdentity::Identified(_) | RemoteStoreIdentity::Empty => {
                    RemoteEventLogClassification::SameStore {
                        store_id: remote.clone(),
                    }
                }
            },
            _ => RemoteEventLogClassification::MultipleStores { store_ids: stores },
        })
    }
}

#[derive(Clone, Copy)]
pub struct LocalRemoteUnion<'a> {
    pub remote_events: &'a [(EventId, EventStorageBytes)],
    pub store_id: &'a str,
}
#[derive(Debug)]
pub struct LocalRemoteUnionOutcome {
    pub store: LocalEventStore,
    pub imported: Vec<EventId>,
    pub heads: Vec<EventId>,
}
struct VerifiedRemoteEvent<'a> {
    source: RemoteRecord<'a>,
    verified: VerifiedVaultEvent,
}

/// Verify even repeated records before consulting the destination. An
/// existing row must never suppress a malformed or misaddressed copy.
struct VerifiedRemoteBatch<'a> {
    store: StoreId,
    events: Vec<VerifiedRemoteEvent<'a>>,
}

impl<'a> TryFrom<LocalRemoteUnion<'a>> for VerifiedRemoteBatch<'a> {
    type Error = EventError;

    fn try_from(request: LocalRemoteUnion<'a>) -> EventResult<Self> {
        let store = StoreId::parse(request.store_id)?;
        let mut events = Vec::with_capacity(request.remote_events.len());
        for (id, bytes) in request.remote_events {
            let AddressedRemoteEvent { record, event } =
                AddressedRemoteEvent::try_from(RemoteRecord { id, bytes })?;
            let verified = VerifiedVaultEvent::try_from(SelectedVaultEvent {
                event,
                expected_store_id: &store,
            })?;
            events.push(VerifiedRemoteEvent {
                source: record,
                verified,
            });
        }
        Ok(Self { store, events })
    }
}

enum UnionRow<'a> {
    Local(StoredEvent<'a>),
    Remote(VerifiedVaultEvent),
}

/// Retain signed envelopes for deterministic replay when hiding incomplete
/// security pairs. Stored bytes and signatures are decoded just once.
struct UnionHistory<'a> {
    local: LocalEventStore,
    graph: EventGraph,
    events: BTreeMap<EventId, VerifiedVaultEvent>,
    additions: Vec<RemoteRecord<'a>>,
}

impl<'a> UnionHistory<'a> {
    fn stage(&mut self, batch: VerifiedRemoteBatch<'a>) -> EventResult<()> {
        let mut rows = BTreeMap::new();
        for id in self.local.event_ids() {
            let LocalEventBytes::Stored(bytes) = self.local.get_bytes(&id) else {
                return Err(EventError::MissingEvent { event_id: id });
            };
            let row = StoredEvent {
                id: id.clone(),
                request: SelectedVaultEvent {
                    event: VaultEvent::parse_event_storage_bytes(&bytes)?,
                    expected_store_id: &batch.store,
                },
            };
            rows.insert(id, UnionRow::Local(row));
        }
        for event in batch.events {
            if let Entry::Vacant(slot) = rows.entry(event.source.id.clone()) {
                slot.insert(UnionRow::Remote(event.verified));
                self.additions.push(event.source);
            }
        }

        let mut graph = EventGraph::new();
        for (id, row) in rows {
            let verified = match row {
                UnionRow::Local(row) => VerifiedVaultEvent::try_from(row)?,
                UnionRow::Remote(verified) => verified,
            };
            self.events.insert(id, verified.clone());
            graph = EventGraphInsertion::try_from(VerifiedGraphInsert { graph, verified })
                .map_err(EventGraphRejection::into_cause)?
                .graph;
        }
        self.graph = graph;
        Ok(())
    }

    fn replay(&self) -> EventResult<EventGraph> {
        let mut graph = EventGraph::new();
        for verified in self.events.values() {
            graph = EventGraphInsertion::try_from(VerifiedGraphInsert {
                graph,
                verified: verified.clone(),
            })
            .map_err(EventGraphRejection::into_cause)?
            .graph;
        }
        Ok(graph)
    }

    fn gate_remote_additions(&mut self) -> EventResult<()> {
        // Hide only *remote* additions here. A previously local trigger
        // must still participate in the exclusion decision below.
        let hidden = self.graph.incomplete_security_transition_events()?;
        let hidden_additions = self
            .additions
            .iter()
            .filter_map(|record| hidden.get(record.id))
            .collect::<Vec<_>>();
        let [_, ..] = hidden_additions.as_slice() else {
            return Ok(());
        };
        for id in hidden_additions {
            self.events.remove(id);
        }
        self.additions.retain(|record| !hidden.contains(record.id));
        self.graph = self.replay()?;
        Ok(())
    }

    fn exclude_incomplete(&mut self) -> EventResult<BTreeSet<EventId>> {
        let mut excluded = self
            .graph
            .quarantined()
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>();
        excluded.extend(self.graph.incomplete_security_transition_events()?);
        let Some(_) = excluded.first() else {
            return Ok(excluded);
        };
        self.events.retain(|id, _| !excluded.contains(id));
        self.additions.retain(|event| !excluded.contains(event.id));
        self.graph = self.replay()?;
        Ok(excluded)
    }

    fn prepare(
        mut self,
        request: LocalRemoteUnion<'a>,
    ) -> Result<PreparedRemoteUnion<'a>, super::LocalEventStoreRejection> {
        let admission = VerifiedRemoteBatch::try_from(request)
            .and_then(|batch| self.stage(batch))
            .and_then(|()| self.gate_remote_additions())
            .and_then(|()| self.exclude_incomplete());
        match admission {
            Ok(excluded) => Ok(PreparedRemoteUnion {
                local: self.local,
                additions: self.additions,
                excluded,
                heads: self.graph.heads(),
            }),
            Err(cause) => Err(super::LocalEventStoreRejection {
                store: self.local,
                cause,
            }),
        }
    }
}

struct PreparedRemoteUnion<'a> {
    local: LocalEventStore,
    additions: Vec<RemoteRecord<'a>>,
    excluded: BTreeSet<EventId>,
    heads: Vec<EventId>,
}

impl PreparedRemoteUnion<'_> {
    fn commit(self) -> LocalRemoteUnionOutcome {
        let Self {
            mut local,
            additions,
            excluded,
            heads,
        } = self;
        local.replica = local.replica.excluding_events(&excluded);
        let mut imported = Vec::with_capacity(additions.len());
        for RemoteRecord { id, bytes } in additions {
            imported.push(id.clone());
            local = local.put_event(super::LocalEventWrite {
                event_id: id.clone(),
                bytes: bytes.clone(),
            });
        }
        LocalRemoteUnionOutcome {
            store: local,
            imported,
            heads,
        }
    }
}

impl LocalEventStore {
    pub fn union_remote(
        self,
        request: LocalRemoteUnion<'_>,
    ) -> Result<LocalRemoteUnionOutcome, super::LocalEventStoreRejection> {
        UnionHistory {
            local: self,
            graph: EventGraph::new(),
            events: BTreeMap::new(),
            additions: Vec::new(),
        }
        .prepare(request)
        .map(PreparedRemoteUnion::commit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Ed25519Signature, GenesisImportPayload, GenesisImportRequest, IsoTimestamp,
        LocalEventStoreRejection, Sha256Hex, test_support,
    };

    const STORE: &str = "store_testtoken11";

    struct RemoteFixture {
        event: VaultEvent,
        records: Vec<(EventId, EventStorageBytes)>,
    }

    impl RemoteFixture {
        fn new() -> EventResult<Self> {
            let key = test_support::signing_key();
            let event = VaultEvent::build_genesis_import_event(GenesisImportRequest {
                store_id: &test_support::store()?,
                actor_id: &test_support::actor(&key)?,
                key_epoch: &test_support::epoch()?,
                payload: GenesisImportPayload {
                    source_content_hash: Sha256Hex::from_trusted("deadbeef".repeat(8)),
                    secrets: Vec::new(),
                },
                created_at: &IsoTimestamp::from_trusted("2026-06-28T00:00:00Z".to_owned()),
                signing_key: &key,
            })?;
            let records = vec![(
                event.id()?,
                VaultEvent::serialize_event_storage_yaml(&event)?,
            )];
            Ok(Self { event, records })
        }
    }

    #[test]
    fn conflicting_duplicate_ids_reject_without_changing_store_or_outbox() -> anyhow::Result<()> {
        let fixture = RemoteFixture::new()?;
        let (id, bytes) = fixture
            .records
            .first()
            .ok_or_else(|| anyhow::anyhow!("remote fixture must contain its genesis event"))?;
        let mut different_event = fixture.event.clone();
        different_event.body.created_at =
            IsoTimestamp::from_trusted("2026-06-29T00:00:00Z".to_owned());
        let different_bytes = VaultEvent::serialize_event_storage_yaml(&different_event)?;
        assert_ne!(different_event.id()?, *id);
        for existing in [false, true] {
            let mut local = LocalEventStore::new();
            if existing {
                local = local.put_event(crate::LocalEventWrite {
                    event_id: id.clone(),
                    bytes: bytes.clone(),
                });
            }
            local = local.queue_outbox(crate::LocalOutboxWrite {
                provider_id: "provider",
                event: crate::LocalEventWrite {
                    event_id: id.clone(),
                    bytes: bytes.clone(),
                },
            });
            let original_ids = local.event_ids();
            let original_bytes = local.get_bytes(id);
            let original_outbox = local.pending_outbox("provider");
            let records = if existing {
                vec![(id.clone(), different_bytes.clone())]
            } else {
                vec![
                    (id.clone(), bytes.clone()),
                    (id.clone(), different_bytes.clone()),
                ]
            };
            let Err(rejected) = local.union_remote(LocalRemoteUnion {
                remote_events: &records,
                store_id: STORE,
            }) else {
                anyhow::bail!("conflicting duplicate ID was accepted");
            };
            assert!(matches!(
                rejected.cause,
                EventError::RemoteEventIdMismatch { .. }
            ));
            assert_eq!(rejected.store.event_ids(), original_ids);
            assert_eq!(rejected.store.get_bytes(id), original_bytes);
            assert_eq!(rejected.store.pending_outbox("provider"), original_outbox);
        }
        Ok(())
    }

    #[test]
    fn identical_remote_duplicates_are_admitted_once() -> anyhow::Result<()> {
        let fixture = RemoteFixture::new()?;
        let record = fixture
            .records
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("remote fixture must contain its genesis event"))?;
        let records = vec![record.clone(), record.clone()];
        let local = LocalEventStore::new().queue_outbox(crate::LocalOutboxWrite {
            provider_id: "provider",
            event: crate::LocalEventWrite {
                event_id: record.0.clone(),
                bytes: record.1.clone(),
            },
        });
        let admitted = local
            .union_remote(LocalRemoteUnion {
                remote_events: &records,
                store_id: STORE,
            })
            .map_err(LocalEventStoreRejection::into_cause)?;
        assert_eq!(admitted.imported, vec![record.0.clone()]);
        assert_eq!(admitted.heads, vec![record.0.clone()]);
        assert_eq!(
            admitted.store.pending_outbox("provider"),
            vec![record.clone()]
        );
        assert_eq!(
            admitted.store.get_bytes(&record.0),
            LocalEventBytes::Stored(record.1)
        );
        Ok(())
    }

    #[test]
    fn checked_observation_and_batch_preserve_scope_without_claiming_membership()
    -> anyhow::Result<()> {
        let fixture = RemoteFixture::new()?;
        let (id, bytes) = fixture
            .records
            .first()
            .ok_or_else(|| anyhow::anyhow!("remote fixture must contain its genesis event"))?;
        let checked = CheckedRemoteEvent::parse(id, bytes)?;
        let expected = StoreId::parse(STORE)?;
        assert_eq!(checked.store_id(), &expected);
        assert_ne!(checked.store_id(), &StoreId::parse("store_otherstore1")?);
        assert_eq!(StoreId::from(checked), expected);
        assert_eq!(
            RemoteEventBatch::from(fixture.records.as_slice())
                .classify(RemoteStoreIdentity::Identified("  store_testtoken11  "))?,
            RemoteEventLogClassification::SameStore {
                store_id: StoreId::parse(STORE)?
            }
        );
        Ok(())
    }

    #[test]
    fn checked_parents_are_the_signed_links() -> anyhow::Result<()> {
        let key = test_support::signing_key();
        let parent = VaultEvent::fixture_genesis(&key)?.id()?;
        let child = test_support::ChildSecret {
            parents: vec![parent.clone()],
            secret_id: "secret_pending0010",
        }
        .sign(&key)?;
        let bytes = VaultEvent::serialize_event_storage_yaml(&child)?;
        let checked = CheckedRemoteEvent::parse(&child.id()?, &bytes)?;
        assert_eq!(checked.parents(), &[parent]);
        Ok(())
    }

    #[test]
    fn checked_admission_rejects_id_before_invalid_signature() -> anyhow::Result<()> {
        let mut fixture = RemoteFixture::new()?;
        let (id, _) = fixture
            .records
            .first()
            .ok_or_else(|| anyhow::anyhow!("remote fixture must contain its genesis event"))?;
        fixture.event.signature =
            Ed25519Signature::try_from(format!("ed25519:{}", "00".repeat(64)))?;
        let bytes = VaultEvent::serialize_event_storage_yaml(&fixture.event)?;
        let wrong_id = EventId::parse("sha256u:3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d0")?;
        assert!(matches!(
            CheckedRemoteEvent::parse(&wrong_id, &bytes),
            Err(EventError::RemoteEventIdMismatch { .. })
        ));
        assert!(matches!(
            CheckedRemoteEvent::parse(id, &bytes),
            Err(EventError::SignatureVerificationFailed)
        ));
        Ok(())
    }
}
