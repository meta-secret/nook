//! Signed browser fixture exercising the real graph, journal and directory boundaries.
use super::{ConnectedVaultReconciliation, KeyringReconciliationStore, ReconciliationIntent};
use crate::storage::event_db::{
    EpochPairAppend, EventAppend, RemoteEventUnion, VaultEventPersistence,
};
use crate::{KeyringDbEnsureLocalKeyringForAppKey, NookDatabase, NookError, StoredStringRecord};
use nook_auth2::Sha256Hex;
use nook_core::{
    AppKey, AppendEventInput, CanonicalEventBodyBytes, EpochMetadataState, EpochVaultName, EventId,
    EventStorageBytes, IsoTimestamp, KeyringVaultBinding, KeyringVaultDekEpoch,
    KeyringVaultEventId, MemberLabel, SigningIdentity, StoreId, VaultEvent, VaultKeys,
    VaultOperation,
};

pub(super) struct SignedFrontier {
    pub(super) key_epoch: EventId,
    pub(super) checkpoint: EventId,
}

pub(super) struct SignedVault {
    pub(super) store_id: StoreId,
    pub(super) app_key: AppKey,
    signer: SigningIdentity,
}

struct EventInput {
    parents: Vec<EventId>,
    key_epoch: EventId,
    operations: Vec<VaultOperation>,
}

struct SignedEvent {
    event: VaultEvent,
    bytes: EventStorageBytes,
}

impl SignedEvent {
    fn append(&self) -> EventAppend<'_> {
        EventAppend {
            event: &self.event,
            bytes: self.bytes.as_ref(),
        }
    }
}

impl SignedVault {
    pub(super) async fn new() -> Result<Self, NookError> {
        NookDatabase::clear_vault_db().await?;
        let app_key = AppKey::generate()?;
        NookDatabase::ensure_local_keyring_for_app_key(KeyringDbEnsureLocalKeyringForAppKey {
            app_key: &app_key,
            label: "Personal",
        })
        .await?;
        let (signer, _) = SigningIdentity::generate()?;
        Ok(Self {
            store_id: StoreId::generate()?,
            app_key,
            signer,
        })
    }

    fn event(&self, input: EventInput) -> Result<SignedEvent, NookError> {
        self.event_at(input, "2026-10-07T00:00:00Z")
    }

    fn event_at(&self, input: EventInput, at: &str) -> Result<SignedEvent, NookError> {
        let (event, bytes) = AppendEventInput {
            store_id: &self.store_id,
            actor_id: &self.signer.actor_id()?,
            signing_identity: &self.signer,
            parents: input.parents,
            created_at: &IsoTimestamp::try_from(at.to_owned())?,
            key_epoch: &input.key_epoch,
            operations: input.operations,
        }
        .build()?;
        Ok(SignedEvent { event, bytes })
    }

    pub(super) async fn fork(&self, frontier: &SignedFrontier) -> Result<(), NookError> {
        let mut events = Vec::new();
        for at in ["2026-10-07T00:00:01Z", "2026-10-07T00:00:02Z"] {
            let branch = self.event_at(
                EventInput {
                    parents: vec![frontier.checkpoint.clone()],
                    key_epoch: frontier.key_epoch.clone(),
                    operations: Vec::new(),
                },
                at,
            )?;
            events.push((branch.event.id()?, branch.bytes.as_ref().to_vec()));
        }
        VaultEventPersistence::new((&self.store_id).into())
            .union_remote(RemoteEventUnion { events: &events })
            .await?;
        Ok(())
    }

    pub(super) async fn genesis(&self) -> Result<SignedFrontier, NookError> {
        let keys = VaultKeys::generate()?;
        let recipient = self.app_key.public_key();
        let key_epoch = EventId::from_body_bytes(&CanonicalEventBodyBytes::from(
            b"signed reconciliation genesis".to_vec(),
        ));
        let root = self.event(EventInput {
            parents: Vec::new(),
            key_epoch: key_epoch.clone(),
            operations: vec![
                VaultOperation::VaultImported {
                    source_content_hash: Sha256Hex::from_bytes(b"fixture"),
                    secrets: Vec::new(),
                },
                VaultOperation::JoinApproved {
                    device_id: self.app_key.app_id().clone(),
                    encryption_public_key: self.app_key.public_key(),
                    signing_public_key: self.signer.public_key(),
                    label: MemberLabel::from("Owner".to_owned()),
                    secrets_key_ciphertext: keys.secrets_key.seal_for(&recipient)?,
                    members_key_ciphertext: keys.members_key.seal_for(&recipient)?,
                },
            ],
        })?;
        VaultEventPersistence::new((&self.store_id).into())
            .append(root.append())
            .await?;
        Ok(SignedFrontier {
            key_epoch,
            checkpoint: root.event.id()?,
        })
    }

    pub(super) async fn rotate(
        &self,
        previous: &SignedFrontier,
    ) -> Result<SignedFrontier, NookError> {
        let trigger = self.event(EventInput {
            parents: vec![previous.checkpoint.clone()],
            key_epoch: previous.key_epoch.clone(),
            operations: vec![VaultOperation::DeviceRevoked {
                device_id: AppKey::generate()?.app_id().clone(),
            }],
        })?;
        let key_epoch = trigger.event.id()?;
        let keys = VaultKeys::generate()?;
        let grant = self
            .app_key
            .auth_record(&keys.secrets_key, &keys.members_key)?;
        let checkpoint = self.event(EventInput {
            parents: vec![key_epoch.clone()],
            key_epoch: key_epoch.clone(),
            operations: vec![VaultOperation::EpochCheckpoint {
                vault_name: EpochVaultName::Unnamed,
                secrets: Vec::new(),
                members_checkpoint_hash: Sha256Hex::from_bytes(b"fixture checkpoint"),
                rotated_meta_records: EpochMetadataState::from(vec![grant]),
            }],
        })?;
        VaultEventPersistence::new((&self.store_id).into())
            .append_epoch_pair(EpochPairAppend {
                trigger: trigger.append(),
                checkpoint: checkpoint.append(),
            })
            .await?;
        Ok(SignedFrontier {
            key_epoch,
            checkpoint: checkpoint.event.id()?,
        })
    }

    pub(super) fn journal(&self) -> KeyringReconciliationStore<'_> {
        KeyringReconciliationStore::new(&self.store_id)
    }

    pub(super) fn reconciliation<'a>(
        &'a self,
        frontier: &'a SignedFrontier,
    ) -> ConnectedVaultReconciliation<'a> {
        ConnectedVaultReconciliation {
            store_id: &self.store_id,
            key_epoch: &frontier.key_epoch,
            app_key: &self.app_key,
            label: "Personal",
        }
    }

    pub(super) async fn committed_rotation(&self) -> Result<SignedFrontier, NookError> {
        let previous = self.genesis().await?;
        self.reconciliation(&previous).reconcile().await?;
        let journal = self.journal();
        journal
            .mark(ReconciliationIntent {
                previous_key_epoch: &KeyringVaultEventId::try_from(&previous.key_epoch)?,
                previous_checkpoint: &KeyringVaultEventId::try_from(&previous.checkpoint)?,
                plan_envelope: self.app_key.seal_utf8("rotation-plan")?,
            })
            .await?;
        let next = self.rotate(&previous).await?;
        journal
            .commit_epoch(&KeyringVaultEventId::try_from(&next.key_epoch)?)
            .await?
            .commit_checkpoint(&KeyringVaultEventId::try_from(&next.checkpoint)?)
            .await?;
        Ok(next)
    }

    pub(super) async fn marker(&self) -> Result<StoredStringRecord, NookError> {
        NookDatabase::idb_get_string(&self.journal().key()).await
    }

    pub(super) async fn assert_bound(&self, expected: &SignedFrontier) -> Result<(), NookError> {
        let directory = NookDatabase::load_keyring_directory().await?;
        let [record] = directory.keyrings() else {
            return Err(NookError::invariant("expected a single keyring"));
        };
        let KeyringVaultBinding::Bound(dek) = record.vault_dek(&self.store_id) else {
            return Err(NookError::invariant("expected a signed vault binding"));
        };
        assert_eq!(
            dek.key_epoch,
            KeyringVaultDekEpoch::Known {
                key_epoch: KeyringVaultEventId::try_from(&expected.key_epoch)?,
                checkpoint: KeyringVaultEventId::try_from(&expected.checkpoint)?,
            }
        );
        Ok(())
    }
}
