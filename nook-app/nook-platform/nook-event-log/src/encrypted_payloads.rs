//! Structural checks for the encrypted fields of an event about to be stored.
//! Signing authenticates the author's bytes, not the contents of a ciphertext
//! field. These checks need no recipient keys and do not replace authentication.

use crate::{
    AgeArmoredCiphertext, EpochMetadataStateV1, EpochVaultNameV1, EventResult,
    IdentityControlOperationV1, IdentityEventV2, IdentityProvenanceV1, IdentityProvenanceV2,
    IdentityProvenanceVersions, VaultEventV1, VaultOperationV1,
};
use nook_auth2::ValidationError;

impl VaultEventV1 {
    /// Check every protected field before admitting this event to durable storage.
    pub fn validate_encrypted_payloads(&self) -> EventResult<()> {
        for operation in &self.body.operations {
            operation.validate_encrypted_payloads()?;
        }
        Ok(())
    }
}

impl VaultOperationV1 {
    fn validate_encrypted_payloads(&self) -> EventResult<()> {
        let armored = AgeArmoredCiphertext::is_armored;
        let protected = match self {
            Self::VaultImported { secrets, .. } => secrets
                .iter()
                .all(|secret| armored(secret.ciphertext.as_str())),
            Self::SecretCreated { secret }
            | Self::SecretReplaced {
                new_secret: secret, ..
            } => armored(secret.ciphertext.as_str()),
            Self::JoinApproved {
                secrets_key_ciphertext,
                members_key_ciphertext,
                ..
            } => {
                armored(secrets_key_ciphertext.as_str()) && armored(members_key_ciphertext.as_str())
            }
            Self::SentinelSharesIssued { shares } => shares
                .iter()
                .all(|share| armored(share.ciphertext.as_str())),
            Self::VaultNamed { name } => armored(name.as_str()),
            Self::EpochCheckpoint {
                secrets,
                rotated_meta_records,
                vault_name,
                ..
            } => {
                if let EpochMetadataStateV1::Replace(records) = rotated_meta_records {
                    for record in records {
                        if !record.is_protected_for_storage() {
                            return Err(ValidationError::AgeArmoredInvalid.into());
                        }
                    }
                }
                if let EpochVaultNameV1::Named(name) = vault_name
                    && !armored(name.as_str())
                {
                    return Err(ValidationError::AgeArmoredInvalid.into());
                }
                secrets
                    .iter()
                    .all(|secret| armored(secret.ciphertext.as_str()))
            }
            Self::SecretDeleted { .. }
            | Self::SecretConflictResolved { .. }
            | Self::JoinRequested { .. }
            | Self::SentinelParticipantEnrolled { .. }
            | Self::JoinDenied { .. }
            | Self::MemberRenamed { .. }
            | Self::DeviceRevoked { .. }
            | Self::VaultCleared => true,
        };
        if !protected {
            return Err(ValidationError::AgeArmoredInvalid.into());
        }
        Ok(())
    }
}

impl IdentityEventV2 {
    /// Check the sealed identity data, including independently signed evidence.
    pub fn validate_encrypted_payloads(&self) -> EventResult<()> {
        for operation in &self.body.operations {
            operation.validate_encrypted_payloads()?;
        }
        match &self.provenance {
            IdentityProvenanceVersions::V1(IdentityProvenanceV1::Unrecorded)
            | IdentityProvenanceVersions::V2(IdentityProvenanceV2::Unrecorded) => {}
            IdentityProvenanceVersions::V1(IdentityProvenanceV1::Recorded {
                recipients, ..
            })
            | IdentityProvenanceVersions::V2(IdentityProvenanceV2::Recorded {
                recipients, ..
            }) => {
                for recipient in recipients {
                    if !AgeArmoredCiphertext::is_armored(recipient.ciphertext.as_str()) {
                        return Err(ValidationError::AgeArmoredInvalid.into());
                    }
                }
            }
        }
        Ok(())
    }
}

impl IdentityControlOperationV1 {
    fn validate_encrypted_payloads(&self) -> EventResult<()> {
        let armored = AgeArmoredCiphertext::is_armored;
        let protected = match self {
            Self::MemberApproved { vault_deks, .. }
            | Self::MemberJoinedByInvite { vault_deks, .. } => vault_deks.iter().all(|grant| {
                armored(grant.secrets_key_ciphertext.as_str())
                    && armored(grant.members_key_ciphertext.as_str())
            }),
            Self::RecoveryKeyAdded { sealed_secret, .. } => {
                armored(sealed_secret.ciphertext().as_str())
            }
            Self::VaultRegistered { recipients, .. } | Self::VaultDekGranted { recipients, .. } => {
                recipients.iter().all(|grant| {
                    armored(grant.secrets_key_ciphertext.as_str())
                        && armored(grant.members_key_ciphertext.as_str())
                })
            }
            Self::IdentityNamed { recipients } => recipients
                .iter()
                .all(|recipient| armored(recipient.name_ciphertext.as_str())),
            Self::IdentityCreated { .. }
            | Self::MemberJoinRequested { .. }
            | Self::MemberJoinDenied { .. }
            | Self::MemberInvited { .. }
            | Self::MemberRevoked { .. }
            | Self::MemberRenamed { .. }
            | Self::VaultRemoved { .. }
            | Self::ProviderMounted { .. }
            | Self::ProviderUnmounted { .. }
            | Self::IdentityPublicNameSet { .. } => true,
        };
        if !protected {
            return Err(ValidationError::AgeArmoredInvalid.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_control::test_fixtures::Fixture;
    use crate::test_support::{epoch, signing_key, store};
    use crate::{
        EncryptedSecretPayload, MemberVaultDek, OpaqueCiphertext, SecretFingerprint, SecretId,
        SecretType, Sha256Hex, VaultEvent,
    };
    use nook_auth2::{VaultCrypto, VaultKeys};

    #[test]
    fn a_valid_signature_cannot_admit_plaintext_as_a_secret() -> anyhow::Result<()> {
        let signer = signing_key();
        let mut body = VaultEvent::fixture_genesis(&signer)?.body;
        let keys = VaultKeys::generate()?;
        let cipher = VaultCrypto::new(&keys.secrets_key)?.encrypt_value("test credential")?;
        let secret = EncryptedSecretPayload::from_armored(
            &SecretId::from_vault_record("secret_abc12345678"),
            SecretType::Login,
            cipher.as_str(),
            SecretFingerprint::from_trusted("identity".to_owned()),
            SecretFingerprint::from_trusted("version".to_owned()),
        );
        let [VaultOperationV1::VaultImported { secrets, .. }] = body.operations.as_mut_slice()
        else {
            anyhow::bail!("missing genesis import");
        };
        secrets.push(secret.clone());
        let encrypted = VaultEvent::sign(body.clone(), &signer)?;
        encrypted.validate_encrypted_payloads()?;
        let original = VaultEvent::serialize_event_storage_yaml(&encrypted)?;
        let decoded = VaultEvent::parse_remote_event_storage_bytes(&original)?;
        decoded.validate_encrypted_payloads()?;
        assert_eq!(
            VaultEvent::serialize_event_storage_yaml(&decoded)?,
            original
        );

        let mut invalid = secret;
        invalid.ciphertext = OpaqueCiphertext::from_trusted("private-input-marker".to_owned());
        body.operations
            .push(VaultOperationV1::SecretCreated { secret: invalid });
        let signed = VaultEvent::sign(body, &signer)?;
        signed.validate_envelope(&store()?)?;
        let bytes = VaultEvent::serialize_event_storage_yaml(&signed)?;
        let remote = VaultEvent::parse_remote_event_storage_bytes(&bytes)?;
        let Err(error) = remote.validate_encrypted_payloads() else {
            anyhow::bail!("accepted a signed plaintext secret");
        };
        assert!(!error.to_string().contains("private-input-marker"));
        Ok(())
    }

    #[test]
    fn a_checkpoint_cannot_hide_a_plaintext_name() {
        let checkpoint = VaultOperationV1::EpochCheckpoint {
            secrets: vec![],
            members_checkpoint_hash: Sha256Hex::from_trusted("00".repeat(32)),
            rotated_meta_records: EpochMetadataStateV1::Replace(vec![]),
            vault_name: EpochVaultNameV1::Named(OpaqueCiphertext::from_trusted(
                "private-input-marker".to_owned(),
            )),
        };
        assert!(checkpoint.validate_encrypted_payloads().is_err());
    }

    #[test]
    fn both_wrapped_keys_in_an_identity_grant_are_required() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let app = &fixture.founder.app;
        let mut grant = MemberVaultDek {
            app_id: app.app_id().clone(),
            secrets_key_ciphertext: app.seal_utf8("test secrets key")?,
            members_key_ciphertext: app.seal_utf8("test members key")?,
        };
        let registration = |recipient| -> EventResult<IdentityEventV2> {
            fixture.log.build_append(
                vec![IdentityControlOperationV1::VaultRegistered {
                    store_id: store()?,
                    key_epoch: epoch()?,
                    recipients: vec![recipient],
                }],
                &fixture.founder.signing(&fixture.at),
            )
        };
        registration(grant.clone())?.validate_encrypted_payloads()?;
        grant.members_key_ciphertext =
            AgeArmoredCiphertext::from_trusted_armored("private-input-marker".to_owned());
        let signed = registration(grant)?;
        signed.validate_envelope(&fixture.identity_id)?;
        assert!(signed.validate_encrypted_payloads().is_err());
        Ok(())
    }
}
