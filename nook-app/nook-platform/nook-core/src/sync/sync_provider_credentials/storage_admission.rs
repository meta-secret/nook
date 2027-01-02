//! Require a complete recipient-encrypted age envelope for each credential crossing a persistence boundary.
//! Extension pairing can check the structure while locked. Opening the credential
//! with the device identity authenticates it for the recipient.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::RecipientEnvelopes;
use crate::{AgeArmoredCiphertext, AuthProvidersSnapshot, StorageProvider, ValidationError};

/// A row cannot cross the storage boundary with a rejected credential.
#[derive(Debug, thiserror::Error)]
pub enum ProviderCredentialAdmissionError {
    #[error("Engine precondition failed: ProviderCredentialUnencrypted")]
    Unencrypted(#[from] ValidationError),
}

/// A structurally checked extension row, with no claim about its recipient.
#[derive(serde::Serialize)]
#[serde(transparent)]
pub struct AdmittedProviderRow(StorageProvider);

impl TryFrom<StorageProvider> for AdmittedProviderRow {
    type Error = ProviderCredentialAdmissionError;

    fn try_from(row: StorageProvider) -> Result<Self, Self::Error> {
        row.check_credential_envelopes()?;
        Ok(Self(row))
    }
}

impl StorageProvider {
    fn check_credential_envelopes(&self) -> Result<(), ProviderCredentialAdmissionError> {
        for secret in self.provider.secrets() {
            AgeArmoredCiphertext::try_from(secret)?;
        }
        Ok(())
    }
}

impl TryFrom<AuthProvidersSnapshot> for RecipientEnvelopes {
    type Error = ProviderCredentialAdmissionError;

    fn try_from(snapshot: AuthProvidersSnapshot) -> Result<Self, Self::Error> {
        for row in &snapshot.providers {
            row.check_credential_envelopes()?;
        }
        Ok(Self { snapshot })
    }
}

impl RecipientEnvelopes {
    /// Both merge operations select whole credentials from checked snapshots.
    /// Neither operation proves that a key can open the resulting set.
    #[must_use]
    pub fn replace_active_vault_grants(self, incoming: &Self) -> Self {
        Self {
            snapshot: self
                .snapshot
                .replace_active_vault_grants(&incoming.snapshot),
        }
    }

    #[must_use]
    pub fn replace_keyring_providers(self, incoming: &Self) -> Self {
        Self {
            snapshot: self
                .snapshot
                .replace_keyring_providers(&incoming.snapshot.providers),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AdmittedProviderRow, ProviderCredentialAdmissionError, RecipientEnvelopes};
    use crate::{
        AGE_ARMOR_MARKER, ActiveVaultScope, AppKey, AuthProvidersSnapshot, MultiDeviceError,
        ProviderSecretText, ValidationError, VaultCrypto, VaultKeys,
    };

    #[test]
    fn a_marker_inside_a_plaintext_credential_never_authorizes_storage() -> anyhow::Result<()> {
        let identity = AppKey::generate();
        let marker = ProviderSecretText::try_from(format!("private-token {AGE_ARMOR_MARKER}"))?;
        let snapshot =
            AuthProvidersSnapshot::credential_fixture()?.with_spare_secret(marker.clone())?;
        let sealed = snapshot.sealed_credentials_projection(&identity.public_key())?;
        let encrypted: &AuthProvidersSnapshot = (&sealed).into();
        let damaged = encrypted.clone().with_spare_secret(marker)?;
        assert!(matches!(
            RecipientEnvelopes::try_from(damaged),
            Err(ProviderCredentialAdmissionError::Unencrypted(
                ValidationError::AgeArmoredInvalid
            ))
        ));
        let wire = serde_json::to_string(encrypted)?;
        assert!(!wire.contains("private-token"));
        let opened = AuthProvidersSnapshot::from(sealed)
            .open_credentials(&identity)
            .map_err(MultiDeviceError::from)?;
        assert_eq!(AuthProvidersSnapshot::from(opened), snapshot);
        Ok(())
    }

    #[test]
    fn password_encryption_cannot_stand_in_for_a_recipient_envelope() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let protected = VaultCrypto::new(&keys.secrets_key)?.encrypt_value("private-token")?;
        let sealed = AuthProvidersSnapshot::credential_fixture()?
            .sealed_credentials_projection(&AppKey::generate().public_key())?;
        let damaged = AuthProvidersSnapshot::from(sealed)
            .with_spare_secret(ProviderSecretText::try_from(protected)?)?;
        assert!(matches!(
            RecipientEnvelopes::try_from(damaged),
            Err(ProviderCredentialAdmissionError::Unencrypted(
                ValidationError::AgeArmoredInvalid
            ))
        ));
        Ok(())
    }

    #[test]
    fn admission_accepts_sealed_credentials_only() -> anyhow::Result<()> {
        let identity = AppKey::generate();
        let plain = AuthProvidersSnapshot::credential_fixture()?;
        let sealed = plain.sealed_credentials_projection(&identity.public_key())?;
        for row in plain.providers {
            match row.provider.secrets().len() {
                0 => assert!(AdmittedProviderRow::try_from(row).is_ok()),
                _ => assert!(matches!(
                    AdmittedProviderRow::try_from(row),
                    Err(ProviderCredentialAdmissionError::Unencrypted(
                        ValidationError::AgeArmoredInvalid
                    ))
                )),
            }
        }
        let encrypted: &AuthProvidersSnapshot = (&sealed).into();
        let wire = serde_json::to_vec(encrypted)?;
        let stored: AuthProvidersSnapshot = serde_json::from_slice(&wire)?;
        let checked = RecipientEnvelopes::try_from(stored)?;
        assert_eq!(<&AuthProvidersSnapshot>::from(&checked), encrypted);
        let empty = AuthProvidersSnapshot {
            providers: Vec::new(),
            active_vault_store_id: ActiveVaultScope::StoreId("store-1".to_owned()),
        };
        let bound = RecipientEnvelopes::try_from(empty)?.authenticate_for(&identity)?;
        // With no credentials to open, the original recipient still binds the approval.
        assert!(bound.reauthenticate_for(&AppKey::generate()).is_err());
        Ok(())
    }
}
