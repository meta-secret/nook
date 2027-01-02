//! Shared Ed25519 primitives for Sentinel ceremony protocols.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::{
    DeviceSigningPublicKeyV1, MultiDeviceError, MultiDeviceResult, SentinelSignatureError,
};
use ed25519_dalek::{Signature, SigningKey, Verifier, VerifyingKey};

impl From<&SigningKey> for DeviceSigningPublicKeyV1 {
    fn from(signing_key: &SigningKey) -> Self {
        Self::Ed25519Hex(hex::encode(signing_key.verifying_key().to_bytes()))
    }
}

impl DeviceSigningPublicKeyV1 {
    pub(super) fn verify_signature(
        &self,
        signature: &str,
        bytes: &[u8],
        invalid: fn(SentinelSignatureError) -> MultiDeviceError,
    ) -> MultiDeviceResult<()> {
        // Report the affected field without echoing a rejected hex digit.
        let mut public = [0_u8; 32];
        hex::decode_to_slice(self.as_str(), &mut public)
            .map_err(|error| invalid(SentinelSignatureError::PublicKeyEncoding(error.into())))?;
        let mut signature_bytes = [0_u8; 64];
        hex::decode_to_slice(signature, &mut signature_bytes)
            .map_err(|error| invalid(SentinelSignatureError::SignatureEncoding(error.into())))?;
        let verifying_key = VerifyingKey::from_bytes(&public)
            .map_err(|error| invalid(SentinelSignatureError::PublicKey(error)))?;
        verifying_key
            .verify(bytes, &Signature::from_bytes(&signature_bytes))
            .map_err(|error| invalid(SentinelSignatureError::Verification(error)))
    }
}

#[cfg(test)]
mod tests {
    use super::{MultiDeviceError, SentinelSignatureError, SigningKey};
    use crate::DeviceSigningPublicKey;
    use ed25519_dalek::Signer;
    use std::{error::Error, mem};

    struct SignedFixture {
        public_key: DeviceSigningPublicKey,
        signature: String,
    }

    impl SignedFixture {
        fn new() -> Self {
            let signing_key = SigningKey::from_bytes(&[7; 32]);
            Self {
                public_key: DeviceSigningPublicKey::from(&signing_key),
                signature: hex::encode(signing_key.sign(b"sentinel ceremony").to_bytes()),
            }
        }
    }

    #[test]
    fn derived_public_key_verifies_original_bytes_with_lowercase_hex() -> anyhow::Result<()> {
        let fixture = SignedFixture::new();
        let expected = SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes();
        assert_eq!(fixture.public_key.as_str(), hex::encode(expected));
        fixture.public_key.verify_signature(
            &fixture.signature,
            b"sentinel ceremony",
            MultiDeviceError::InvalidSentinelGenesisSignature,
        )?;
        Ok(())
    }

    #[test]
    fn invalid_signatures_retain_the_verifier_failure() -> anyhow::Result<()> {
        let fixture = SignedFixture::new();
        let Err(error) = fixture.public_key.verify_signature(
            &fixture.signature,
            b"changed",
            MultiDeviceError::InvalidSentinelGenesisSignature,
        ) else {
            anyhow::bail!("accepted a signature for different bytes");
        };
        assert!(
            error
                .source()
                .and_then(Error::source)
                .is_some_and(<dyn Error>::is::<ed25519_dalek::SignatureError>)
        );
        Ok(())
    }

    #[test]
    fn invalid_inputs_preserve_caller_selected_protocol_errors() -> anyhow::Result<()> {
        let fixture = SignedFixture::new();
        let wrong_key = DeviceSigningPublicKey::from(&SigningKey::from_bytes(&[8; 32]));
        let malformed_key = DeviceSigningPublicKey::Ed25519Hex("not hex".to_owned());
        let short_key = DeviceSigningPublicKey::Ed25519Hex("00".repeat(31));
        let long_key = DeviceSigningPublicKey::Ed25519Hex("00".repeat(33));
        let short_signature = "00".repeat(63);
        let long_signature = "00".repeat(65);
        let invalid_signature = "00".repeat(64);
        let cases = [
            (
                &fixture.public_key,
                fixture.signature.as_str(),
                b"tampered ceremony".as_slice(),
            ),
            (
                &wrong_key,
                fixture.signature.as_str(),
                b"sentinel ceremony".as_slice(),
            ),
            (
                &malformed_key,
                fixture.signature.as_str(),
                b"sentinel ceremony".as_slice(),
            ),
            (
                &short_key,
                fixture.signature.as_str(),
                b"sentinel ceremony".as_slice(),
            ),
            (
                &long_key,
                fixture.signature.as_str(),
                b"sentinel ceremony".as_slice(),
            ),
            (
                &DeviceSigningPublicKey::Unavailable,
                fixture.signature.as_str(),
                b"sentinel ceremony".as_slice(),
            ),
            (
                &fixture.public_key,
                "not hex",
                b"sentinel ceremony".as_slice(),
            ),
            (
                &fixture.public_key,
                short_signature.as_str(),
                b"sentinel ceremony".as_slice(),
            ),
            (
                &fixture.public_key,
                long_signature.as_str(),
                b"sentinel ceremony".as_slice(),
            ),
            (
                &fixture.public_key,
                invalid_signature.as_str(),
                b"sentinel ceremony".as_slice(),
            ),
        ];
        let errors: [fn(SentinelSignatureError) -> MultiDeviceError; 2] = [
            MultiDeviceError::InvalidSentinelGenesisSignature,
            MultiDeviceError::InvalidSentinelUnlockSignature,
        ];
        for invalid in errors {
            for (key, signature, bytes) in cases {
                match key.verify_signature(signature, bytes, invalid) {
                    Err(error) => {
                        let expected = invalid(SentinelSignatureError::Issuer);
                        assert_eq!(mem::discriminant(&error), mem::discriminant(&expected));
                        assert_eq!(error.to_string(), expected.to_string());
                    }
                    Ok(()) => anyhow::bail!("invalid signature input was accepted"),
                }
            }
        }
        Ok(())
    }
}
