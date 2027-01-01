//! The only encoders for vault keys are private to these two encryption operations.

use super::{DeviceIdentitySecret, SymmetricKey};
use crate::auth::enrollment::EnrollmentTransfer;
use crate::ids::DevicePassphraseBinding;
use crate::{
    AgeArmoredCiphertext, AppKey, EnrollmentError, EnrollmentInvite, EnrollmentInviteVault,
    EnrollmentKeyringTarget, EnrollmentProviders, EnrollmentResult, InviteSigningSeed,
    KeyringInviteId, KeyringVaultEventId, MultiDeviceError, MultiDeviceResult, StoreId,
};
use aes_gcm::{
    Aes256Gcm,
    aead::{AeadInOut, Nonce, Tag},
};
use serde::Serialize;
use serde_json::Error as JsonError;
use std::io::{self, ErrorKind, Write};
use zeroize::Zeroizing;

impl DeviceIdentitySecret {
    pub(crate) fn seal_for_device(
        &self,
        binding: DevicePassphraseBinding<'_>,
    ) -> crate::DeviceKeyProtectionResult<Zeroizing<Vec<u8>>> {
        // Reserve the authentication tag before copying secret bytes so the
        // allocation cannot move while it still contains plaintext.
        let Self(secret) = self;
        let mut encrypted = Zeroizing::new(Vec::with_capacity(
            secret.len() + Tag::<Aes256Gcm>::default().len(),
        ));
        encrypted.extend_from_slice(secret.as_bytes());
        binding.seal_in_place(&mut encrypted)?;
        Ok(encrypted)
    }
}

// The remote derive creates a private encoder without implementing Serialize on the key.
#[derive(Serialize)]
#[serde(remote = "SymmetricKey")]
struct SealedKey(String);

/// Count the same JSON first so growing a buffer cannot discard a copy of a live key.
#[derive(Default)]
struct PayloadLength(usize);

impl Write for PayloadLength {
    fn write(&mut self, chunk: &[u8]) -> io::Result<usize> {
        let Self(length) = self;
        *length = length
            .checked_add(chunk.len())
            .ok_or(ErrorKind::FileTooLarge)?;
        Ok(chunk.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

enum PayloadBuffer {
    Enrollment,
    EpochRecovery,
}

impl PayloadBuffer {
    fn encode(self, payload: &impl Serialize) -> serde_json::Result<Zeroizing<Vec<u8>>> {
        let mut size = PayloadLength::default();
        serde_json::to_writer(&mut size, payload)?;
        let PayloadLength(length) = size;
        let capacity = match self {
            Self::Enrollment => length
                .checked_add(Tag::<Aes256Gcm>::default().len())
                .ok_or_else(|| JsonError::io(ErrorKind::FileTooLarge.into()))?,
            Self::EpochRecovery => length,
        };
        let mut plaintext = Zeroizing::new(Vec::new());
        plaintext
            .try_reserve_exact(capacity)
            .map_err(|_| JsonError::io(ErrorKind::OutOfMemory.into()))?;
        plaintext.resize(length, 0);
        serde_json::to_writer(plaintext.as_mut_slice(), payload)?;
        Ok(plaintext)
    }
}

#[derive(Serialize)]
struct InviteVault<'a> {
    store_id: &'a StoreId,
    key_epoch: &'a KeyringVaultEventId,
    #[serde(with = "SealedKey")]
    secrets_key: &'a SymmetricKey,
    #[serde(with = "SealedKey")]
    members_key: &'a SymmetricKey,
}

impl<'a> From<&'a EnrollmentInviteVault> for InviteVault<'a> {
    fn from(vault: &'a EnrollmentInviteVault) -> Self {
        Self {
            store_id: &vault.store_id,
            key_epoch: &vault.key_epoch,
            secrets_key: &vault.keys.secrets_key,
            members_key: &vault.keys.members_key,
        }
    }
}

#[derive(Serialize)]
struct EnrollmentInvitePayload<'a> {
    invite_id: &'a KeyringInviteId,
    signing_seed: &'a InviteSigningSeed,
    vaults: Vec<InviteVault<'a>>,
}

pub(crate) struct EnrollmentEncryption<'a> {
    pub(crate) cipher: &'a Aes256Gcm,
    pub(crate) nonce: &'a Nonce<Aes256Gcm>,
}

#[derive(Serialize)]
struct EnrollmentPlaintext<'a> {
    providers: &'a EnrollmentProviders,
    #[serde(rename = "identity")]
    keyring: &'a EnrollmentKeyringTarget,
    invite: EnrollmentInvitePayload<'a>,
}

impl EnrollmentTransfer<'_> {
    fn encode(self) -> EnrollmentResult<Zeroizing<Vec<u8>>> {
        let invite: &EnrollmentInvite = (&self).into();
        let payload = EnrollmentPlaintext {
            providers: (&self).into(),
            keyring: (&self).into(),
            invite: EnrollmentInvitePayload {
                invite_id: &invite.invite_id,
                signing_seed: &invite.signing_seed,
                vaults: invite.vaults.iter().map(InviteVault::from).collect(),
            },
        };
        PayloadBuffer::Enrollment
            .encode(&payload)
            .map_err(EnrollmentError::Serialize)
    }

    pub(crate) fn encrypt(
        self,
        encryption: EnrollmentEncryption<'_>,
    ) -> EnrollmentResult<Zeroizing<Vec<u8>>> {
        let mut buffer = self.encode()?;
        encryption
            .cipher
            .encrypt_in_place(encryption.nonce, &[], &mut *buffer)
            .map_err(|_| EnrollmentError::WrongPassword)?;
        Ok(buffer)
    }
}

/// Seal the pending security epoch to the installation that can resume its publication.
pub struct EpochRecoverySeal<'a> {
    pub new_secrets_key: &'a SymmetricKey,
    pub new_members_key: &'a SymmetricKey,
    pub trigger_event_yaml: &'a str,
    pub checkpoint_event_yaml: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EpochRecoveryPayload<'a> {
    #[serde(with = "SealedKey")]
    new_secrets_key: &'a SymmetricKey,
    #[serde(with = "SealedKey")]
    new_members_key: &'a SymmetricKey,
    trigger_event_yaml: &'a str,
    checkpoint_event_yaml: &'a str,
}

impl EpochRecoverySeal<'_> {
    pub fn seal_for(self, owner: &AppKey) -> MultiDeviceResult<AgeArmoredCiphertext> {
        let payload = EpochRecoveryPayload {
            new_secrets_key: self.new_secrets_key,
            new_members_key: self.new_members_key,
            trigger_event_yaml: self.trigger_event_yaml,
            checkpoint_event_yaml: self.checkpoint_event_yaml,
        };
        let plaintext = PayloadBuffer::EpochRecovery
            .encode(&payload)
            .map_err(MultiDeviceError::AuthEnvelopesSerialize)?;
        owner.public_key().seal_bytes(&plaintext)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::enrollment::EnrollmentProviderPayload;
    use crate::wire::DecryptedBytes;
    use crate::{
        DecryptedPlaintext, EnrollmentIssueInput, EnrollmentProvider, EnrollmentProviderDataRef,
        SharedEnrollmentProvider, SharedEnrollmentProviderData,
    };
    use serde_json::json;
    use std::str;

    #[test]
    fn shared_grant_wire_rejects_personal_oauth_provider_data() -> anyhow::Result<()> {
        let provider = EnrollmentProvider::from(SharedEnrollmentProvider::google_drive(
            "joiner@example.com".to_owned(),
            "shared-folder-abc".to_owned(),
        ));
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::from(provider),
            keyring: EnrollmentKeyringTarget::fixture("Shared keyring"),
            invite: EnrollmentInvite::fixture()?,
            entry_id: "entry-shared".to_owned(),
            issued_at: "2026-06-21T00:00:00Z".to_owned(),
        };
        let encoded = EnrollmentTransfer::try_from(&input)?.encode()?;
        let wire = str::from_utf8(&encoded)?;
        assert!(
            wire.contains(
                r#""identity":{"identity_id":"idn_abcdefghijk","label":"Shared keyring"}"#
            )
        );
        let decoded: EnrollmentProviderPayload = serde_json::from_slice(&encoded)?;
        assert_eq!(decoded.keyring.label, "Shared keyring");
        match EnrollmentProviderDataRef::from(decoded.providers.first()) {
            EnrollmentProviderDataRef::Shared(SharedEnrollmentProviderData::GoogleDrive {
                storage_target_id,
                ..
            }) => assert_eq!(storage_target_id, "shared-folder-abc"),
            other => anyhow::bail!("expected shared Google Drive grant, got {other:?}"),
        }
        assert!(!wire.contains("access_token"));
        assert!(!wire.contains("refresh_token"));

        let invalid = json!({
            "onboardingType": "shared-provider-grant",
            "provider": {
                "type": "oauth-file",
                "preset": "google-drive",
                "access_token": "owner-token"
            }
        });
        assert!(serde_json::from_value::<EnrollmentProvider>(invalid).is_err());
        Ok(())
    }

    #[test]
    fn sealed_epoch_preserves_the_existing_json_and_hex_spelling() -> anyhow::Result<()> {
        let owner = AppKey::generate()?;
        let sealed = EpochRecoverySeal {
            new_secrets_key: &SymmetricKey::parse(&"aB".repeat(32))?,
            new_members_key: &SymmetricKey::parse(&"Cd".repeat(32))?,
            trigger_event_yaml: "trigger\n",
            checkpoint_event_yaml: "checkpoint\n",
        }
        .seal_for(&owner)?;
        let opened = owner.open_utf8(&sealed)?;
        let expected = concat!(
            r#"{"newSecretsKey":"aBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaBaB","#,
            r#""newMembersKey":"CdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCdCd","#,
            r#""triggerEventYaml":"trigger\n","checkpointEventYaml":"checkpoint\n"}"#,
        );
        let expected = DecryptedPlaintext::try_from(DecryptedBytes(Zeroizing::new(
            expected.as_bytes().to_vec(),
        )))?;
        assert_eq!(opened, expected);
        Ok(())
    }
}
