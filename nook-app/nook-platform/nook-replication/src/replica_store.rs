//! Append-only replica bytes and durable per-provider outbox bookkeeping.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::fmt;

/// Byte storage membership retains a stored empty event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReplicaEventBytes<'a> {
    UnknownEvent,
    Stored(
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "serialization boundary: borrowed immutable event storage bytes"
            )
        )]
        &'a [u8],
    ),
}

/// Result of inserting immutable bytes for an event identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplicaInsertStatus {
    Inserted,
    Duplicate,
    Conflict,
}

impl fmt::Debug for ReplicaEventBytes<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownEvent => formatter.write_str("UnknownEvent"),
            Self::Stored(_) => formatter.write_str("Stored([REDACTED])"),
        }
    }
}

impl ReplicaEventBytes<'_> {
    fn immutable_insert_status(self, incoming: &[u8]) -> ReplicaInsertStatus {
        match self {
            Self::UnknownEvent => ReplicaInsertStatus::Inserted,
            Self::Stored(bytes) if bytes == incoming => ReplicaInsertStatus::Duplicate,
            Self::Stored(_) => ReplicaInsertStatus::Conflict,
        }
    }
}

pub struct ReplicaEventWrite<Id> {
    pub event_id: Id,
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: opaque immutable event storage bytes"
        )
    )]
    pub bytes: Vec<u8>,
}
impl<Id: Ord> ReplicaEventWrite<Id> {
    /// The map entry is the only insertion authority. An occupied entry
    /// never yields a write, even when the stored payload is empty.
    fn insert(self, entries: &mut BTreeMap<Id, Vec<u8>>) -> ReplicaInsertStatus {
        match entries.entry(self.event_id) {
            Entry::Occupied(slot) => {
                ReplicaEventBytes::Stored(slot.get()).immutable_insert_status(&self.bytes)
            }
            Entry::Vacant(slot) => {
                let status = ReplicaEventBytes::UnknownEvent.immutable_insert_status(&self.bytes);
                slot.insert(self.bytes);
                status
            }
        }
    }
}

pub struct ReplicaOutboxWrite<'a, Id> {
    pub provider_id: &'a str,
    pub event: ReplicaEventWrite<Id>,
}
#[derive(Clone, Copy)]
pub struct ReplicaOutboxRemoval<'a, Id> {
    pub provider_id: &'a str,
    pub event_id: &'a Id,
}
#[derive(Debug)]
pub struct ReplicaWrite<Id> {
    pub store: ReplicaStore<Id>,
    pub status: ReplicaInsertStatus,
}
#[derive(Debug)]
pub struct ReplicaDequeue<Id> {
    pub store: ReplicaStore<Id>,
    pub removal: ReplicaOutboxRemovalResult,
}

/// Removing an outbox entry preserves empty stored payloads.
#[derive(Clone, PartialEq, Eq)]
pub enum ReplicaOutboxRemovalResult {
    NotQueued,
    Removed(
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "serialization boundary: removed opaque event storage bytes"
            )
        )]
        Vec<u8>,
    ),
}

impl fmt::Debug for ReplicaOutboxRemovalResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotQueued => formatter.write_str("NotQueued"),
            Self::Removed(_) => formatter.write_str("Removed([REDACTED])"),
        }
    }
}

/// Provider event-set classification before a connect or sync path mutates
/// remote state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteEventLogClassification {
    Empty,
    SameStore {
        store_id: String,
    },
    DifferentStore {
        local_store_id: String,
        remote_store_id: String,
    },
    MultipleStores {
        store_ids: Vec<String>,
    },
}

/// Provider-neutral in-memory representation of immutable event bytes and
/// durable outbox entries.
#[derive(Clone, PartialEq, Eq)]
pub struct ReplicaStore<Id> {
    events: BTreeMap<Id, Vec<u8>>,
    outbox: BTreeMap<String, BTreeMap<Id, Vec<u8>>>,
}

impl<Id> fmt::Debug for ReplicaStore<Id> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ReplicaStore")
            .field("event_count", &self.events.len())
            .field("provider_count", &self.outbox.len())
            .finish_non_exhaustive()
    }
}

impl<Id> Default for ReplicaStore<Id> {
    fn default() -> Self {
        Self {
            events: BTreeMap::new(),
            outbox: BTreeMap::new(),
        }
    }
}

impl<Id> ReplicaStore<Id>
where
    Id: Clone + Ord,
{
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn put_event(mut self, request: ReplicaEventWrite<Id>) -> ReplicaWrite<Id> {
        let status = request.insert(&mut self.events);
        ReplicaWrite {
            store: self,
            status,
        }
    }

    #[must_use]
    pub fn contains_event(&self, event_id: &Id) -> bool {
        self.events.contains_key(event_id)
    }

    #[must_use]
    pub fn get_bytes(&self, event_id: &Id) -> ReplicaEventBytes<'_> {
        match self.events.get(event_id) {
            Some(bytes) => ReplicaEventBytes::Stored(bytes),
            None => ReplicaEventBytes::UnknownEvent,
        }
    }

    #[must_use]
    pub fn event_ids(&self) -> Vec<Id> {
        self.events.keys().cloned().collect()
    }

    pub fn queue_outbox(mut self, request: ReplicaOutboxWrite<'_, Id>) -> ReplicaWrite<Id> {
        let entries = self
            .outbox
            .entry(request.provider_id.to_owned())
            .or_default();
        let status = request.event.insert(entries);
        ReplicaWrite {
            store: self,
            status,
        }
    }

    #[must_use]
    pub fn dequeue_outbox(mut self, request: &ReplicaOutboxRemoval<'_, Id>) -> ReplicaDequeue<Id> {
        let bytes = self
            .outbox
            .get_mut(request.provider_id)
            .and_then(|entries| entries.remove(request.event_id));
        let removal = match bytes {
            Some(bytes) => ReplicaOutboxRemovalResult::Removed(bytes),
            None => ReplicaOutboxRemovalResult::NotQueued,
        };
        ReplicaDequeue {
            store: self,
            removal,
        }
    }

    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: snapshots opaque immutable event storage bytes for one provider outbox"
        )
    )]
    pub fn pending_outbox(&self, provider_id: &str) -> Vec<(Id, Vec<u8>)> {
        self.outbox
            .get(provider_id)
            .map(|entries| {
                entries
                    .iter()
                    .map(|(id, bytes)| (id.clone(), bytes.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Snapshot durable outbox entries so an application can carry them across
    /// a validated rebuild of its accepted event set.
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: snapshots opaque immutable event storage bytes across provider outboxes"
        )
    )]
    pub fn outbox_entries(&self) -> Vec<(String, Id, Vec<u8>)> {
        self.outbox
            .iter()
            .flat_map(|(provider_id, entries)| {
                entries
                    .iter()
                    .map(|(event_id, bytes)| (provider_id.clone(), event_id.clone(), bytes.clone()))
            })
            .collect()
    }

    /// Commit a validated exclusion set across events and their pending writes.
    #[must_use]
    pub fn excluding_events(mut self, excluded: &BTreeSet<Id>) -> Self {
        self.events.retain(|id, _| !excluded.contains(id));
        for entries in self.outbox.values_mut() {
            entries.retain(|id, _| !excluded.contains(id));
        }
        self
    }

    /// Event identifiers available locally but absent from the observed remote
    /// event set.
    #[must_use]
    pub fn missing_event_ids(&self, remote_ids: &BTreeSet<Id>) -> Vec<Id> {
        self.events
            .keys()
            .filter(|event_id| !remote_ids.contains(*event_id))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::collection;
    use proptest::prelude::*;

    #[test]
    fn diagnostics_omit_replica_payloads() {
        let bytes = [37, 49, 58];
        let written = ReplicaStore::new().put_event(ReplicaEventWrite {
            event_id: 1_u8,
            bytes: bytes.to_vec(),
        });
        let stored = ReplicaEventBytes::Stored(&bytes);
        let removed = ReplicaOutboxRemovalResult::Removed(bytes.to_vec());
        assert_eq!(format!("{stored:?}"), "Stored([REDACTED])");
        assert_eq!(format!("{removed:?}"), "Removed([REDACTED])");
        assert!(!format!("{written:?}").contains(&format!("{bytes:?}")));
    }

    #[test]
    fn empty_payload_is_present_and_immutable_after_insertion() {
        let empty = || ReplicaEventWrite {
            event_id: 1_u8,
            bytes: Vec::new(),
        };
        let first = ReplicaStore::new().put_event(empty());
        assert_eq!(first.status, ReplicaInsertStatus::Inserted);
        let repeated = first.store.put_event(empty());
        assert_eq!(repeated.status, ReplicaInsertStatus::Duplicate);
        let conflict = repeated.store.put_event(ReplicaEventWrite {
            event_id: 1,
            bytes: vec![1],
        });
        assert_eq!(conflict.status, ReplicaInsertStatus::Conflict);
        assert_eq!(conflict.store.get_bytes(&1), ReplicaEventBytes::Stored(&[]));
        let queued = conflict.store.queue_outbox(ReplicaOutboxWrite {
            provider_id: "drive",
            event: empty(),
        });
        assert_eq!(queued.store.pending_outbox("drive"), vec![(1, Vec::new())]);
    }

    #[test]
    fn outbox_is_idempotent_per_provider_and_event() {
        let write = |provider_id, byte| ReplicaOutboxWrite {
            provider_id,
            event: ReplicaEventWrite {
                event_id: 1_u8,
                bytes: vec![byte],
            },
        };
        let first = ReplicaStore::new().queue_outbox(write("drive", 1));
        assert_eq!(first.status, ReplicaInsertStatus::Inserted);
        let repeated = first.store.queue_outbox(write("drive", 1));
        assert_eq!(repeated.status, ReplicaInsertStatus::Duplicate);
        let conflict = repeated.store.queue_outbox(write("drive", 2));
        assert_eq!(conflict.status, ReplicaInsertStatus::Conflict);
        let independent = conflict.store.queue_outbox(write("github", 3));
        assert_eq!(independent.status, ReplicaInsertStatus::Inserted);
        let drained = independent.store.dequeue_outbox(&ReplicaOutboxRemoval {
            provider_id: "drive",
            event_id: &1,
        });
        assert_eq!(
            drained.removal,
            ReplicaOutboxRemovalResult::Removed(vec![1])
        );
        assert!(drained.store.pending_outbox("drive").is_empty());
        assert_eq!(drained.store.pending_outbox("github"), vec![(1, vec![3])]);
    }

    proptest! {
        #[test]
        fn missing_event_ids_are_sorted_set_difference(
            local in collection::btree_set(any::<u8>(), 0..64),
            remote in collection::btree_set(any::<u8>(), 0..64),
        ) {
            let mut store = ReplicaStore::new();
            for event_id in &local {
                store = store.put_event(ReplicaEventWrite { event_id: *event_id, bytes: vec![*event_id] }).store;
            }

            let expected = local.difference(&remote).copied().collect::<Vec<_>>();
            prop_assert_eq!(store.missing_event_ids(&remote), expected);
        }
    }

    #[test]
    fn remote_classification_shape_is_stable() {
        insta::assert_debug_snapshot!(
            RemoteEventLogClassification::MultipleStores {
                store_ids: vec!["store-a".to_owned(), "store-b".to_owned()],
            },
            @r#"
        MultipleStores {
            store_ids: [
                "store-a",
                "store-b",
            ],
        }
        "#
        );
    }
}

#[cfg(all(test, loom))]
mod loom_tests {
    use std::panic;

    use super::{ReplicaEventBytes, ReplicaEventWrite, ReplicaInsertStatus, ReplicaStore};
    use loom::sync::{Arc, Mutex};
    use loom::thread;

    #[test]
    fn serialized_replica_inserts_preserve_immutable_first_writer() {
        loom::model(|| {
            let store = Arc::new(Mutex::new(ReplicaStore::new()));
            let first = Arc::clone(&store);
            let second = Arc::clone(&store);

            let first_writer = thread::spawn(move || {
                let mut guard = match first.lock() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                {
                    let outcome = std::mem::take(&mut *guard).put_event(ReplicaEventWrite {
                        event_id: 1_u8,
                        bytes: vec![1],
                    });
                    *guard = outcome.store;
                    outcome.status
                }
            });
            let second_writer = thread::spawn(move || {
                let mut guard = match second.lock() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                {
                    let outcome = std::mem::take(&mut *guard).put_event(ReplicaEventWrite {
                        event_id: 1_u8,
                        bytes: vec![2],
                    });
                    *guard = outcome.store;
                    outcome.status
                }
            });

            let first_status = match first_writer.join() {
                Ok(status) => status,
                Err(payload) => panic::resume_unwind(payload),
            };
            let second_status = match second_writer.join() {
                Ok(status) => status,
                Err(payload) => panic::resume_unwind(payload),
            };
            let guard = match store.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };

            assert_ne!(first_status, second_status);
            assert!(
                matches!(
                    (first_status, second_status),
                    (ReplicaInsertStatus::Inserted, ReplicaInsertStatus::Conflict)
                        | (ReplicaInsertStatus::Conflict, ReplicaInsertStatus::Inserted)
                ),
                "one serialized writer inserts and the other observes a conflict"
            );
            assert!(matches!(
                guard.get_bytes(&1),
                ReplicaEventBytes::Stored([1]) | ReplicaEventBytes::Stored([2])
            ));
        });
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::{ReplicaEventBytes, ReplicaInsertStatus};

    struct ImmutableInsertStatusScenario {
        has_existing: bool,
        same_payload: bool,
    }

    impl ImmutableInsertStatusScenario {
        fn symbolic() -> Self {
            Self {
                has_existing: kani::any(),
                same_payload: kani::any(),
            }
        }

        fn verify(self) {
            let existing = [7_u8];
            let incoming = [if self.same_payload { 7 } else { 9 }];
            let existing_state = if self.has_existing {
                ReplicaEventBytes::Stored(&existing)
            } else {
                ReplicaEventBytes::UnknownEvent
            };
            let status = existing_state.immutable_insert_status(&incoming);

            assert_eq!(status == ReplicaInsertStatus::Inserted, !self.has_existing);
            assert_eq!(
                status == ReplicaInsertStatus::Duplicate,
                self.has_existing && self.same_payload
            );
            assert_eq!(
                status == ReplicaInsertStatus::Conflict,
                self.has_existing && !self.same_payload
            );
        }
    }

    #[kani::proof]
    fn immutable_insert_status_covers_every_existing_state() {
        ImmutableInsertStatusScenario::symbolic().verify();
    }
}
