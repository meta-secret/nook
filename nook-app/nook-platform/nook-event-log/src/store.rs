//! In-memory event store and set-union synchronization helpers.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::canonical::EventId;
use crate::event::VaultEvent;
use crate::graph::{
    EventGraph, EventGraphInsertion, EventGraphRejection, EventInsertStatus, VerifiedGraphInsert,
    VerifiedVaultEvent,
};
use transitions::{PreparedLocalAppend, StoredEvent};
mod transitions;
pub use transitions::{
    LocalEventAppend, LocalEventAppendOutcome, LocalEventStoreRejection, LocalEventWrite,
    LocalOutboxRemoval, LocalOutboxRemovalResult, LocalOutboxRemoved, LocalOutboxWrite,
};
mod lookup;
mod outbox;
pub use lookup::LocalEventBytes;
mod remote;
use crate::{EventError, EventResult, EventStorageBytes};
pub use nook_replication::RemoteEventLogClassification;
use nook_replication::{ReplicaEventBytes, ReplicaStore};
pub use remote::{
    CheckedRemoteEvent, LocalRemoteUnion, LocalRemoteUnionOutcome, RemoteEventBatch,
    RemoteStoreIdentity,
};
use std::collections::BTreeSet;

/// Local event persistence surface (`IndexedDB` / provider adapters implement I/O).
#[derive(Debug, Clone, Default)]
pub struct LocalEventStore {
    replica: ReplicaStore<EventId>,
}

impl LocalEventStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn put_event(mut self, request: LocalEventWrite) -> Self {
        self.replica = self
            .replica
            .put_event(nook_replication::ReplicaEventWrite {
                event_id: request.event_id,
                bytes: request.bytes.into(),
            })
            .store;
        self
    }

    #[must_use]
    pub fn get_bytes(&self, event_id: &EventId) -> LocalEventBytes {
        match self.replica.get_bytes(event_id) {
            ReplicaEventBytes::UnknownEvent => LocalEventBytes::UnknownEvent,
            ReplicaEventBytes::Stored(bytes) => LocalEventBytes::Stored(bytes.to_vec().into()),
        }
    }

    #[must_use]
    pub fn event_ids(&self) -> Vec<EventId> {
        self.replica.event_ids()
    }

    #[must_use]
    pub fn missing_event_ids(&self, remote_ids: &BTreeSet<EventId>) -> Vec<EventId> {
        self.replica.missing_event_ids(remote_ids)
    }

    /// Build a causal graph from stored YAML bytes.
    pub fn load_graph(&self, store_id: &str) -> EventResult<EventGraph> {
        let mut graph = EventGraph::new();
        for event_id in self.replica.event_ids() {
            let bytes = match self.replica.get_bytes(&event_id) {
                ReplicaEventBytes::Stored(bytes) => bytes,
                ReplicaEventBytes::UnknownEvent => {
                    return Err(EventError::MissingEvent {
                        event_id: event_id.as_str().to_owned(),
                    });
                }
            };
            let verified = VerifiedVaultEvent::try_from(StoredEvent {
                id: event_id,
                request: crate::EventGraphInsert {
                    event: VaultEvent::parse_event_storage_bytes(&bytes.to_vec().into())?,
                    expected_store_id: store_id,
                },
            })?;
            graph = EventGraphInsertion::try_from(VerifiedGraphInsert { graph, verified })
                .map_err(EventGraphRejection::into_cause)?
                .graph;
        }
        Ok(graph)
    }

    /// Insert a signed event into the local store.
    pub fn append_event(
        self,
        request: LocalEventAppend<'_>,
    ) -> Result<LocalEventAppendOutcome, LocalEventStoreRejection> {
        match self.prepare_append(request) {
            Ok(prepared) => Ok(prepared.commit(self)),
            Err(cause) => Err(LocalEventStoreRejection { store: self, cause }),
        }
    }

    fn prepare_append(&self, request: LocalEventAppend<'_>) -> EventResult<PreparedLocalAppend> {
        let LocalEventAppend { event, store_id } = request;
        let verified = VerifiedVaultEvent::try_from(crate::EventGraphInsert {
            event: event.clone(),
            expected_store_id: store_id,
        })?;
        let event_id = verified.id().clone();
        let bytes = VaultEvent::serialize_event_storage_yaml(event)?;
        if self.replica.contains_event(&event_id) {
            return Ok(PreparedLocalAppend::AlreadyPresent(event_id));
        }
        let inserted = EventGraphInsertion::try_from(VerifiedGraphInsert {
            graph: self.load_graph(store_id)?,
            verified,
        })
        .map_err(EventGraphRejection::into_cause)?;
        Ok(match inserted.status {
            EventInsertStatus::Applied => {
                PreparedLocalAppend::Applied(LocalEventWrite { event_id, bytes })
            }
            EventInsertStatus::Pending(reason) => PreparedLocalAppend::Pending {
                write: LocalEventWrite { event_id, bytes },
                reason,
            },
            EventInsertStatus::Quarantined(reason) => PreparedLocalAppend::Rejected {
                id: event_id,
                reason,
            },
            EventInsertStatus::Duplicate => PreparedLocalAppend::AlreadyPresent(event_id),
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(unused_assignments)]

    use super::*;
    use crate::canonical::Ed25519Signature;
    use crate::event::{
        EncryptedSecretPayload, GenesisImportPayload, VaultEvent, VaultEventBody,
        VaultEventSchemaVersion, VaultEventV2, VaultOperation,
    };
    use crate::graph::EventInsertStatus;
    use crate::signing::SigningIdentity;
    use crate::test_support::{epoch, signing_key};
    use crate::{EventResult, GenesisImportRequest, SecretFingerprint};
    use ed25519_dalek::SigningKey;
    use nook_auth2::SecretType;
    use nook_auth2::{DeviceSigningPublicKey, IsoTimestamp, OpaqueCiphertext, Sha256Hex};
    use nook_auth2::{SecretId, StoreId};
    use std::slice;

    impl SignedEventFixture<'_> {
        fn genesis(&self) -> EventResult<VaultEvent> {
            self.genesis_for_store("store_testtoken11")
        }
    }

    impl SignedEventFixture<'_> {
        fn genesis_for_store(&self, store_id: &str) -> EventResult<VaultEvent> {
            let signing_key = self.signing_key;
            VaultEvent::build_genesis_import_event(GenesisImportRequest {
                store_id: &StoreId::parse(store_id)?,
                actor_id: &SigningIdentity::actor_id_for_verifying_key(
                    &signing_key.verifying_key(),
                )?,
                key_epoch: &EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?,
                payload: GenesisImportPayload {
                    source_content_hash: Sha256Hex::from_trusted("deadbeef".repeat(8)),
                    secrets: vec![],
                },
                created_at: &IsoTimestamp::from_trusted("2026-06-28T00:00:00Z".to_owned()),
                signing_key,
            })
        }
    }

    struct SignedEventFixture<'a> {
        signing_key: &'a SigningKey,
    }

    const STORE: &str = "store_testtoken11";

    impl SignedEventFixture<'_> {
        fn public_key(&self) -> DeviceSigningPublicKey {
            let signing_key = self.signing_key;
            DeviceSigningPublicKey::from_trusted(hex::encode(
                signing_key.verifying_key().as_bytes(),
            ))
        }
    }

    impl SignedEventFixture<'_> {
        fn signed_child(&self, parent: EventId, secret_id: &str) -> EventResult<VaultEvent> {
            let signing_key = self.signing_key;
            let body = VaultEventBody {
                schema_version: VaultEventSchemaVersion::CURRENT,
                store_id: StoreId::parse(STORE)?,
                actor_id: SigningIdentity::actor_id_for_verifying_key(
                    &signing_key.verifying_key(),
                )?,
                actor_signing_public_key: self.public_key(),
                parents: vec![parent],
                created_at: IsoTimestamp::from_trusted("2026-06-28T00:00:00Z".to_owned()),
                key_epoch: EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?,
                operations: vec![VaultOperation::SecretCreated {
                    secret: EncryptedSecretPayload {
                        id: SecretId::from_vault_record(secret_id),
                        secret_type: SecretType::ApiKey,
                        ciphertext: OpaqueCiphertext::from_trusted("cipher".to_owned()),
                        identity_fingerprint: SecretFingerprint::from_trusted(format!(
                            "test-identity:{secret_id}"
                        )),
                        fingerprint: SecretFingerprint::from_trusted(format!(
                            "test-version:{secret_id}"
                        )),
                    },
                }],
            };
            VaultEvent::sign(body, signing_key)
        }
    }

    impl VaultEventV2 {
        fn remote_record(&self) -> EventResult<(EventId, EventStorageBytes)> {
            Ok((self.id()?, VaultEvent::serialize_event_storage_yaml(self)?))
        }
    }

    #[test]
    fn stored_address_must_match_valid_signed_event() -> anyhow::Result<()> {
        let genesis = SignedEventFixture {
            signing_key: &signing_key(),
        }
        .genesis()?;
        let wrong = epoch()?;
        assert_ne!(genesis.validate_envelope(&StoreId::parse(STORE)?)?, wrong);
        let local = LocalEventStore::new().put_event(LocalEventWrite {
            event_id: wrong,
            bytes: VaultEvent::serialize_event_storage_yaml(&genesis)?,
        });
        assert!(
            matches!(local.load_graph(STORE), Err(EventError::ParseStoredEvent(message))
            if message == "stored event address mismatch")
        );
        let Err(rejected) = local.union_remote(LocalRemoteUnion {
            remote_events: &[],
            store_id: STORE,
        }) else {
            anyhow::bail!("union accepted a misaddressed row");
        };
        assert!(
            matches!(rejected.into_cause(), EventError::ParseStoredEvent(message)
            if message == "stored event address mismatch")
        );
        Ok(())
    }

    #[test]
    fn append_event_duplicate_is_idempotent() -> EventResult<()> {
        let genesis = SignedEventFixture {
            signing_key: &signing_key(),
        }
        .genesis()?;
        let request = LocalEventAppend {
            event: &genesis,
            store_id: STORE,
        };
        let first = LocalEventStore::new()
            .append_event(request)
            .map_err(LocalEventStoreRejection::into_cause)?;
        assert_eq!(first.status, EventInsertStatus::Applied);
        let second = first
            .store
            .append_event(request)
            .map_err(LocalEventStoreRejection::into_cause)?;
        assert_eq!(second.status, EventInsertStatus::Duplicate);
        assert_eq!(second.event_id, first.event_id);
        assert_eq!(
            second.store.get_bytes(&first.event_id),
            LocalEventBytes::Stored(VaultEvent::serialize_event_storage_yaml(&genesis)?)
        );
        Ok(())
    }

    #[test]
    fn union_rejects_event_id_mismatch() -> anyhow::Result<()> {
        let signing_key = signing_key();
        let genesis = SignedEventFixture {
            signing_key: &signing_key,
        }
        .genesis()?;
        let real_id = genesis.id()?;
        let bytes = VaultEvent::serialize_event_storage_yaml(&genesis)?;
        let wrong_id = EventId::parse("sha256u:3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d0")?;

        let mut local = LocalEventStore::new();
        let err = match local.union_remote(crate::LocalRemoteUnion {
            remote_events: &[(wrong_id, bytes)],
            store_id: STORE,
        }) {
            Ok(outcome) => {
                local = outcome.store;
                Ok(outcome.imported)
            }
            Err(rejected) => {
                local = rejected.store;
                Err(rejected.cause)
            }
        }
        .err()
        .ok_or_else(|| anyhow::anyhow!("store test should reject invalid input"))?;
        assert!(matches!(err, EventError::RemoteEventIdMismatch { .. }));
        assert!(matches!(
            local.get_bytes(&real_id),
            LocalEventBytes::UnknownEvent
        ));
        Ok(())
    }

    #[test]
    fn classify_remote_event_log_allows_empty_provider() -> EventResult<()> {
        assert_eq!(
            RemoteEventBatch::new(&[]).classify(RemoteStoreIdentity::Identified(STORE))?,
            RemoteEventLogClassification::Empty
        );
        Ok(())
    }

    #[test]
    fn classify_remote_event_log_adopts_single_store_when_local_empty() -> EventResult<()> {
        let signing_key = signing_key();
        let remote = vec![
            (SignedEventFixture {
                signing_key: &signing_key,
            }
            .genesis_for_store("store_otherstore1")?)
            .remote_record()?,
        ];

        assert_eq!(
            RemoteEventBatch::new(&remote).classify(RemoteStoreIdentity::Empty)?,
            RemoteEventLogClassification::SameStore {
                store_id: "store_otherstore1".to_owned()
            }
        );
        Ok(())
    }

    #[test]
    fn classify_remote_event_log_blocks_different_store() -> EventResult<()> {
        let signing_key = signing_key();
        let remote = vec![
            (SignedEventFixture {
                signing_key: &signing_key,
            }
            .genesis_for_store("store_otherstore1")?)
            .remote_record()?,
        ];

        assert_eq!(
            RemoteEventBatch::new(&remote).classify(RemoteStoreIdentity::Identified(STORE))?,
            RemoteEventLogClassification::DifferentStore {
                local_store_id: STORE.to_owned(),
                remote_store_id: "store_otherstore1".to_owned()
            }
        );
        Ok(())
    }

    #[test]
    fn classify_remote_event_log_blocks_multiple_stores() -> EventResult<()> {
        let signing_key = signing_key();
        let local = (SignedEventFixture {
            signing_key: &signing_key,
        }
        .genesis()?)
        .remote_record()?;
        let remote = (SignedEventFixture {
            signing_key: &signing_key,
        }
        .genesis_for_store("store_otherstore1")?)
        .remote_record()?;

        assert_eq!(
            RemoteEventBatch::new(&[local, remote])
                .classify(RemoteStoreIdentity::Identified(STORE))?,
            RemoteEventLogClassification::MultipleStores {
                store_ids: vec!["store_otherstore1".to_owned(), STORE.to_owned()]
            }
        );
        Ok(())
    }

    #[test]
    fn classify_remote_event_log_fails_closed_on_unreadable_event() -> anyhow::Result<()> {
        let event_id = EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?;
        let err = RemoteEventBatch::new(&[(event_id, b"not event yaml".to_vec().into())])
            .classify(RemoteStoreIdentity::Identified(STORE))
            .err()
            .ok_or_else(|| anyhow::anyhow!("store test should reject invalid input"))?;
        assert!(matches!(err, EventError::ParseRemoteEvent(_)));
        assert_eq!(
            err.to_string(),
            "failed to parse remote event: YAML parse failed at line 1, column 1"
        );
        assert!(!format!("{err:?}").contains("not event yaml"));
        Ok(())
    }

    #[test]
    fn union_rejects_current_schema_event_with_bad_signature() -> anyhow::Result<()> {
        let signing_key = signing_key();
        let mut genesis = SignedEventFixture {
            signing_key: &signing_key,
        }
        .genesis()?;
        let event_id = genesis.id()?;
        genesis.signature = Ed25519Signature::try_from(format!("ed25519:{}", "00".repeat(64)))?;
        let bytes = VaultEvent::serialize_event_storage_yaml(&genesis)?;

        let mut local = LocalEventStore::new();
        let err = match local.union_remote(crate::LocalRemoteUnion {
            remote_events: &[(event_id.clone(), bytes)],
            store_id: STORE,
        }) {
            Ok(outcome) => {
                local = outcome.store;
                Ok(outcome.imported)
            }
            Err(rejected) => {
                local = rejected.store;
                Err(rejected.cause)
            }
        }
        .err()
        .ok_or_else(|| anyhow::anyhow!("store test should reject invalid input"))?;
        assert!(matches!(err, EventError::SignatureVerificationFailed));
        assert!(matches!(
            local.get_bytes(&event_id),
            LocalEventBytes::UnknownEvent
        ));
        Ok(())
    }

    #[test]
    fn union_skips_unapproved_actor_event() -> EventResult<()> {
        let root_key = signing_key();
        let stranger_key = signing_key();
        let genesis = SignedEventFixture {
            signing_key: &root_key,
        }
        .genesis()?;
        let genesis_id = genesis.id()?;
        let genesis_bytes = VaultEvent::serialize_event_storage_yaml(&genesis)?;
        let child = SignedEventFixture {
            signing_key: &stranger_key,
        }
        .signed_child(genesis_id.clone(), "secret_remoteuna10")?;
        let child_id = child.id()?;
        let child_bytes = VaultEvent::serialize_event_storage_yaml(&child)?;

        let mut local = LocalEventStore::new();
        match local.union_remote(crate::LocalRemoteUnion {
            remote_events: &[(genesis_id, genesis_bytes)],
            store_id: STORE,
        }) {
            Ok(outcome) => {
                local = outcome.store;
                Ok(outcome.imported)
            }
            Err(rejected) => {
                local = rejected.store;
                Err(rejected.cause)
            }
        }?;
        let imported = match local.union_remote(crate::LocalRemoteUnion {
            remote_events: &[(child_id.clone(), child_bytes)],
            store_id: STORE,
        }) {
            Ok(outcome) => {
                local = outcome.store;
                Ok(outcome.imported)
            }
            Err(rejected) => {
                local = rejected.store;
                Err(rejected.cause)
            }
        }?;
        assert!(imported.is_empty());
        assert!(local.load_graph(STORE)?.quarantined().is_empty());
        assert!(matches!(
            local.get_bytes(&child_id),
            LocalEventBytes::UnknownEvent
        ));
        Ok(())
    }

    #[test]
    fn union_stages_batch_and_quarantines_unauthorized_child() -> EventResult<()> {
        let root_key = signing_key();
        let stranger_key = signing_key();
        let genesis = SignedEventFixture {
            signing_key: &root_key,
        }
        .genesis()?;
        let genesis_id = genesis.id()?;
        let genesis_bytes = VaultEvent::serialize_event_storage_yaml(&genesis)?;
        let child = SignedEventFixture {
            signing_key: &stranger_key,
        }
        .signed_child(genesis_id.clone(), "secret_batchbad100")?;
        let child_id = child.id()?;
        let child_bytes = VaultEvent::serialize_event_storage_yaml(&child)?;

        let mut local = LocalEventStore::new();
        let imported = match local.union_remote(crate::LocalRemoteUnion {
            remote_events: &[
                (genesis_id.clone(), genesis_bytes),
                (child_id.clone(), child_bytes),
            ],
            store_id: STORE,
        }) {
            Ok(outcome) => {
                local = outcome.store;
                Ok(outcome.imported)
            }
            Err(rejected) => {
                local = rejected.store;
                Err(rejected.cause)
            }
        }?;

        assert_eq!(imported, vec![genesis_id.clone()]);
        assert!(matches!(
            local.get_bytes(&genesis_id),
            LocalEventBytes::Stored(_)
        ));
        assert!(matches!(
            local.get_bytes(&child_id),
            LocalEventBytes::UnknownEvent
        ));
        assert!(local.load_graph(STORE)?.quarantined().is_empty());
        Ok(())
    }

    #[test]
    fn union_removes_pending_event_that_becomes_unauthorized() -> EventResult<()> {
        let root_key = signing_key();
        let stranger_key = signing_key();
        let genesis = SignedEventFixture {
            signing_key: &root_key,
        }
        .genesis()?;
        let genesis_id = genesis.id()?;
        let genesis_bytes = VaultEvent::serialize_event_storage_yaml(&genesis)?;
        let child = SignedEventFixture {
            signing_key: &stranger_key,
        }
        .signed_child(genesis_id.clone(), "secret_pendingbad1")?;
        let child_id = child.id()?;
        let child_bytes = VaultEvent::serialize_event_storage_yaml(&child)?;

        let mut local = LocalEventStore::new();
        let imported = match local.union_remote(crate::LocalRemoteUnion {
            remote_events: &[(child_id.clone(), child_bytes)],
            store_id: STORE,
        }) {
            Ok(outcome) => {
                local = outcome.store;
                Ok(outcome.imported)
            }
            Err(rejected) => {
                local = rejected.store;
                Err(rejected.cause)
            }
        }?;
        assert_eq!(imported, vec![child_id.clone()]);
        assert!(matches!(
            local.get_bytes(&child_id),
            LocalEventBytes::Stored(_)
        ));

        match local.union_remote(crate::LocalRemoteUnion {
            remote_events: &[(genesis_id.clone(), genesis_bytes)],
            store_id: STORE,
        }) {
            Ok(outcome) => {
                local = outcome.store;
                Ok(outcome.imported)
            }
            Err(rejected) => {
                local = rejected.store;
                Err(rejected.cause)
            }
        }?;
        assert!(matches!(
            local.get_bytes(&genesis_id),
            LocalEventBytes::Stored(_)
        ));
        assert!(matches!(
            local.get_bytes(&child_id),
            LocalEventBytes::UnknownEvent
        ));
        assert!(local.load_graph(STORE)?.quarantined().is_empty());
        Ok(())
    }

    #[test]
    fn union_graph_failure_preserves_existing_events_and_outbox() -> EventResult<()> {
        let signing_key = signing_key();
        let remote = SignedEventFixture {
            signing_key: &signing_key,
        }
        .genesis()?;
        let remote_id = remote.id()?;
        let remote_bytes = VaultEvent::serialize_event_storage_yaml(&remote)?;
        let existing_id = EventId::parse("sha256u:zMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMw")?;
        let existing_bytes = EventStorageBytes::from(b"not event yaml".to_vec());

        let mut local = LocalEventStore::new();
        local = local.put_event(crate::LocalEventWrite {
            event_id: existing_id.clone(),
            bytes: existing_bytes.clone(),
        });
        local = local.queue_outbox(crate::LocalOutboxWrite {
            provider_id: "drive",
            event: crate::LocalEventWrite {
                event_id: existing_id.clone(),
                bytes: existing_bytes.clone(),
            },
        });
        let before_event_ids = local.event_ids();
        let before_outbox = local.pending_outbox("drive");

        let result = match local.union_remote(crate::LocalRemoteUnion {
            remote_events: &[(remote_id.clone(), remote_bytes)],
            store_id: STORE,
        }) {
            Ok(outcome) => {
                local = outcome.store;
                Ok(outcome.imported)
            }
            Err(rejected) => {
                local = rejected.store;
                Err(rejected.cause)
            }
        };

        assert!(matches!(result, Err(EventError::ParseStoredEvent(_))));
        assert_eq!(local.event_ids(), before_event_ids);
        assert_eq!(
            local.get_bytes(&existing_id),
            LocalEventBytes::Stored(existing_bytes.clone())
        );
        assert_eq!(local.pending_outbox("drive"), before_outbox);
        assert!(matches!(
            local.get_bytes(&remote_id),
            LocalEventBytes::UnknownEvent
        ));
        Ok(())
    }

    #[test]
    fn union_preserves_existing_outbox_entries() -> EventResult<()> {
        let signing_key = signing_key();
        let genesis = SignedEventFixture {
            signing_key: &signing_key,
        }
        .genesis()?;
        let genesis_id = genesis.id()?;
        let genesis_bytes = VaultEvent::serialize_event_storage_yaml(&genesis)?;
        let child = SignedEventFixture {
            signing_key: &signing_key,
        }
        .signed_child(genesis_id.clone(), "secret_remoteout10")?;
        let child_id = child.id()?;
        let child_bytes = VaultEvent::serialize_event_storage_yaml(&child)?;

        let mut local = LocalEventStore::new();
        local = local.put_event(crate::LocalEventWrite {
            event_id: genesis_id.clone(),
            bytes: genesis_bytes.clone(),
        });
        local = local.queue_outbox(crate::LocalOutboxWrite {
            provider_id: "drive",
            event: crate::LocalEventWrite {
                event_id: genesis_id.clone(),
                bytes: genesis_bytes.clone(),
            },
        });

        assert_eq!(
            match local.union_remote(crate::LocalRemoteUnion {
                remote_events: &[(child_id.clone(), child_bytes)],
                store_id: STORE
            }) {
                Ok(outcome) => {
                    local = outcome.store;
                    Ok(outcome.imported)
                }
                Err(rejected) => {
                    local = rejected.store;
                    Err(rejected.cause)
                }
            }?,
            vec![child_id]
        );
        assert_eq!(
            local.pending_outbox("drive"),
            vec![(genesis_id, genesis_bytes)]
        );
        Ok(())
    }

    #[test]
    fn bidirectional_union_converges() -> EventResult<()> {
        let key = signing_key();
        let fixture = SignedEventFixture { signing_key: &key };
        let genesis = fixture.genesis()?;
        let root = genesis.id()?;
        let left = fixture
            .signed_child(root.clone(), "secret_branchleft1")?
            .remote_record()?;
        let right = fixture
            .signed_child(root.clone(), "secret_branchrght1")?
            .remote_record()?;
        let base = LocalEventStore::new().put_event(LocalEventWrite {
            event_id: root,
            bytes: VaultEvent::serialize_event_storage_yaml(&genesis)?,
        });
        let a = base
            .clone()
            .put_event(LocalEventWrite {
                event_id: left.0.clone(),
                bytes: left.1.clone(),
            })
            .union_remote(LocalRemoteUnion {
                remote_events: slice::from_ref(&right),
                store_id: STORE,
            })
            .map_err(LocalEventStoreRejection::into_cause)?;
        let b = base
            .put_event(LocalEventWrite {
                event_id: right.0.clone(),
                bytes: right.1.clone(),
            })
            .union_remote(LocalRemoteUnion {
                remote_events: slice::from_ref(&left),
                store_id: STORE,
            })
            .map_err(LocalEventStoreRejection::into_cause)?;
        assert_eq!(a.imported, vec![right.0]);
        assert_eq!(b.imported, vec![left.0]);
        assert_eq!(a.store.event_ids(), b.store.event_ids());
        assert_eq!(a.heads, b.heads);
        assert_eq!(a.heads.len(), 2);
        Ok(())
    }
}
