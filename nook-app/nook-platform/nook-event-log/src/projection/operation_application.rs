//! Application of one validated vault operation to materialized state.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::replacements::{Change, ReplacementHistory, Resolution};
use super::{
    ProjectedSecret, ProjectedSecretLifecycle, ProjectedSecretOrigin, ProjectedVaultName,
    VaultProjection,
};
use crate::canonical::EventId;
use crate::event::{EncryptedSecretPayload, VaultOperation};

use crate::{EventError, EventResult};
use nook_auth2::StoredSecretRecord;
use std::mem;

enum Insertion {
    New,
    Duplicate,
}

impl VaultProjection {
    #[allow(clippy::too_many_lines)] // One exhaustive match keeps event projection behavior auditable.
    pub(super) fn apply_operation(
        &mut self,
        event_id: &EventId,
        operation: &VaultOperation,
        history: &mut ReplacementHistory,
    ) -> EventResult<()> {
        match operation {
            VaultOperation::VaultImported { secrets, .. } => {
                for secret in secrets {
                    history.require_available(&secret.id)?;
                    self.insert_secret(event_id, secret, ProjectedSecretOrigin::Created)?;
                }
            }
            VaultOperation::EpochCheckpoint {
                secrets,
                vault_name,
                ..
            } => {
                let previous = mem::take(&mut self.secrets);
                // The checkpoint carries the name under the new key; a name
                // under the retired key could not be read after the rotation.
                self.vault_name = match vault_name {
                    crate::EpochVaultName::Named(name) => ProjectedVaultName::Named(name.clone()),
                    crate::EpochVaultName::Unnamed => ProjectedVaultName::Unnamed,
                };
                for secret in secrets {
                    history.require_available(&secret.id)?;
                    // Re-encryption changes the payload, not the branch that created it.
                    match previous.get(&secret.id) {
                        Some(entry)
                            if matches!(
                                entry.origin,
                                ProjectedSecretOrigin::Replacement { .. }
                            ) =>
                        {
                            self.insert_secret(&entry.created_by, secret, entry.origin.clone())?;
                        }
                        _ => {
                            self.insert_secret(event_id, secret, ProjectedSecretOrigin::Created)?;
                        }
                    }
                }
                history.retired.extend(
                    previous
                        .into_iter()
                        .filter(|(id, _)| !self.secrets.contains_key(id))
                        .map(|(id, entry)| (id, entry.lifecycle)),
                );
            }
            VaultOperation::SecretCreated { secret } => {
                history.require_available(&secret.id)?;
                self.insert_secret(event_id, secret, ProjectedSecretOrigin::Created)?;
            }
            VaultOperation::SecretDeleted { secret_id } => {
                if let Some(entry) = self.secrets.get_mut(secret_id) {
                    entry.lifecycle = ProjectedSecretLifecycle::Deleted {
                        by: event_id.clone(),
                    };
                }
            }
            VaultOperation::SecretReplaced { old_id, new_secret } => {
                history.require_available(&new_secret.id)?;
                let insertion = self.insert_secret(
                    event_id,
                    new_secret,
                    ProjectedSecretOrigin::Replacement {
                        from: old_id.clone(),
                    },
                )?;
                if matches!(insertion, Insertion::Duplicate) {
                    return Ok(());
                }
                if let Some(entry) = self.secrets.get_mut(old_id) {
                    entry.lifecycle = ProjectedSecretLifecycle::Deleted {
                        by: event_id.clone(),
                    };
                }
                history.changes.push(Change::Replace {
                    event: event_id.clone(),
                    from: old_id.clone(),
                    to: new_secret.id.clone(),
                });
                history
                    .by_old
                    .entry(old_id.clone())
                    .or_default()
                    .push((event_id.clone(), new_secret.id.clone()));
            }
            VaultOperation::SecretConflictResolved {
                old_id,
                chosen_secret_id,
                rejected_secret_ids,
            } => {
                history.changes.push(Change::Resolve(Resolution {
                    event: event_id.clone(),
                    old: old_id.clone(),
                    chosen: chosen_secret_id.clone(),
                    rejected: rejected_secret_ids.clone(),
                }));
            }
            VaultOperation::VaultNamed { name } => {
                self.vault_name = ProjectedVaultName::Named(name.clone());
            }
            VaultOperation::VaultCleared => {
                self.cleared = true;
                *history = ReplacementHistory::default();
                self.secrets.clear();
            }
            VaultOperation::JoinRequested { .. }
            | VaultOperation::JoinApproved { .. }
            | VaultOperation::SentinelParticipantEnrolled { .. }
            | VaultOperation::SentinelSharesIssued { .. }
            | VaultOperation::JoinDenied { .. }
            | VaultOperation::MemberRenamed { .. }
            | VaultOperation::DeviceRevoked { .. } => {}
        }
        Ok(())
    }

    fn insert_secret(
        &mut self,
        event_id: &EventId,
        secret: &EncryptedSecretPayload,
        origin: ProjectedSecretOrigin,
    ) -> EventResult<Insertion> {
        if let Some(existing) = self.secrets.get(&secret.id) {
            // Exact reimports are idempotent, including for tombstones.
            if existing.record == StoredSecretRecord::from(secret)
                && existing.identity_fingerprint == secret.identity_fingerprint
                && existing.fingerprint == secret.fingerprint
                && existing.origin == origin
            {
                return Ok(Insertion::Duplicate);
            }
            return Err(EventError::ConflictingSecretVersion);
        }
        self.secrets.insert(
            secret.id.clone(),
            ProjectedSecret {
                record: StoredSecretRecord::from(secret),
                identity_fingerprint: secret.identity_fingerprint.clone(),
                fingerprint: secret.fingerprint.clone(),
                created_by: event_id.clone(),
                lifecycle: ProjectedSecretLifecycle::Live,
                origin,
            },
        );
        Ok(Insertion::New)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SecretFingerprint;
    use nook_auth2::{OpaqueCiphertext, SecretId, SecretType, Sha256Hex};

    impl EventId {
        fn projection_fixture() -> crate::EventResult<Self> {
            EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")
        }
    }

    impl EncryptedSecretPayload {
        fn projection_fixture(value: &str) -> Self {
            EncryptedSecretPayload {
                id: SecretId::from_vault_record(value),
                secret_type: SecretType::ApiKey,
                ciphertext: OpaqueCiphertext::from(format!("cipher-{value}")),
                identity_fingerprint: SecretFingerprint::from_trusted(format!("identity-{value}")),
                fingerprint: SecretFingerprint::from_trusted(format!("version-{value}")),
            }
        }
    }

    #[test]
    fn secret_lifecycle_operations_update_records_and_replacement_history() -> anyhow::Result<()> {
        let mut projection = VaultProjection::default();
        let mut replacements = ReplacementHistory::default();
        let creator = EventId::projection_fixture()?;
        let original_id = SecretId::from_vault_record("secret_original100");

        projection.apply_operation(
            &creator,
            &VaultOperation::SecretCreated {
                secret: EncryptedSecretPayload::projection_fixture("secret_original100"),
            },
            &mut replacements,
        )?;
        let original = projection
            .secrets
            .get(&original_id)
            .ok_or_else(|| anyhow::anyhow!("created secret must be projected"))?;
        assert!(matches!(original.lifecycle, ProjectedSecretLifecycle::Live));

        let replacement_id = SecretId::from_vault_record("secret_replaced100");
        projection.apply_operation(
            &creator,
            &VaultOperation::SecretReplaced {
                old_id: original_id.clone(),
                new_secret: EncryptedSecretPayload::projection_fixture("secret_replaced100"),
            },
            &mut replacements,
        )?;
        let original = projection
            .secrets
            .get(&original_id)
            .ok_or_else(|| anyhow::anyhow!("replaced secret must retain its tombstone"))?;
        assert!(matches!(
            original.lifecycle,
            ProjectedSecretLifecycle::Deleted { .. }
        ));
        let replacement = projection
            .secrets
            .get(&replacement_id)
            .ok_or_else(|| anyhow::anyhow!("replacement secret must be projected"))?;
        assert_eq!(
            replacement.origin,
            ProjectedSecretOrigin::Replacement {
                from: original_id.clone()
            }
        );
        let replacement_history = replacements
            .by_old
            .get(&original_id)
            .ok_or_else(|| anyhow::anyhow!("replacement history must retain the original"))?;
        let first_replacement = replacement_history
            .first()
            .ok_or_else(|| anyhow::anyhow!("replacement history must contain the new secret"))?;
        assert_eq!(first_replacement.1, replacement_id);

        projection.apply_operation(
            &creator,
            &VaultOperation::SecretDeleted {
                secret_id: SecretId::from_vault_record("secret_replaced100"),
            },
            &mut replacements,
        )?;
        let replacement = projection
            .secrets
            .get(&SecretId::from_vault_record("secret_replaced100"))
            .ok_or_else(|| anyhow::anyhow!("deleted replacement must retain its tombstone"))?;
        assert!(matches!(
            replacement.lifecycle,
            ProjectedSecretLifecycle::Deleted { .. }
        ));
        Ok(())
    }

    #[test]
    fn import_materializes_state_and_clear_removes_it() -> anyhow::Result<()> {
        let mut projection = VaultProjection::default();
        let mut replacements = ReplacementHistory::default();
        let importer = EventId::projection_fixture()?;
        projection.apply_operation(
            &importer,
            &VaultOperation::VaultImported {
                source_content_hash: Sha256Hex::from_trusted("deadbeef".repeat(8)),
                secrets: vec![EncryptedSecretPayload::projection_fixture(
                    "secret_imported100",
                )],
            },
            &mut replacements,
        )?;
        assert!(
            projection
                .secrets
                .contains_key(&SecretId::from_vault_record("secret_imported100"))
        );

        projection.apply_operation(&importer, &VaultOperation::VaultCleared, &mut replacements)?;
        assert!(projection.cleared);
        assert!(projection.secrets.is_empty());
        Ok(())
    }

    #[test]
    fn epoch_checkpoint_replaces_secret_snapshot() -> anyhow::Result<()> {
        let mut projection = VaultProjection::default();
        let old_event = EventId::projection_fixture()?;
        projection.insert_secret(
            &old_event,
            &EncryptedSecretPayload::projection_fixture("secret_oldrecord10"),
            ProjectedSecretOrigin::Created,
        )?;
        let replacement = EncryptedSecretPayload::projection_fixture("secret_newrecord10");

        projection.apply_operation(
            &EventId::projection_fixture()?,
            &VaultOperation::EpochCheckpoint {
                vault_name: crate::EpochVaultName::Unnamed,
                secrets: vec![replacement.clone()],
                members_checkpoint_hash: Sha256Hex::from_trusted("deadbeef".repeat(8)),
                rotated_meta_records: crate::EpochMetadataState::from(Vec::new()),
            },
            &mut ReplacementHistory::default(),
        )?;

        assert_eq!(projection.secrets.len(), 1);
        assert!(
            !projection
                .secrets
                .contains_key(&SecretId::from_vault_record("secret_oldrecord10"))
        );
        assert!(projection.secrets.contains_key(&replacement.id));
        Ok(())
    }

    #[test]
    fn the_latest_name_wins_and_each_checkpoint_carries_it_forward() -> anyhow::Result<()> {
        let mut projection = VaultProjection::default();
        let mut replacements = ReplacementHistory::default();
        let event = EventId::projection_fixture()?;
        let name = |ciphertext: &str| OpaqueCiphertext::from(ciphertext.to_owned());
        let checkpoint = |vault_name| VaultOperation::EpochCheckpoint {
            secrets: Vec::new(),
            members_checkpoint_hash: Sha256Hex::from_trusted("deadbeef".repeat(8)),
            rotated_meta_records: crate::EpochMetadataState::from(Vec::new()),
            vault_name,
        };
        assert_eq!(projection.vault_name, ProjectedVaultName::Unnamed);

        for ciphertext in ["cipher-personal", "cipher-family"] {
            projection.apply_operation(
                &event,
                &VaultOperation::VaultNamed {
                    name: name(ciphertext),
                },
                &mut replacements,
            )?;
        }
        assert_eq!(
            projection.vault_name,
            ProjectedVaultName::Named(name("cipher-family"))
        );

        projection.apply_operation(
            &event,
            &checkpoint(crate::EpochVaultName::Named(name(
                "cipher-family-next-epoch",
            ))),
            &mut replacements,
        )?;
        assert_eq!(
            projection.vault_name,
            ProjectedVaultName::Named(name("cipher-family-next-epoch"))
        );

        // A name under the retired key is unreadable in the new epoch.
        projection.apply_operation(
            &event,
            &checkpoint(crate::EpochVaultName::Unnamed),
            &mut replacements,
        )?;
        assert_eq!(projection.vault_name, ProjectedVaultName::Unnamed);
        Ok(())
    }
}
