//! Key-epoch rotation: fresh `secrets_key` / `members_key` for append-only security events.

#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use crate::{AppId, EncryptedSecretPayload, SecretValue, VaultCryptoError};
use crate::{
    EpochMetadataState, EpochVaultName, ProjectedVaultName, RecordTypeDeclarationV1, VaultEvent,
    VaultOperation, VaultRecordView,
};
use nook_auth2::{
    BuildMembersRecordsRequest, MultiDeviceError, ResolveMemberRosterRequest,
    VaultDecryptionSetupError, VaultMember,
};
use nook_event_log::{
    EpochCheckpointIssue, EpochCheckpointRequirement, EventError, VaultOperationV2,
};

use crate::errors::{VaultEpochError, VaultEpochResult, VaultResult};
use crate::multi_device::{AuthRecordIssuance, VaultKeys};
#[cfg(test)]
use crate::secret_types::StoredRecordPayload;
use crate::secret_types::StoredSecretRecord;
use crate::vault_crypto::VaultCrypto;
use crate::vault_wire::{AgeArmoredCiphertext, OpaqueCiphertext, Sha256Hex, SymmetricKey};

/// Re-encrypt user secrets under a new `secrets_key`.
pub struct SecretEpochReencryption<'a> {
    records: &'a [StoredSecretRecord],
    old_secrets_key: &'a SymmetricKey,
    new_secrets_key: &'a SymmetricKey,
}

impl<'a> SecretEpochReencryption<'a> {
    #[must_use]
    pub fn new(
        records: &'a [StoredSecretRecord],
        old_secrets_key: &'a SymmetricKey,
        new_secrets_key: &'a SymmetricKey,
    ) -> Self {
        Self {
            records,
            old_secrets_key,
            new_secrets_key,
        }
    }

    pub fn reencrypt(self) -> VaultEpochResult<Vec<EncryptedSecretPayload>> {
        let Self {
            records,
            old_secrets_key,
            new_secrets_key,
        } = self;
        let old_crypto = VaultCrypto::new(old_secrets_key)?;
        let new_crypto = VaultCrypto::new(new_secrets_key)?;
        let mut out = Vec::new();
        for record in records {
            let RecordTypeDeclarationV1::Secret(secret_type) = record.secret_type else {
                return Err(VaultEpochError::MissingSecretType);
            };
            let armored = AgeArmoredCiphertext::try_from(&record.value)
                .map_err(VaultDecryptionSetupError::Armor)
                .map_err(VaultCryptoError::DecryptSetup)?;
            let plaintext = old_crypto.decrypt_value(&armored)?;
            let value = SecretValue::from_yaml_str(secret_type, plaintext.as_str())?;
            let identity_fingerprint = value.identity_fingerprint(new_secrets_key)?;
            let fingerprint = value.fingerprint(new_secrets_key)?;
            drop(value);
            let ciphertext = new_crypto.encrypt_value(&plaintext)?;
            out.push(EncryptedSecretPayload {
                id: record.key.clone(),
                secret_type,
                ciphertext: OpaqueCiphertext::from(ciphertext),
                identity_fingerprint: identity_fingerprint.into(),
                fingerprint: fingerprint.into(),
            });
        }
        Ok(out)
    }
}

/// Re-encrypt the projected vault name under a new `secrets_key`, so the
/// epoch checkpoint carries a name every member of the new epoch can read.
pub struct VaultNameEpochReencryption<'a> {
    name: &'a crate::ProjectedVaultName,
    old_secrets_key: &'a SymmetricKey,
    new_secrets_key: &'a SymmetricKey,
}

impl<'a> VaultNameEpochReencryption<'a> {
    #[must_use]
    pub fn new(
        name: &'a crate::ProjectedVaultName,
        old_secrets_key: &'a SymmetricKey,
        new_secrets_key: &'a SymmetricKey,
    ) -> Self {
        Self {
            name,
            old_secrets_key,
            new_secrets_key,
        }
    }

    pub fn reencrypt(self) -> VaultEpochResult<crate::EpochVaultName> {
        let crate::ProjectedVaultName::Named(name) = self.name else {
            return Ok(crate::EpochVaultName::Unnamed);
        };
        let armored = AgeArmoredCiphertext::try_from(name)
            .map_err(VaultDecryptionSetupError::Armor)
            .map_err(VaultCryptoError::DecryptSetup)?;
        let plaintext = VaultCrypto::new(self.old_secrets_key)?.decrypt_value(&armored)?;
        let ciphertext = VaultCrypto::new(self.new_secrets_key)?.encrypt_value(&plaintext)?;
        drop(plaintext);
        Ok(crate::EpochVaultName::Named(OpaqueCiphertext::from(
            ciphertext,
        )))
    }
}

/// Keys stay private until the signed checkpoint commits to the exact payload
/// and metadata encrypted for this rotation.
pub struct RotatedVaultSecrets {
    revoked: AppId,
    keys: VaultKeys,
    checkpoint: VaultOperation,
}

pub struct SignedRotationEvents<'a> {
    pub trigger: &'a VaultEvent,
    pub checkpoint: &'a VaultEvent,
}

impl From<&RotatedVaultSecrets> for VaultOperationV2 {
    fn from(rotation: &RotatedVaultSecrets) -> Self {
        rotation.checkpoint.clone()
    }
}

impl RotatedVaultSecrets {
    pub fn complete(self, events: &SignedRotationEvents<'_>) -> VaultResult<VaultKeys> {
        let SignedRotationEvents {
            trigger,
            checkpoint,
        } = events;
        let store = &trigger.body.store_id;
        let trigger_id = trigger.validate_envelope(store)?;
        checkpoint.validate_envelope(store)?;
        match trigger.body.operations.as_slice() {
            [VaultOperation::DeviceRevoked { device_id }] if device_id == &self.revoked => {}
            _ => {
                return Err(EventError::InvalidEpochCheckpointStructure {
                    reason: EpochCheckpointIssue::ParentNotRotation,
                }
                .into());
            }
        }
        match &checkpoint.body.actor_id {
            actor if actor == &trigger.body.actor_id => {}
            actor_id => {
                return Err(EventError::UnauthorizedActor {
                    actor_id: actor_id.clone(),
                }
                .into());
            }
        }
        match checkpoint.body.epoch_checkpoint_requirement()? {
            EpochCheckpointRequirement::SecurityRotationParent(parent)
                if parent == &trigger_id
                    && checkpoint.body.operations.as_slice() == [self.checkpoint] =>
            {
                Ok(self.keys)
            }
            EpochCheckpointRequirement::SecurityRotationParent(_)
            | EpochCheckpointRequirement::NotRequired => {
                Err(EventError::InvalidEpochCheckpointStructure {
                    reason: EpochCheckpointIssue::UncommittedEpoch,
                }
                .into())
            }
        }
    }
}

/// All three encrypted parts of a checkpoint come from one snapshot.
pub struct VaultKeyRotation<'a> {
    pub records: &'a [StoredSecretRecord],
    pub old_keys: &'a VaultKeys,
    pub name: &'a ProjectedVaultName,
    pub revoked: &'a AppId,
}

impl VaultKeyRotation<'_> {
    pub fn rotate(self) -> VaultResult<RotatedVaultSecrets> {
        let Self {
            records,
            old_keys,
            name,
            revoked,
        } = self;
        let users = VaultRecordView::from(records).user_records()?;
        let keys = VaultKeys::generate()?;
        old_keys.require_replacement(&keys)?;
        let secrets =
            SecretEpochReencryption::new(&users, &old_keys.secrets_key, &keys.secrets_key)
                .reencrypt()?;
        let vault_name =
            VaultNameEpochReencryption::new(name, &old_keys.secrets_key, &keys.secrets_key)
                .reencrypt()?;
        let checkpoint = VaultMetaRecordRewrap {
            records_snapshot: records,
            old_members_key: &old_keys.members_key,
            new_keys: &keys,
            revoked,
        }
        .checkpoint(EpochCheckpointContents {
            secrets,
            vault_name,
        })?;
        Ok(RotatedVaultSecrets {
            revoked: revoked.clone(),
            keys,
            checkpoint,
        })
    }
}

pub(crate) struct EpochCheckpointContents {
    pub(crate) secrets: Vec<EncryptedSecretPayload>,
    pub(crate) vault_name: EpochVaultName,
}

/// Issue both new keys only to recipients remaining after the exact revocation.
pub(crate) struct VaultMetaRecordRewrap<'a> {
    pub(crate) records_snapshot: &'a [StoredSecretRecord],
    pub(crate) old_members_key: &'a SymmetricKey,
    pub(crate) new_keys: &'a VaultKeys,
    pub(crate) revoked: &'a AppId,
}

impl VaultMetaRecordRewrap<'_> {
    pub(crate) fn checkpoint(
        self,
        contents: EpochCheckpointContents,
    ) -> VaultResult<VaultOperation> {
        let Self {
            records_snapshot,
            old_members_key,
            new_keys,
            revoked,
        } = self;
        let mut roster = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
            records: records_snapshot,
            members_key: old_members_key,
        })?;
        // A causal merge can restore an earlier projection containing the
        // departing app. The validated roster derives each id from its public
        // key. Keyring-only holders need not have a row in this vault.
        match roster.as_slice() {
            [last] if &last.device_id == revoked => {
                return Err(MultiDeviceError::CannotRemoveLastAccess.into());
            }
            _ => roster.retain(|member| &member.device_id != revoked),
        }
        let mut records = Vec::with_capacity(roster.len().saturating_mul(2));
        for member in &roster {
            records.push(
                AuthRecordIssuance::new(
                    &member.auth_id,
                    &new_keys.secrets_key,
                    &new_keys.members_key,
                    &member.public_key,
                )
                .issue()?,
            );
        }
        // Encrypt the roster exactly once. Its digest covers the very same
        // encrypted records that become part of the signed checkpoint.
        let members = VaultMember::build_members_records(BuildMembersRecordsRequest {
            roster,
            members_key: &new_keys.members_key,
        })?;
        let serialized =
            serde_json::to_vec(&members).map_err(VaultEpochError::MemberRecordsSerialize)?;
        let members_checkpoint_hash = Sha256Hex::from_bytes(&serialized);
        records.extend(members);
        Ok(VaultOperation::EpochCheckpoint {
            secrets: contents.secrets,
            members_checkpoint_hash,
            rotated_meta_records: EpochMetadataState::from(records),
            vault_name: contents.vault_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        EventId, SecretType, SigningIdentity, StoreId, VaultEventBody, VaultEventSchemaVersion,
        VaultMetaRecord, VaultMetaState,
    };

    use nook_auth2::DeviceJoinStatus;
    use std::io;

    use super::*;
    use crate::{
        ApiKeySecret, AppKey, GenesisMembersRecordsRequest, IsoTimestamp, JoinRequestApproval,
        JoinRequestIssuance, PendingJoinForDeviceRequest, RevokeVaultMemberRequest, SecretId,
        SecretPayloadYaml, SecretValue, VaultMetaOperationApplier, VaultMetaOperationRequest,
    };

    #[test]
    fn the_vault_name_moves_to_the_new_epoch_key() -> anyhow::Result<()> {
        let old_key = SymmetricKey::parse(
            "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef",
        )?;
        let new_key = SymmetricKey::parse(
            "cafebabecafebabecafebabecafebabecafebabecafebabecafebabecafebabe",
        )?;
        let original = VaultCrypto::new(&old_key)?.encrypt_value("Family")?;
        let expected = VaultCrypto::new(&old_key)?.decrypt_value(&original)?;
        let named = crate::ProjectedVaultName::Named(OpaqueCiphertext::from(original));
        let crate::EpochVaultName::Named(carried) =
            VaultNameEpochReencryption::new(&named, &old_key, &new_key).reencrypt()?
        else {
            anyhow::bail!("a named vault must carry its name into the new epoch");
        };
        let armored = AgeArmoredCiphertext::try_from(&carried)?;
        assert_eq!(
            VaultCrypto::new(&new_key)?.decrypt_value(&armored)?,
            expected
        );
        assert!(VaultCrypto::new(&old_key)?.decrypt_value(&armored).is_err());

        let unnamed = crate::ProjectedVaultName::Unnamed;
        assert_eq!(
            VaultNameEpochReencryption::new(&unnamed, &old_key, &new_key).reencrypt()?,
            crate::EpochVaultName::Unnamed
        );
        Ok(())
    }

    struct EpochSigner {
        signer: SigningIdentity,
        store: StoreId,
    }

    struct EpochEvent {
        parent: EventId,
        operation: VaultOperation,
    }

    impl EpochSigner {
        fn new() -> anyhow::Result<Self> {
            let (signer, _) = SigningIdentity::generate()?;
            Ok(Self {
                signer,
                store: StoreId::generate()?,
            })
        }

        fn revoke(&self, device: &AppKey) -> anyhow::Result<VaultEvent> {
            self.sign(EpochEvent {
                parent: EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?,
                operation: VaultOperation::DeviceRevoked {
                    device_id: device.app_id().clone(),
                },
            })
        }

        fn sign(&self, event: EpochEvent) -> anyhow::Result<VaultEvent> {
            let EpochEvent { parent, operation } = event;
            Ok(VaultEvent::sign(
                VaultEventBody {
                    schema_version: VaultEventSchemaVersion::CURRENT,
                    store_id: self.store.clone(),
                    actor_id: self.signer.actor_id()?,
                    actor_signing_public_key: (&self.signer).into(),
                    parents: vec![parent.clone()],
                    key_epoch: parent,
                    created_at: IsoTimestamp::parse("2026-06-28T00:02:00Z")?,
                    operations: vec![operation],
                },
                self.signer.signing_key(),
            )?)
        }
    }

    #[test]
    fn reencrypt_produces_decryptable_new_epoch_secrets() -> anyhow::Result<()> {
        let old_keys = VaultKeys::generate()?;
        let old_key = &old_keys.secrets_key;
        let record = StoredSecretRecord {
            key: SecretId::from_vault_record("secret_testtoken10"),
            secret_type: RecordTypeDeclarationV1::Secret(SecretType::ApiKey),
            value: StoredRecordPayload::from(VaultCrypto::new(old_key)?.encrypt_value(
                SecretPayloadYaml::try_from(&SecretValue::ApiKey(ApiKeySecret {
                    website_url: "https://example.com".to_owned(),
                    key: "hunter2".to_owned(),
                    expires_at: String::new(),
                }))?,
            )?),
        };
        let original = AgeArmoredCiphertext::try_from(&record.value)?;
        let expected = VaultCrypto::new(old_key)?.decrypt_value(&original)?;
        let records = [record];
        let revoked = AppKey::generate();
        let rotated = VaultKeyRotation {
            records: &records,
            old_keys: &old_keys,
            name: &ProjectedVaultName::Unnamed,
            revoked: revoked.app_id(),
        }
        .rotate()?;
        let other = VaultKeyRotation {
            records: &records,
            old_keys: &old_keys,
            name: &ProjectedVaultName::Unnamed,
            revoked: revoked.app_id(),
        }
        .rotate()?;
        let actor = EpochSigner::new()?;
        let trigger = actor.revoke(&revoked)?;
        let checkpoint = actor.sign(EpochEvent {
            parent: trigger.id()?,
            operation: VaultOperation::from(&rotated),
        })?;
        assert!(matches!(
            other.complete(&SignedRotationEvents {
                trigger: &trigger,
                checkpoint: &checkpoint
            }),
            Err(crate::VaultError::Event(
                EventError::InvalidEpochCheckpointStructure {
                    reason: EpochCheckpointIssue::UncommittedEpoch
                }
            ))
        ));
        let keys = rotated.complete(&SignedRotationEvents {
            trigger: &trigger,
            checkpoint: &checkpoint,
        })?;
        let [VaultOperation::EpochCheckpoint { secrets, .. }] =
            checkpoint.body.operations.as_slice()
        else {
            anyhow::bail!("missing signed checkpoint");
        };
        let [payload] = secrets.as_slice() else {
            anyhow::bail!("a rotation must preserve the one encrypted secret");
        };
        let carried = AgeArmoredCiphertext::try_from(&payload.ciphertext)?;
        let current = VaultCrypto::new(&keys.secrets_key)?;
        assert_eq!(current.decrypt_value(&carried)?, expected);
        assert!(VaultCrypto::new(old_key)?.decrypt_value(&carried).is_err());
        Ok(())
    }

    #[test]
    fn an_empty_roster_commits_to_the_canonical_empty_array() -> anyhow::Result<()> {
        let old = VaultKeys::generate()?;
        let new = VaultKeys::generate()?;
        let holder = AppKey::generate();
        let contents = EpochCheckpointContents {
            secrets: Vec::new(),
            vault_name: EpochVaultName::Unnamed,
        };
        let checkpoint = VaultMetaRecordRewrap {
            records_snapshot: &[],
            old_members_key: &old.members_key,
            new_keys: &new,
            revoked: holder.app_id(),
        }
        .checkpoint(contents)?;
        let VaultOperation::EpochCheckpoint {
            members_checkpoint_hash: digest,
            ..
        } = checkpoint
        else {
            anyhow::bail!("missing empty checkpoint");
        };
        assert_eq!(
            digest,
            Sha256Hex::try_from(
                "4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945".to_owned()
            )?
        );
        Ok(())
    }

    struct TwoDeviceVault {
        owner: AppKey,
        joiner: AppKey,
        old_keys: VaultKeys,
        records: Vec<StoredSecretRecord>,
    }

    impl TwoDeviceVault {
        fn enrolled() -> anyhow::Result<Self> {
            let old_keys = VaultKeys::generate()?;
            let owner = AppKey::generate();
            let joiner = AppKey::generate();
            let (signing, _) = SigningIdentity::generate()?;
            let mut records =
                vec![owner.auth_record(&old_keys.secrets_key, &old_keys.members_key)?];
            records.extend(VaultMember::genesis_members_records(
                GenesisMembersRecordsRequest {
                    identity: &owner,
                    members_key: &old_keys.members_key,
                    enrolled_at: "2026-06-28T00:00:00Z",
                },
            )?);
            records.push(
                JoinRequestIssuance::with_signing_key(
                    &joiner,
                    "2026-06-28T00:01:00Z",
                    &crate::DeviceSigningPublicKey::from(&signing),
                )
                .issue()?,
            );
            let join = match VaultMetaState::pending_join_for_device(PendingJoinForDeviceRequest {
                records: &records,
                device_id: joiner.app_id(),
            })? {
                DeviceJoinStatus::Pending(join) => join,
                DeviceJoinStatus::NotRequested => {
                    return Err(io::Error::other("join request must exist").into());
                }
            };
            let mut state = VaultMetaState::try_from(records.as_slice())?;
            state.approve_pending_join(JoinRequestApproval {
                keys: &old_keys,
                approver: &owner,
                join,
            })?;

            Ok(Self {
                owner,
                joiner,
                old_keys,
                records: state.to_stored_records()?,
            })
        }

        fn revoke_joiner(
            &self,
            records: &[StoredSecretRecord],
        ) -> VaultResult<RotatedVaultSecrets> {
            VaultKeyRotation {
                records,
                old_keys: &self.old_keys,
                name: &ProjectedVaultName::Unnamed,
                revoked: self.joiner.app_id(),
            }
            .rotate()
        }

        fn verify_surviving_grants(&self, records: &[StoredSecretRecord]) -> anyhow::Result<()> {
            let rotation = self.revoke_joiner(records)?;
            let actor = EpochSigner::new()?;
            let trigger = actor.revoke(&self.joiner)?;
            let checkpoint = actor.sign(EpochEvent {
                parent: trigger.id()?,
                operation: VaultOperation::from(&rotation),
            })?;
            let keys = rotation.complete(&SignedRotationEvents {
                trigger: &trigger,
                checkpoint: &checkpoint,
            })?;
            let [
                VaultOperation::EpochCheckpoint {
                    rotated_meta_records,
                    ..
                },
            ] = checkpoint.body.operations.as_slice()
            else {
                anyhow::bail!("missing signed checkpoint");
            };
            let rows = rotated_meta_records.records();
            let view = VaultRecordView::from(rows);
            assert_eq!(rows.len(), 2);
            assert_eq!(view.secrets_key(&self.owner)?, keys.secrets_key);
            assert_eq!(view.members_key(&self.owner)?, keys.members_key);
            assert!(matches!(
                view.auth_envelopes(&self.joiner),
                Err(MultiDeviceError::AuthEnvelopeNotFound { .. })
            ));
            let roster = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
                records: rows,
                members_key: &keys.members_key,
            })?;
            assert!(
                matches!(roster.as_slice(), [survivor] if &survivor.device_id == self.owner.app_id())
            );
            Ok(())
        }
    }

    #[test]
    fn only_the_signed_revocation_target_loses_both_epoch_grants() -> anyhow::Result<()> {
        let vault = TwoDeviceVault::enrolled()?;
        let actor = EpochSigner::new()?;
        let rotation = vault.revoke_joiner(&vault.records)?;
        let wrong_trigger = actor.revoke(&vault.owner)?;
        let checkpoint = actor.sign(EpochEvent {
            parent: wrong_trigger.id()?,
            operation: VaultOperation::from(&rotation),
        })?;
        assert!(matches!(
            rotation.complete(&SignedRotationEvents {
                trigger: &wrong_trigger,
                checkpoint: &checkpoint,
            }),
            Err(crate::VaultError::Event(
                EventError::InvalidEpochCheckpointStructure {
                    reason: EpochCheckpointIssue::ParentNotRotation
                }
            ))
        ));

        // A causal merge can restore the original roster. The grants must be
        // just as restrictive as when the caller already staged the removal.
        vault.verify_surviving_grants(&vault.records)?;
        let staged = VaultMember::revoke_vault_member(RevokeVaultMemberRequest {
            records: &vault.records,
            members_key: &vault.old_keys.members_key,
            auth_id: &vault.joiner.auth_id(),
        })?;
        vault.verify_surviving_grants(&staged)?;
        assert!(matches!(
            VaultKeyRotation {
                records: &staged,
                old_keys: &vault.old_keys,
                name: &ProjectedVaultName::Unnamed,
                revoked: vault.owner.app_id(),
            }
            .rotate(),
            Err(crate::VaultError::MultiDevice(
                MultiDeviceError::CannotRemoveLastAccess
            ))
        ));
        Ok(())
    }

    #[test]
    fn checkpoint_meta_replay_preserves_every_device_grant() -> anyhow::Result<()> {
        let TwoDeviceVault {
            owner,
            joiner,
            old_keys,
            records,
        } = TwoDeviceVault::enrolled()?;
        let new_keys = VaultKeys::generate()?;
        let off_roster = AppKey::generate();
        let checkpoint = VaultMetaRecordRewrap {
            records_snapshot: &records,
            old_members_key: &old_keys.members_key,
            new_keys: &new_keys,
            revoked: off_roster.app_id(),
        }
        .checkpoint(EpochCheckpointContents {
            secrets: Vec::new(),
            vault_name: EpochVaultName::Unnamed,
        })?;
        let VaultOperation::EpochCheckpoint {
            members_checkpoint_hash,
            rotated_meta_records,
            ..
        } = &checkpoint
        else {
            anyhow::bail!("missing membership checkpoint");
        };
        let mut encrypted_members = Vec::new();
        for record in rotated_meta_records.records() {
            if let VaultMetaRecord::Member(..) = VaultMetaRecord::try_from(record)? {
                encrypted_members.push(record);
            }
        }
        assert_eq!(encrypted_members.len(), 2);
        assert_eq!(
            *members_checkpoint_hash,
            Sha256Hex::from_bytes(&serde_json::to_vec(&encrypted_members)?)
        );
        let mut state = VaultMetaState::try_from(records.as_slice())?;
        let old_grants = state.auth.clone();
        let requested_at = IsoTimestamp::parse("2026-06-28T00:02:00Z")?;
        VaultMetaOperationApplier::from(&mut state).apply(&VaultMetaOperationRequest {
            operation: &checkpoint,
            requested_at: &requested_at,
        })?;
        assert_ne!(state.auth, old_grants);
        assert_eq!(state.members.len(), 2);
        let replayed = state.to_stored_records()?;
        for identity in [&owner, &joiner] {
            assert_eq!(
                VaultRecordView::from(replayed.as_slice()).secrets_key(identity)?,
                new_keys.secrets_key
            );
            assert_eq!(
                VaultRecordView::from(replayed.as_slice()).members_key(identity)?,
                new_keys.members_key
            );
        }
        Ok(())
    }
}
