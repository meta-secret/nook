//! Testable event-log session orchestration (append, union, projection, outbox).

mod projection;
pub use projection::{
    VaultHydratedProjection, VaultProjectionObservation, VaultProjectionRefresh,
    VaultSessionProjection,
};

use crate::LocalEventBytes;
use crate::{
    EpochCheckpointContents, EventError, EventInsertStatus, VaultMetaGraphProjection,
    VaultMetaRecordRewrap,
};
use nook_event_log::EventGraphRejection;

use crate::errors::{VaultError, VaultResult};
use crate::vault_ids::{AuthKeyId, StoreId};
use crate::vault_wire::IsoTimestamp;
use crate::{
    AppendEventInput, CanonicalEventBodyBytes, Database, EventId, EventStorageBytes,
    LocalEventStore, ObservedHeads, SecretEpochReencryption, SigningIdentity, StoredSecretRecord,
    VaultCrypto, VaultMetaState, VaultOperation, VaultProjection,
};

/// In-memory event-log session state shared by WASM adapters and integration tests.
#[derive(Debug, Clone)]
pub struct VaultEventSession {
    pub store: LocalEventStore,
    pub store_id: String,
    pub heads: Vec<String>,
    pub key_epoch: String,
    pub signing: SigningIdentity,
}

#[derive(Clone, Copy, Debug)]
pub enum EventPublicationDestination<'a> {
    Local,
    Provider(&'a str),
}

pub struct VaultSecurityEpochRotationInput<'a> {
    pub revoked: crate::AppId,
    pub new_keys: &'a crate::VaultKeys,
    pub user_records: &'a [StoredSecretRecord],
    pub old_keys: &'a crate::VaultKeys,
    /// The name the projection holds under the retiring key.
    pub vault_name: &'a crate::ProjectedVaultName,
    pub created_at: &'a str,
    pub destination: EventPublicationDestination<'a>,
}

pub struct VaultEventAppend<'a> {
    pub operations: Vec<VaultOperation>,
    pub created_at: &'a str,
    pub destination: EventPublicationDestination<'a>,
}
#[derive(Debug)]
pub struct VaultEventAppended {
    pub session: VaultEventSession,
    pub event_id: EventId,
}
#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct VaultEventSessionRejection {
    pub session: VaultEventSession,
    #[source]
    pub cause: VaultError,
}
impl VaultEventSessionRejection {
    #[must_use]
    pub fn into_cause(self) -> VaultError {
        self.cause
    }
}
pub struct VaultOutboxFlush<'a> {
    pub provider_id: &'a str,
    pub remote: LocalEventStore,
}
pub struct VaultOutboxFlushed {
    pub session: VaultEventSession,
    pub remote: LocalEventStore,
}
pub struct VaultEpochRotated<'a> {
    pub session: VaultEventSession,
    pub keys: &'a crate::VaultKeys,
}
struct PreparedSessionEvent {
    event_id: EventId,
    bytes: EventStorageBytes,
}
struct PreparedSessionPublication {
    events: Vec<PreparedSessionEvent>,
}
enum SessionCandidateGraph {
    Unloaded,
    Loaded(crate::EventGraph),
}

impl VaultEventSession {
    #[must_use]
    pub fn new(store_id: String, signing: SigningIdentity) -> Self {
        let key_epoch =
            EventId::from_body_bytes(&CanonicalEventBodyBytes::from(store_id.as_bytes().to_vec()))
                .into_inner();
        Self {
            store: LocalEventStore::new(),
            store_id,
            heads: Vec::new(),
            key_epoch,
            signing,
        }
    }

    pub fn actor_id(&self) -> VaultResult<AuthKeyId> {
        Ok(self.signing.actor_id()?)
    }

    #[expect(
        clippy::result_large_err,
        reason = "rejections retain the owned session so callers can recover it"
    )]
    pub fn set_heads_from_graph(mut self) -> Result<Self, VaultEventSessionRejection> {
        let graph = match self.store.load_graph(&self.store_id) {
            Ok(graph) => graph,
            Err(cause) => {
                return Err(VaultEventSessionRejection {
                    session: self,
                    cause: cause.into(),
                });
            }
        };
        self.heads = graph.heads().into_iter().map(|id| id.to_string()).collect();
        Ok(self)
    }

    #[expect(
        clippy::result_large_err,
        reason = "rejections retain the owned session so callers can recover it"
    )]
    pub fn append_operations(
        self,
        input: VaultEventAppend<'_>,
    ) -> Result<VaultEventAppended, VaultEventSessionRejection> {
        let prepared: VaultResult<_> = (|| {
            let store_id = StoreId::parse(&self.store_id)?;
            let actor_id = self.actor_id()?;
            let key_epoch = EventId::parse(&self.key_epoch)?;
            let created_at = IsoTimestamp::parse(input.created_at)?;
            let (event, bytes) = AppendEventInput::build(AppendEventInput {
                store_id: &store_id,
                actor_id: &actor_id,
                signing_identity: &self.signing,
                parents: ObservedHeads::parse(&self.heads)?.as_parents(),
                key_epoch: &key_epoch,
                created_at: &created_at,
                operations: input.operations,
            })?;
            let event_id = event.id()?;
            Ok((self.prepare_publication(vec![(event, bytes)])?, event_id))
        })();
        let (prepared, event_id) = match prepared {
            Ok(prepared) => prepared,
            Err(cause) => {
                return Err(VaultEventSessionRejection {
                    session: self,
                    cause,
                });
            }
        };
        Ok(VaultEventAppended {
            session: self.publish(prepared, input.destination),
            event_id,
        })
    }

    fn prepare_publication(
        &self,
        events: Vec<(crate::VaultEvent, EventStorageBytes)>,
    ) -> VaultResult<PreparedSessionPublication> {
        let mut candidate = SessionCandidateGraph::Unloaded;
        let mut prepared = Vec::with_capacity(events.len());
        for (event, bytes) in events {
            let event_id = event.id()?;
            // Existing event IDs are idempotent, even if unrelated stored data is malformed.
            if matches!(
                self.store.get_bytes(&event_id),
                LocalEventBytes::UnknownEvent
            ) {
                let graph = match candidate {
                    SessionCandidateGraph::Unloaded => self.store.load_graph(&self.store_id)?,
                    SessionCandidateGraph::Loaded(graph) => graph,
                };
                let inserted = graph
                    .insert(crate::EventGraphInsert {
                        event,
                        expected_store_id: &self.store_id,
                    })
                    .map_err(EventGraphRejection::into_cause)?;
                if let EventInsertStatus::Quarantined(reason) = inserted.status {
                    return Err(EventError::LocalAppendQuarantined { event_id, reason }.into());
                }
                candidate = SessionCandidateGraph::Loaded(inserted.graph);
            }
            prepared.push(PreparedSessionEvent { event_id, bytes });
        }
        Ok(PreparedSessionPublication { events: prepared })
    }
    fn publish(
        mut self,
        prepared: PreparedSessionPublication,
        destination: EventPublicationDestination<'_>,
    ) -> Self {
        for event in prepared.events {
            self.heads = vec![event.event_id.to_string()];
            if let EventPublicationDestination::Provider(provider_id) = destination {
                self.store = self.store.queue_outbox(crate::LocalOutboxWrite {
                    provider_id,
                    event: crate::LocalEventWrite {
                        event_id: event.event_id.clone(),
                        bytes: event.bytes.clone(),
                    },
                });
            }
            self.store = self.store.put_event(crate::LocalEventWrite {
                event_id: event.event_id,
                bytes: event.bytes,
            });
        }
        self
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "database boundary: admits persisted event bytes before converting them to EventStorageBytes"
        )
    )]
    #[expect(
        clippy::result_large_err,
        reason = "rejections retain the owned session so callers can recover it"
    )]
    pub fn union_remote(
        mut self,
        remote_events: &[(EventId, Vec<u8>)],
    ) -> Result<Self, VaultEventSessionRejection> {
        let remote_events = remote_events
            .iter()
            .map(|(id, bytes)| (id.clone(), EventStorageBytes::from(bytes.clone())))
            .collect::<Vec<_>>();
        match self.store.union_remote(crate::LocalRemoteUnion {
            remote_events: &remote_events,
            store_id: &self.store_id,
        }) {
            Ok(outcome) => {
                self.store = outcome.store;
                self.heads = outcome.heads;
                Ok(self)
            }
            Err(rejected) => {
                self.store = rejected.store;
                Err(VaultEventSessionRejection {
                    session: self,
                    cause: rejected.cause.into(),
                })
            }
        }
    }

    pub fn project(&self) -> VaultResult<VaultProjection> {
        let graph = self.store.load_graph(&self.store_id)?;
        Ok(VaultProjection::from_graph(&graph, &self.store_id)?)
    }

    pub fn apply_projection_to_armored(
        &self,
        crypto: &VaultCrypto,
        state: &mut VaultMetaState,
    ) -> VaultResult<Database> {
        let graph = self.store.load_graph(&self.store_id)?;
        let projection = VaultProjection::from_graph(&graph, &self.store_id)?;
        let live = projection.live_secrets(&graph);
        let user_records: Vec<StoredSecretRecord> = live.into_values().collect();
        crate::VaultUserRecordBatch::new(user_records).hydrate(crypto, state)
    }

    #[must_use]
    pub fn flush_outbox_to_remote(mut self, input: VaultOutboxFlush<'_>) -> VaultOutboxFlushed {
        let VaultOutboxFlush {
            provider_id,
            mut remote,
        } = input;
        for (event_id, bytes) in self.store.pending_outbox(provider_id) {
            if matches!(remote.get_bytes(&event_id), LocalEventBytes::UnknownEvent) {
                remote = remote.put_event(crate::LocalEventWrite {
                    event_id: event_id.clone(),
                    bytes,
                });
            }
            self.store = self
                .store
                .dequeue_outbox(crate::LocalOutboxRemoval {
                    provider_id,
                    event_id: &event_id,
                })
                .store;
        }
        VaultOutboxFlushed {
            session: self,
            remote,
        }
    }

    #[expect(
        clippy::result_large_err,
        reason = "rejections retain the owned session so callers can recover it"
    )]
    pub fn rotate_security_epoch(
        self,
        input: VaultSecurityEpochRotationInput<'_>,
    ) -> Result<VaultEpochRotated<'_>, VaultEventSessionRejection> {
        let ReencryptedEpoch {
            revoked,
            contents,
            old_members_key,
            keys,
            created_at,
            destination,
        } = match AdmittedRotation::try_from(input).and_then(AdmittedRotation::reencrypt) {
            Ok(epoch) => epoch,
            Err(cause) => {
                return Err(VaultEventSessionRejection {
                    session: self,
                    cause,
                });
            }
        };
        let prepared: VaultResult<_> = (|| {
            let store_id = StoreId::parse(&self.store_id)?;
            let actor_id = self.actor_id()?;
            let key_epoch = EventId::parse(&self.key_epoch)?;
            let created_at = IsoTimestamp::parse(created_at)?;
            let first = AppendEventInput::build(AppendEventInput {
                store_id: &store_id,
                actor_id: &actor_id,
                signing_identity: &self.signing,
                parents: ObservedHeads::parse(&self.heads)?.as_parents(),
                key_epoch: &key_epoch,
                created_at: &created_at,
                operations: vec![VaultOperation::DeviceRevoked { device_id: revoked }],
            })?;
            let candidate = RotationHistory {
                session: &self,
                graph: self.store.load_graph(&self.store_id)?,
            };
            let admitted = candidate.admit(first)?;
            let trigger_id = admitted.event.event_id.clone();
            let surviving = VaultMetaGraphProjection::new(&admitted.history.graph)
                .rotation_members(old_members_key)?;
            let checkpoint = VaultMetaRecordRewrap::new(&surviving, old_members_key, keys)
                .checkpoint(contents)?;
            let second = AppendEventInput::build(AppendEventInput {
                store_id: &store_id,
                actor_id: &actor_id,
                signing_identity: &self.signing,
                parents: vec![trigger_id.clone()],
                key_epoch: &trigger_id,
                created_at: &created_at,
                operations: vec![checkpoint],
            })?;
            let checkpoint = admitted.history.admit(second)?;
            let publication = checkpoint.complete(admitted.event)?;
            Ok((publication, trigger_id))
        })();
        match prepared {
            Ok((publication, trigger_id)) => Ok(PreparedRotation {
                session: self,
                publication,
                trigger_id,
                keys,
                destination,
            }
            .publish()),
            Err(cause) => Err(VaultEventSessionRejection {
                session: self,
                cause,
            }),
        }
    }
}

/// Ordinary appends may wait for missing history. Key publication requires
/// both events to have passed authorization in the same candidate graph.
struct RotationHistory<'a> {
    session: &'a VaultEventSession,
    graph: crate::EventGraph,
}

struct AdmittedRotationEvent<'a> {
    history: RotationHistory<'a>,
    event: PreparedSessionEvent,
    applied: Vec<EventId>,
}

impl<'a> RotationHistory<'a> {
    fn admit(
        self,
        signed: (crate::VaultEvent, EventStorageBytes),
    ) -> VaultResult<AdmittedRotationEvent<'a>> {
        let Self { session, graph } = self;
        let (event, bytes) = signed;
        let event_id = event.id()?;
        if let LocalEventBytes::Stored(existing) = session.store.get_bytes(&event_id) {
            let stored = crate::VaultEvent::parse_event_storage_bytes(&existing)?;
            match stored.validate_envelope(&StoreId::parse(&session.store_id)?)? {
                signed_id if signed_id == event_id => {}
                _ => {
                    return Err(EventError::ParseStoredEvent(
                        "stored event address mismatch".to_owned(),
                    )
                    .into());
                }
            }
        }
        let inserted = graph
            .insert(crate::EventGraphInsert {
                event,
                expected_store_id: &session.store_id,
            })
            .map_err(EventGraphRejection::into_cause)?;
        let graph = match inserted.status {
            EventInsertStatus::Applied | EventInsertStatus::Duplicate => inserted.graph,
            EventInsertStatus::Pending(_) => return Err(EventError::IncompleteEventManifest.into()),
            EventInsertStatus::Quarantined(reason) => {
                return Err(EventError::LocalAppendQuarantined { event_id, reason }.into());
            }
        };
        if let Some(reason) = graph.quarantined().get(&event_id) {
            return Err(EventError::LocalAppendQuarantined {
                event_id,
                reason: reason.clone(),
            }
            .into());
        }
        let applied = graph.topological_order()?;
        let event_id = applied
            .iter()
            .find(|id| **id == event_id)
            .ok_or(EventError::IncompleteEventManifest)?
            .clone();
        Ok(AdmittedRotationEvent {
            history: Self { session, graph },
            event: PreparedSessionEvent { event_id, bytes },
            applied,
        })
    }
}

impl AdmittedRotationEvent<'_> {
    fn complete(self, trigger: PreparedSessionEvent) -> VaultResult<PreparedSessionPublication> {
        // The final authorized history must still include the trigger, even
        // when a local retry found an existing trigger or checkpoint.
        self.applied
            .iter()
            .find(|id| **id == trigger.event_id)
            .ok_or(EventError::IncompleteEventManifest)?;
        // Retrying the same trigger can produce different ciphertext. The
        // signed checkpoint must be the unique current commit before we write.
        match self.history.graph.current_epoch_checkpoint()? {
            crate::EpochCheckpoint::Committed(current) if current == self.event.event_id => {
                Ok(PreparedSessionPublication {
                    events: vec![trigger, self.event],
                })
            }
            crate::EpochCheckpoint::Unrotated | crate::EpochCheckpoint::Committed(_) => {
                Err(EventError::InvalidEpochCheckpointStructure {
                    reason: nook_event_log::EpochCheckpointIssue::UncommittedEpoch,
                }
                .into())
            }
        }
    }
}

struct AdmittedRotation<'a>(VaultSecurityEpochRotationInput<'a>);

impl<'a> TryFrom<VaultSecurityEpochRotationInput<'a>> for AdmittedRotation<'a> {
    type Error = VaultError;

    fn try_from(input: VaultSecurityEpochRotationInput<'a>) -> VaultResult<Self> {
        input.old_keys.require_replacement(input.new_keys)?;
        Ok(Self(input))
    }
}

/// Only after the payloads and name have been re-encrypted can the revocation
/// select the graph-authorized recipients of the replacement keys.
struct ReencryptedEpoch<'a> {
    revoked: crate::AppId,
    contents: EpochCheckpointContents,
    old_members_key: &'a crate::SymmetricKey,
    keys: &'a crate::VaultKeys,
    created_at: &'a str,
    destination: EventPublicationDestination<'a>,
}

impl<'a> AdmittedRotation<'a> {
    fn reencrypt(self) -> VaultResult<ReencryptedEpoch<'a>> {
        let Self(VaultSecurityEpochRotationInput {
            revoked,
            new_keys,
            user_records,
            old_keys,
            vault_name,
            created_at,
            destination,
        }) = self;
        let secrets = SecretEpochReencryption::new(
            user_records,
            &old_keys.secrets_key,
            &new_keys.secrets_key,
        )
        .reencrypt()?;
        let vault_name = crate::VaultNameEpochReencryption::new(
            vault_name,
            &old_keys.secrets_key,
            &new_keys.secrets_key,
        )
        .reencrypt()?;
        Ok(ReencryptedEpoch {
            revoked,
            contents: EpochCheckpointContents {
                secrets,
                vault_name,
            },
            old_members_key: &old_keys.members_key,
            keys: new_keys,
            created_at,
            destination,
        })
    }
}

/// The trigger and checkpoint have both passed candidate graph insertion.
/// Only this transition updates the live epoch and releases the new keys.
struct PreparedRotation<'a> {
    session: VaultEventSession,
    publication: PreparedSessionPublication,
    trigger_id: EventId,
    keys: &'a crate::VaultKeys,
    destination: EventPublicationDestination<'a>,
}

impl<'a> PreparedRotation<'a> {
    fn publish(self) -> VaultEpochRotated<'a> {
        let mut session = self.session.publish(self.publication, self.destination);
        session.key_epoch = self.trigger_id.to_string();
        VaultEpochRotated {
            session,
            keys: self.keys,
        }
    }
}
