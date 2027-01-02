//! Device-key sealing of the sync-provider credentials inside a persisted
//! snapshot: each row's GitHub token, OAuth access or web-auth token, or S3
//! secret access key, as [`crate::StoredProvider::secrets`] names them.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::{
    ActiveVaultScope, AgeArmoredCiphertext, AppKey, AuthProvidersSnapshot, DevicePublicKey,
    ProviderRows, ProviderSecretText, Sha256Hex,
    errors::{MultiDeviceError, MultiDeviceResult, ValidationError},
};
use std::fmt;
use zeroize::Zeroizing;

mod storage_admission;
pub use storage_admission::{AdmittedProviderRow, ProviderCredentialAdmissionError};

/// Marker used in malformed-input fixtures. It never establishes admission.
pub const AGE_ARMOR_MARKER: &str = "BEGIN AGE ENCRYPTED FILE";

/// A rejected transition returns its original, untouched snapshot.
#[derive(thiserror::Error)]
#[error("{cause}")]
pub struct ProviderCredentialRejection {
    pub snapshot: AuthProvidersSnapshot,
    #[source]
    pub cause: MultiDeviceError,
}

impl fmt::Debug for ProviderCredentialRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderCredentialRejection")
            .field("cause", &self.cause)
            .finish_non_exhaustive()
    }
}

impl From<ProviderCredentialRejection> for MultiDeviceError {
    /// Discard an admitted snapshot at a failed I/O boundary. Dropping it
    /// wipes its credentials.
    fn from(rejection: ProviderCredentialRejection) -> Self {
        rejection.cause
    }
}

/// Structurally checked age envelopes. A locked import cannot verify the recipient.
///
/// ```compile_fail,E0308
/// use nook_core::{OpenedCredentials, RecipientEnvelopes};
/// let publish = |stored: RecipientEnvelopes, opened: &OpenedCredentials| {
///     stored.replace_keyring_providers(opened)
/// };
/// ```
#[derive(serde::Serialize)]
#[serde(transparent)]
pub struct RecipientEnvelopes {
    snapshot: AuthProvidersSnapshot,
}

/// Pairing binds the checked envelopes to the authenticating device. Only
/// the encrypted snapshot belongs to the persisted candidate format.
#[derive(serde::Serialize)]
#[serde(transparent)]
pub struct AuthenticatedRecipient {
    envelopes: RecipientEnvelopes,
    #[serde(skip)]
    public_key: DevicePublicKey,
}

/// Decrypted, validated credentials for use in the unlocked session.
pub struct OpenedCredentials {
    snapshot: AuthProvidersSnapshot,
}

impl<'a> From<&'a RecipientEnvelopes> for &'a AuthProvidersSnapshot {
    fn from(credentials: &'a RecipientEnvelopes) -> Self {
        &credentials.snapshot
    }
}

impl<'a> From<&'a AuthenticatedRecipient> for &'a ActiveVaultScope {
    fn from(recipient: &'a AuthenticatedRecipient) -> Self {
        &recipient.envelopes.snapshot.active_vault_store_id
    }
}

impl<'a> From<&'a AuthenticatedRecipient> for ProviderRows<'a> {
    fn from(recipient: &'a AuthenticatedRecipient) -> Self {
        Self {
            providers: &recipient.envelopes.snapshot.providers,
        }
    }
}

impl From<OpenedCredentials> for AuthProvidersSnapshot {
    fn from(credentials: OpenedCredentials) -> Self {
        credentials.snapshot
    }
}

impl From<RecipientEnvelopes> for AuthProvidersSnapshot {
    /// Hand off the existing wire object. Crossing the wire loses admission.
    fn from(credentials: RecipientEnvelopes) -> Self {
        credentials.snapshot
    }
}

impl RecipientEnvelopes {
    /// Authenticate one field at a time without retaining decrypted credentials.
    pub fn authenticate_for(self, identity: &AppKey) -> MultiDeviceResult<AuthenticatedRecipient> {
        self.snapshot.verify_recipient(identity)?;
        Ok(AuthenticatedRecipient {
            envelopes: self,
            public_key: identity.public_key(),
        })
    }
}

impl AuthenticatedRecipient {
    /// Pairing rechecks the current manager and every envelope at effect time.
    pub fn reauthenticate_for(
        &self,
        identity: &AppKey,
    ) -> MultiDeviceResult<&AuthProvidersSnapshot> {
        match identity.public_key() {
            public_key if public_key == self.public_key => {
                self.envelopes.snapshot.verify_recipient(identity)?;
                Ok(&self.envelopes.snapshot)
            }
            _ => Err(ValidationError::DevicePublicKeyInvalid.into()),
        }
    }
}

/// A malformed or passphrase-protected credential is unsealed for provider storage.
pub(crate) enum ProviderCredentialEncoding<'a> {
    Unsealed {
        secret: &'a ProviderSecretText,
        cause: ValidationError,
    },
    RecipientEnvelope(AgeArmoredCiphertext),
}

impl<'a> From<&'a ProviderSecretText> for ProviderCredentialEncoding<'a> {
    fn from(secret: &'a ProviderSecretText) -> Self {
        match AgeArmoredCiphertext::try_from(secret) {
            Ok(envelope) => Self::RecipientEnvelope(envelope),
            Err(cause) => Self::Unsealed { secret, cause },
        }
    }
}

impl ProviderCredentialEncoding<'_> {
    fn seal_for(self, key: &DevicePublicKey) -> MultiDeviceResult<ProviderSecretText> {
        let envelope = match self {
            Self::Unsealed { secret, .. } => secret.seal_for(key)?,
            Self::RecipientEnvelope(envelope) => envelope,
        };
        Ok(ProviderSecretText::try_from(envelope)?)
    }

    fn open_for(self, identity: &AppKey) -> MultiDeviceResult<ProviderSecretText> {
        match self {
            Self::Unsealed { cause, .. } => {
                Err(MultiDeviceError::UnsealedProviderCredential(cause))
            }
            Self::RecipientEnvelope(envelope) => Ok(ProviderSecretText::try_from(
                identity.open_utf8(&envelope)?,
            )?),
        }
    }
}

impl AuthProvidersSnapshot {
    /// Project for storage without duplicating any caller-owned plaintext.
    pub fn sealed_credentials_projection(
        &self,
        key: &DevicePublicKey,
    ) -> MultiDeviceResult<RecipientEnvelopes> {
        let snapshot = self
            .project_credentials(|secret| ProviderCredentialEncoding::from(secret).seal_for(key))?;
        Ok(RecipientEnvelopes { snapshot })
    }

    pub fn seal_credentials_for(
        self,
        key: &DevicePublicKey,
    ) -> Result<RecipientEnvelopes, ProviderCredentialRejection> {
        self.sealed_credentials_projection(key)
            .map_err(|cause| ProviderCredentialRejection {
                snapshot: self,
                cause,
            })
    }

    /// Check and open in row order so the first bad credential determines the
    /// failure. Partial plaintext projections drop before returning the input.
    pub fn open_credentials(
        self,
        identity: &AppKey,
    ) -> Result<OpenedCredentials, ProviderCredentialRejection> {
        let snapshot = self
            .project_credentials(|secret| {
                ProviderCredentialEncoding::from(secret).open_for(identity)
            })
            .map_err(|cause| ProviderCredentialRejection {
                snapshot: self,
                cause,
            })?;
        Ok(OpenedCredentials { snapshot })
    }

    fn project_credentials(
        &self,
        mut project: impl FnMut(&ProviderSecretText) -> MultiDeviceResult<ProviderSecretText>,
    ) -> MultiDeviceResult<Self> {
        let providers = self
            .providers
            .iter()
            .map(|row| row.transition_secrets(&mut project))
            .collect::<MultiDeviceResult<_>>()?;
        Ok(Self {
            providers,
            active_vault_store_id: self.active_vault_store_id.clone(),
        })
    }

    fn verify_recipient(&self, identity: &AppKey) -> MultiDeviceResult<()> {
        for provider in &self.providers {
            for secret in provider.provider.secrets() {
                identity.open_utf8(&AgeArmoredCiphertext::try_from(secret)?)?;
            }
        }
        Ok(())
    }

    /// Hash the canonical typed provider snapshot, including encrypted fields.
    pub fn companion_pairing_manifest_digest(&self) -> serde_json::Result<Sha256Hex> {
        let mut bytes = Zeroizing::new(Vec::new());
        serde_json::to_writer(&mut *bytes, self)?;
        Ok(Sha256Hex::from_bytes(&bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::RecipientEnvelopes;
    use crate::errors::{MultiDeviceError, ValidationError};
    use crate::{
        AGE_ARMOR_MARKER, ActiveVaultScope, AgeArmoredCiphertext, AppKey, AuthProvidersSnapshot,
        ProviderKind, ProviderSecretText, S3AccessKey, S3Connection, StorageProvider,
        StoredProvider,
    };
    use std::error::Error;

    impl AuthProvidersSnapshot {
        /// One row of each credential-bearing provider, including an S3 spare.
        pub(super) fn credential_fixture() -> anyhow::Result<Self> {
            let mut s3 = S3Connection::fixture()?;
            s3.spare_keys.push(S3AccessKey {
                access_key_id: "spare".to_owned(),
                secret_access_key: ProviderSecretText::try_from("private-spare".to_owned())?,
            });
            Ok(Self {
                providers: vec![
                    StorageProvider::fixture("github", StoredProvider::github_fixture()?),
                    StorageProvider::fixture("drive", StoredProvider::google_drive_fixture()?),
                    StorageProvider::fixture("icloud", StoredProvider::icloud_fixture()?),
                    StorageProvider::fixture("local", StoredProvider::Local {}),
                    StorageProvider::fixture("s3", StoredProvider::S3(s3)),
                ],
                active_vault_store_id: ActiveVaultScope::Unselected,
            })
        }

        pub(super) fn with_spare_secret(
            mut self,
            secret: ProviderSecretText,
        ) -> anyhow::Result<Self> {
            let Some(StorageProvider {
                provider: StoredProvider::S3(connection),
                ..
            }) = self.providers.last_mut()
            else {
                anyhow::bail!("expected S3 row");
            };
            let [spare] = connection.spare_keys.as_mut_slice() else {
                anyhow::bail!("expected one spare");
            };
            spare.secret_access_key = secret;
            Ok(self)
        }
    }

    #[test]
    fn every_credential_seals_and_opens_back_to_its_text() -> anyhow::Result<()> {
        let identity = AppKey::generate();
        let plain = AuthProvidersSnapshot::credential_fixture()?;
        let sealed = plain.sealed_credentials_projection(&identity.public_key())?;
        let encrypted: &AuthProvidersSnapshot = (&sealed).into();
        let secrets = encrypted
            .providers
            .iter()
            .flat_map(|row| row.provider.secrets());
        assert_eq!(secrets.count(), 5);
        for (sealed_row, plain_row) in encrypted.providers.iter().zip(&plain.providers) {
            assert_eq!(
                ProviderKind::from(sealed_row),
                ProviderKind::from(plain_row)
            );
            assert_eq!(sealed_row.label, plain_row.label);
            for credential in sealed_row.provider.secrets() {
                AgeArmoredCiphertext::try_from(credential)?;
            }
        }
        let resealed = encrypted.sealed_credentials_projection(&identity.public_key())?;
        assert_eq!(
            <&AuthProvidersSnapshot>::from(&resealed),
            encrypted,
            "preserve existing ciphertext"
        );
        let opened = AuthProvidersSnapshot::from(sealed)
            .open_credentials(&identity)
            .map_err(MultiDeviceError::from)?;
        assert_eq!(AuthProvidersSnapshot::from(opened), plain);
        Ok(())
    }

    #[test]
    fn opening_refuses_plaintext_and_another_devices_armor_whole() -> anyhow::Result<()> {
        let identity = AppKey::generate();
        let other = AppKey::generate();
        let plain = AuthProvidersSnapshot::credential_fixture()?;
        let Err(rejected) = plain.open_credentials(&identity) else {
            anyhow::bail!("plaintext never opens");
        };
        let Some(cause) = rejected.source() else {
            anyhow::bail!("missing credential rejection cause");
        };
        assert!(cause.is::<MultiDeviceError>());
        assert!(matches!(
            cause
                .source()
                .and_then(|error| error.downcast_ref::<ValidationError>()),
            Some(ValidationError::AgeArmoredInvalid)
        ));
        assert!(!format!("{rejected:?}").contains("private-spare"));
        assert!(matches!(
            rejected.cause,
            MultiDeviceError::UnsealedProviderCredential(ValidationError::AgeArmoredInvalid)
        ));
        assert_eq!(
            rejected.snapshot,
            AuthProvidersSnapshot::credential_fixture()?
        );
        let sealed: AuthProvidersSnapshot = rejected
            .snapshot
            .seal_credentials_for(&other.public_key())
            .map_err(MultiDeviceError::from)?
            .into();
        let damaged =
            sealed.with_spare_secret(ProviderSecretText::try_from(AGE_ARMOR_MARKER.to_owned())?)?;
        // The first row fails authentication before the malformed spare is reached.
        let Err(wrong_recipient) = damaged.clone().open_credentials(&identity) else {
            anyhow::bail!("another app must not open these credentials");
        };
        assert!(matches!(wrong_recipient.cause, MultiDeviceError::Age(_)));
        assert_eq!(wrong_recipient.snapshot, damaged);
        let Err(rejected) = damaged.clone().open_credentials(&other) else {
            anyhow::bail!("damaged spare never opens");
        };
        assert!(matches!(
            rejected.cause,
            MultiDeviceError::UnsealedProviderCredential(ValidationError::AgeArmoredInvalid)
        ));
        assert_eq!(rejected.snapshot, damaged);
        Ok(())
    }

    #[test]
    fn pairing_authenticates_every_credential_for_its_recipient() -> anyhow::Result<()> {
        let recipient = AppKey::generate();
        let other = AppKey::generate();
        let sealed = AuthProvidersSnapshot::credential_fixture()?
            .seal_credentials_for(&recipient.public_key())
            .map_err(MultiDeviceError::from)?;
        let encrypted: &AuthProvidersSnapshot = (&sealed).into();
        let digest = encrypted.companion_pairing_manifest_digest()?;
        let mut changed = encrypted.clone();
        let authenticated = sealed.authenticate_for(&recipient)?;
        // Activation persists the original encrypted snapshot, without the
        // in-memory recipient binding or an extra wrapper.
        let persisted: AuthProvidersSnapshot =
            serde_json::from_slice(&serde_json::to_vec(&authenticated)?)?;
        assert_eq!(persisted, changed);
        assert_eq!(
            authenticated
                .reauthenticate_for(&recipient)?
                .companion_pairing_manifest_digest()?,
            digest
        );
        assert!(authenticated.reauthenticate_for(&other).is_err());
        let Some(row) = changed.providers.first_mut() else {
            anyhow::bail!("expected a provider");
        };
        row.label = "Substituted".to_owned();
        assert_ne!(changed.companion_pairing_manifest_digest()?, digest);
        let wrong_spare = ProviderSecretText::try_from(other.seal_utf8("wrong-spare")?)?;
        let mixed = changed.with_spare_secret(wrong_spare)?;
        let admitted = RecipientEnvelopes::try_from(mixed.clone())?;
        assert!(admitted.authenticate_for(&recipient).is_err());
        let Err(rejected) = mixed.clone().open_credentials(&recipient) else {
            anyhow::bail!("a spare for another app must block the entire load");
        };
        assert_eq!(rejected.snapshot, mixed);
        Ok(())
    }

    #[test]
    fn an_authenticated_but_blank_spare_cannot_open_as_a_credential() -> anyhow::Result<()> {
        let recipient = AppKey::generate();
        let sealed = AuthProvidersSnapshot::credential_fixture()?
            .sealed_credentials_projection(&recipient.public_key())?;
        let blank = ProviderSecretText::try_from(recipient.seal_utf8("  ")?)?;
        let encrypted = AuthProvidersSnapshot::from(sealed).with_spare_secret(blank)?;
        let authenticated =
            RecipientEnvelopes::try_from(encrypted.clone())?.authenticate_for(&recipient)?;
        let Err(rejected) = encrypted.open_credentials(&recipient) else {
            anyhow::bail!("a valid envelope can still contain an invalid credential");
        };
        assert!(matches!(
            rejected.cause,
            MultiDeviceError::Validation(ValidationError::ProviderSecretRequired)
        ));
        assert_eq!(
            &rejected.snapshot,
            authenticated.reauthenticate_for(&recipient)?
        );
        Ok(())
    }
}
