//! Event admission keeps the fingerprints paired with the exact document being sealed.

#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use super::{
    AddressedEdit, AddressedReplacement, EncryptedSecretSession, ReplacementIds,
    ReviewedAuthenticatorPayload,
};
use crate::errors::{SecretPayloadResult, ValidationResult, VaultResult};
use crate::vault_wire::{AdmittedSecretPayload, DecodedSecretPayload};
use crate::{
    AgeArmoredCiphertext, EncryptedSecretPayload, IdentityFingerprint, SecretId, SecretPayloadYaml,
    SecretType, SecretValue, SymmetricKey, ValidationError, VaultCrypto, VaultMetaState,
    VaultOperation, VersionFingerprint,
};
use nook_auth2::SecretMutationId;
use zeroize::Zeroizing;

struct SecretFingerprints {
    identity: IdentityFingerprint,
    version: VersionFingerprint,
}

impl SecretValue {
    fn fingerprint_pair(self, key: &SymmetricKey) -> ValidationResult<SecretFingerprints> {
        let value = Zeroizing::new(self);
        Ok(SecretFingerprints {
            identity: value.identity_fingerprint(key)?,
            version: value.fingerprint(key)?,
        })
    }
}

pub struct SecretAdditionInput {
    pub id: SecretMutationId,
    pub secret_type: SecretType,
    pub data: SecretPayloadYaml,
}

/// A creation request with an admitted user ID and a nonempty document.
pub struct AdmittedSecretAddition {
    id: SecretId,
    secret_type: SecretType,
    data: SecretPayloadYaml,
}

impl TryFrom<SecretAdditionInput> for AdmittedSecretAddition {
    type Error = ValidationError;

    fn try_from(input: SecretAdditionInput) -> ValidationResult<Self> {
        let id = SecretId::try_from(input.id)?;
        input.data.require_content()?;
        Ok(Self {
            id,
            secret_type: input.secret_type,
            data: input.data,
        })
    }
}

impl AdmittedSecretAddition {
    pub fn fingerprint(
        &self,
        key: &SymmetricKey,
    ) -> SecretPayloadResult<FingerprintedSecretAddition<'_>> {
        let DecodedSecretPayload { original, value } = self.data.decode_as(self.secret_type)?;
        Ok(FingerprintedSecretAddition {
            id: &self.id,
            secret_type: SecretType::from(&value),
            original,
            fingerprints: value.fingerprint_pair(key)?,
        })
    }
}

pub struct FingerprintedSecretAddition<'a> {
    id: &'a SecretId,
    secret_type: SecretType,
    original: AdmittedSecretPayload<'a>,
    fingerprints: SecretFingerprints,
}

impl FingerprintedSecretAddition<'_> {
    pub fn seal(self, crypto: &VaultCrypto) -> VaultResult<EncryptedSecretPayload> {
        let ciphertext = self.original.seal(crypto)?;
        Ok(EncryptedSecretPayload {
            id: self.id.clone(),
            secret_type: self.secret_type,
            ciphertext: ciphertext.into(),
            identity_fingerprint: self.fingerprints.identity.into(),
            fingerprint: self.fingerprints.version.into(),
        })
    }
}

pub enum SecretReplacementContent {
    Ordinary {
        old_id: SecretMutationId,
        secret_type: SecretType,
        data: SecretPayloadYaml,
    },
    ReviewedAuthenticator(ReviewedAuthenticatorPayload),
}

pub struct SecretReplacementInput {
    pub new_id: SecretMutationId,
    pub content: SecretReplacementContent,
}

impl SecretReplacementInput {
    /// The document remains private throughout event preparation, including reviewed edits.
    pub fn fingerprint(
        self,
        key: &SymmetricKey,
    ) -> SecretPayloadResult<FingerprintedSecretReplacement> {
        let value = match &self.content {
            SecretReplacementContent::Ordinary {
                secret_type, data, ..
            } => SecretValue::from_yaml(*secret_type, data)?,
            SecretReplacementContent::ReviewedAuthenticator(change) => {
                SecretValue::from_yaml(SecretType::Authenticator, &change.data)?
            }
        };
        Ok(FingerprintedSecretReplacement {
            input: self,
            fingerprints: value.fingerprint_pair(key)?,
        })
    }
}

impl TryFrom<SecretReplacementInput> for AddressedReplacement {
    type Error = ValidationError;

    fn try_from(input: SecretReplacementInput) -> ValidationResult<Self> {
        // Preserve the event boundary's destination-first error order.
        let destination = SecretId::try_from(input.new_id)?;
        match input.content {
            SecretReplacementContent::Ordinary {
                old_id,
                secret_type,
                data,
            } => Ok(Self {
                ids: ReplacementIds {
                    source: SecretId::try_from(old_id)?,
                    destination,
                },
                edit: AddressedEdit::Ordinary { secret_type, data },
            }),
            SecretReplacementContent::ReviewedAuthenticator(change) => Ok(Self {
                ids: ReplacementIds {
                    source: change.source.id.clone(),
                    destination,
                },
                edit: AddressedEdit::Reviewed(change),
            }),
        }
    }
}

pub struct FingerprintedSecretReplacement {
    input: SecretReplacementInput,
    fingerprints: SecretFingerprints,
}

pub struct ReplacementProjection<'a> {
    pub live: &'a VaultMetaState,
    pub crypto: &'a VaultCrypto,
}

impl FingerprintedSecretReplacement {
    /// Read only the affected rows. Admission or durable append may still lose a race to another tab.
    pub fn stage(self, projection: &ReplacementProjection<'_>) -> VaultResult<VaultOperation> {
        let input = AddressedReplacement::try_from(self.input)?;
        let mut staged = VaultMetaState::default();
        for id in [&input.ids.source, &input.ids.destination] {
            if let Some(row) = projection.live.secrets.get(id) {
                staged.secrets.insert(id.clone(), row.clone());
            }
        }
        let prepared = EncryptedSecretSession {
            state: &mut staged,
            crypto: projection.crypto,
        }
        .prepare_replacement(input)?;
        let ciphertext = AgeArmoredCiphertext::try_from(&prepared.encrypted)?;
        Ok(VaultOperation::SecretReplaced {
            old_id: prepared.slot.ids.source,
            new_secret: EncryptedSecretPayload {
                id: prepared.slot.ids.destination,
                secret_type: prepared.kind,
                ciphertext: ciphertext.into(),
                identity_fingerprint: self.fingerprints.identity.into(),
                fingerprint: self.fingerprints.version.into(),
            },
        })
    }
}
