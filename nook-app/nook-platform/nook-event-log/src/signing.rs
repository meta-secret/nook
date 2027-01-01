//! Ed25519 signing identity for vault events (separate from age PQ encryption keys).

use crate::canonical::Ed25519Signature;
use crate::{CanonicalEventBodyBytes, EventError, EventResult, VaultEvent, VaultEventBody};
use ed25519_dalek::{SigningKey, VerifyingKey};
use nook_auth2::{AuthKeyId, DeviceSigningPublicKeyV1, SigningSeedHex};
use sha2::{Digest, Sha256};
use std::fmt;
use zeroize::Zeroizing;

const SIGNING_SEED_LEN: usize = 32;

/// In-memory device signer. Dalek zeroizes the private key when it is dropped.
#[derive(Clone)]
pub struct SigningIdentity {
    signing_key: SigningKey,
}

impl fmt::Debug for SigningIdentity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SigningIdentity([REDACTED])")
    }
}

impl From<&SigningIdentity> for DeviceSigningPublicKeyV1 {
    fn from(identity: &SigningIdentity) -> Self {
        Self::from(&identity.signing_key)
    }
}

impl TryFrom<&SigningSeedHex> for SigningIdentity {
    type Error = EventError;

    fn try_from(seed: &SigningSeedHex) -> EventResult<Self> {
        Ok(Self {
            signing_key: SigningKey::try_from(seed)?,
        })
    }
}

impl TryFrom<&str> for SigningIdentity {
    type Error = EventError;

    fn try_from(raw: &str) -> EventResult<Self> {
        Self::try_from(&SigningSeedHex::parse(raw)?)
    }
}

impl SigningIdentity {
    pub fn generate() -> EventResult<(Self, SigningSeedHex)> {
        let mut bytes = Zeroizing::new([0_u8; SIGNING_SEED_LEN]);
        getrandom::fill(bytes.as_mut_slice())
            .map_err(|error| EventError::SigningSeedGeneration(error.to_string()))?;
        let seed = SigningSeedHex::try_from(hex::encode(bytes.as_slice()))?;
        let signing_key = SigningKey::from_bytes(&bytes);
        Ok((Self { signing_key }, seed))
    }

    /// Sign a prepared body only for this identity's own actor and public key.
    pub fn sign_event(&self, body: VaultEventBody) -> EventResult<VaultEvent> {
        if body.actor_signing_public_key != DeviceSigningPublicKeyV1::from(self)
            || body.actor_id != self.actor_id()?
        {
            return Err(EventError::ActorSigningPublicKeyInvalid);
        }
        VaultEvent::sign(body, &self.signing_key)
    }

    #[must_use]
    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing_key.verifying_key()
    }

    #[must_use]
    pub fn signing_key(&self) -> &SigningKey {
        &self.signing_key
    }

    pub fn actor_id_for_verifying_key(verifying_key: &VerifyingKey) -> EventResult<AuthKeyId> {
        let digest = hex::encode(Sha256::digest(verifying_key.as_bytes()));
        AuthKeyId::from_digest_hex(&digest).map_err(Into::into)
    }

    pub fn verifying_key_from_public_key_hex(raw: &str) -> EventResult<VerifyingKey> {
        let bytes = hex::decode(raw.trim()).map_err(EventError::from)?;
        let array: [u8; 32] = bytes
            .try_into()
            .map_err(|_| EventError::ActorSigningPublicKeyWrongLength)?;
        VerifyingKey::from_bytes(&array).map_err(|_| EventError::ActorSigningPublicKeyInvalid)
    }

    pub fn actor_id_for_public_key_hex(raw: &str) -> EventResult<AuthKeyId> {
        Self::actor_id_for_verifying_key(&Self::verifying_key_from_public_key_hex(raw)?)
    }

    /// `key_{sha256_hex}` actor id derived from the Ed25519 public key.
    pub fn actor_id(&self) -> EventResult<AuthKeyId> {
        Self::actor_id_for_verifying_key(&self.verifying_key())
    }

    #[must_use]
    pub fn sign_bytes(&self, body_bytes: &CanonicalEventBodyBytes) -> Ed25519Signature {
        Ed25519Signature::sign(body_bytes, &self.signing_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signer_redacts_diagnostics_and_owns_a_zeroizing_key() -> anyhow::Result<()> {
        let (identity, _) = SigningIdentity::generate()?;
        let _key: &dyn zeroize::ZeroizeOnDrop = identity.signing_key();
        assert_eq!(format!("{identity:?}"), "SigningIdentity([REDACTED])");
        let invalid = "private-input-marker";
        let Err(error) = SigningIdentity::try_from(invalid) else {
            anyhow::bail!("malformed seed was accepted");
        };
        assert!(!error.to_string().contains(invalid));
        assert!(!format!("{error:?}").contains(invalid));
        Ok(())
    }

    #[test]
    fn signing_identity_roundtrip() -> EventResult<()> {
        let (identity, seed) = SigningIdentity::generate()?;
        let restored = SigningIdentity::try_from(&seed)?;
        assert_eq!(
            DeviceSigningPublicKeyV1::from(&identity),
            DeviceSigningPublicKeyV1::try_from(&seed)?
        );
        assert_eq!(identity.actor_id()?, restored.actor_id()?);
        let body = b"event-body".to_vec().into();
        let sig = identity.sign_bytes(&body);
        sig.verify(&body, &restored.verifying_key())?;
        Ok(())
    }
}
