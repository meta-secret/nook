//! Require a complete age envelope for each credential crossing a persistence boundary.
//! Extension pairing can check the structure while locked. Opening the credential
//! with the device identity authenticates it for the recipient.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::{AgeArmoredCiphertext, AuthProvidersSnapshot, ProviderSecretText, StorageProvider};

/// Storage requires structurally valid armor for every credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderCredentialStorageAdmission {
    MarkerCompatible,
    PlaintextPresent,
}

/// The observed envelope determines whether sealing is still required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderCredentialEncoding {
    ArmorMarked,
    Plaintext,
}

impl ProviderCredentialEncoding {
    #[must_use]
    pub fn observe(secret: &ProviderSecretText) -> Self {
        if AgeArmoredCiphertext::is_armored(secret.expose()) {
            Self::ArmorMarked
        } else {
            Self::Plaintext
        }
    }
}

impl AuthProvidersSnapshot {
    #[must_use]
    pub fn credential_storage_admission(&self) -> ProviderCredentialStorageAdmission {
        match self.providers.iter().find(|provider| {
            provider.credential_storage_admission()
                == ProviderCredentialStorageAdmission::PlaintextPresent
        }) {
            Some(_) => ProviderCredentialStorageAdmission::PlaintextPresent,
            None => ProviderCredentialStorageAdmission::MarkerCompatible,
        }
    }
}

impl StorageProvider {
    /// Admit only age-armored provider credentials for extension storage.
    #[must_use]
    pub fn credential_storage_admission(&self) -> ProviderCredentialStorageAdmission {
        match self.provider.secrets().into_iter().find(|secret| {
            ProviderCredentialEncoding::observe(secret) == ProviderCredentialEncoding::Plaintext
        }) {
            Some(_) => ProviderCredentialStorageAdmission::PlaintextPresent,
            None => ProviderCredentialStorageAdmission::MarkerCompatible,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ProviderCredentialStorageAdmission;
    use crate::{
        AGE_ARMOR_MARKER, ActiveVaultScope, AuthProvidersSnapshot, DeviceIdentity,
        ProviderCredentialRejection, ProviderSecretText,
    };

    #[test]
    fn a_marker_inside_a_plaintext_credential_never_authorizes_storage() -> anyhow::Result<()> {
        let identity = DeviceIdentity::generate()?;
        let mut snapshot = AuthProvidersSnapshot::credential_fixture()?;
        for row in &mut snapshot.providers {
            row.provider = row.provider.transition_secrets(|_| {
                ProviderSecretText::try_from(format!("private-token {AGE_ARMOR_MARKER}"))
            })?;
        }
        assert_eq!(
            snapshot.credential_storage_admission(),
            ProviderCredentialStorageAdmission::PlaintextPresent
        );
        let sealed = snapshot.sealed_credentials_projection(&identity)?;
        assert_eq!(
            sealed.credential_storage_admission(),
            ProviderCredentialStorageAdmission::MarkerCompatible
        );
        assert!(!serde_json::to_string(&sealed)?.contains("private-token"));
        let opened = sealed
            .open_credentials(&identity)
            .map_err(ProviderCredentialRejection::into_cause)?;
        let unchanged = opened == snapshot;
        assert!(unchanged);
        Ok(())
    }

    #[test]
    fn admission_accepts_sealed_credentials_only() -> anyhow::Result<()> {
        let identity = DeviceIdentity::generate()?;
        let plain = AuthProvidersSnapshot::credential_fixture()?;
        assert_eq!(
            plain.credential_storage_admission(),
            ProviderCredentialStorageAdmission::PlaintextPresent
        );
        for row in &plain.providers {
            let expected = match row.provider.secrets().len() {
                0 => ProviderCredentialStorageAdmission::MarkerCompatible,
                _ => ProviderCredentialStorageAdmission::PlaintextPresent,
            };
            assert_eq!(row.credential_storage_admission(), expected);
        }
        let sealed = plain
            .seal_credentials(&identity)
            .map_err(ProviderCredentialRejection::into_cause)?;
        assert_eq!(
            sealed.credential_storage_admission(),
            ProviderCredentialStorageAdmission::MarkerCompatible
        );
        assert_eq!(
            AuthProvidersSnapshot {
                providers: Vec::new(),
                active_vault_store_id: ActiveVaultScope::StoreId("store-1".to_owned()),
            }
            .credential_storage_admission(),
            ProviderCredentialStorageAdmission::MarkerCompatible
        );
        Ok(())
    }
}
