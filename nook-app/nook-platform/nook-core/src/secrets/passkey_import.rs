#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Narrow adapter for discoverable, synced ES256 credentials in user-supplied exports.
//! Providers own and wipe their decoded input. Only a validated vault payload escapes.

use super::passkey_authenticator::encoding::CoseEncodedPoint;
use crate::{
    PASSKEY_SECRET_VERSION, PasskeyCredentialKey, PasskeyPrivateKeyPkcs8, PasskeyPublicKeyCose,
    PasskeyRecordField, PasskeySecret, errors::SecretPayloadError,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::{
    SecretKey,
    elliptic_curve::sec1::ToSec1Point,
    pkcs8::{DecodePrivateKey, EncodePrivateKey},
};

pub(crate) enum ImportedEs256Key<'a> {
    Pkcs8(&'a [u8]),
    Coordinates {
        scalar: &'a [u8],
        x: &'a [u8],
        y: &'a [u8],
    },
}

/// Provider fields at the input boundary. IDs use the vault's canonical base64url encoding.
pub(crate) struct PasskeyImport<'a> {
    pub(crate) rp_id: &'a str,
    pub(crate) rp_name: &'a str,
    pub(crate) credential_id: &'a str,
    pub(crate) user_handle: &'a str,
    pub(crate) user_name: &'a str,
    pub(crate) user_display_name: &'a str,
    pub(crate) key: ImportedEs256Key<'a>,
    pub(crate) signature_count: u32,
}

impl TryFrom<ImportedEs256Key<'_>> for PasskeyCredentialKey {
    type Error = SecretPayloadError;

    fn try_from(imported: ImportedEs256Key<'_>) -> Result<Self, Self::Error> {
        let secret = match imported {
            ImportedEs256Key::Pkcs8(der) => {
                SecretKey::from_pkcs8_der(der).map_err(|_| ImportedEs256Key::invalid())?
            }
            ImportedEs256Key::Coordinates { scalar, x, y } => {
                let bytes: &[u8; 32] =
                    scalar.try_into().map_err(|_| ImportedEs256Key::invalid())?;
                let secret =
                    SecretKey::from_bytes(bytes.into()).map_err(|_| ImportedEs256Key::invalid())?;
                let point = secret.public_key().to_sec1_point(false);
                if point.x().is_none_or(|v| v.as_slice() != x)
                    || point.y().is_none_or(|v| v.as_slice() != y)
                {
                    return Err(ImportedEs256Key::invalid());
                }
                secret
            }
        };
        let cose = CoseEncodedPoint(&secret.public_key().to_sec1_point(false))
            .encode()
            .map_err(|_| ImportedEs256Key::invalid())?;
        let pkcs8 = secret
            .to_pkcs8_der()
            .map_err(|_| ImportedEs256Key::invalid())?;
        Ok(Self::Es256 {
            private_key_pkcs8: PasskeyPrivateKeyPkcs8::try_from(
                URL_SAFE_NO_PAD.encode(pkcs8.as_bytes()),
            )?,
            public_key_cose: PasskeyPublicKeyCose::try_from(URL_SAFE_NO_PAD.encode(cose))?,
        })
    }
}

impl ImportedEs256Key<'_> {
    fn invalid() -> SecretPayloadError {
        SecretPayloadError::InvalidPasskey {
            reason: "invalid imported ES256 credential".into(),
        }
    }
}

/// Why the vault refuses an otherwise decoded provider credential.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum PasskeyImportRejection {
    #[error("imported signature counter exhausted")]
    CounterExhausted,
    #[error("invalid imported ES256 credential")]
    InvalidKey,
    #[error("imported passkey has an invalid {0:?}")]
    InvalidRecord(PasskeyRecordField),
}

impl TryFrom<PasskeyImport<'_>> for PasskeySecret {
    type Error = PasskeyImportRejection;

    fn try_from(import: PasskeyImport<'_>) -> Result<Self, Self::Error> {
        if import.signature_count == u32::MAX {
            return Err(PasskeyImportRejection::CounterExhausted);
        }
        let key = PasskeyCredentialKey::try_from(import.key)
            .map_err(|_| PasskeyImportRejection::InvalidKey)?;
        let mut credential = Self {
            version: PASSKEY_SECRET_VERSION,
            rp_id: import.rp_id.to_ascii_lowercase(),
            rp_name: import.rp_name.to_owned(),
            credential_id: import.credential_id.to_owned(),
            user_handle: import.user_handle.to_owned(),
            user_name: import.user_name.to_owned(),
            user_display_name: import.user_display_name.to_owned(),
            key,
            signature_count: import.signature_count.into(),
            discoverable: true,
            backup_eligible: true,
            backup_state: true,
        };
        if let Err(rejection) = credential.check() {
            credential.zeroize_plaintext();
            return Err(PasskeyImportRejection::InvalidRecord(rejection.field));
        }
        Ok(credential)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        PasskeyCredentialDescriptor, PasskeyUserVerification, WebsitePasskeyAssertionRequest,
    };
    use std::slice;

    impl ImportedEs256Key<'_> {
        pub(crate) fn synthetic_pkcs8() -> anyhow::Result<zeroize::Zeroizing<Vec<u8>>> {
            let key = SecretKey::from_slice(&[7; 32])?;
            Ok(zeroize::Zeroizing::new(
                key.to_pkcs8_der()?.as_bytes().to_vec(),
            ))
        }
    }

    impl<'a> From<ImportedEs256Key<'a>> for PasskeyImport<'a> {
        fn from(key: ImportedEs256Key<'a>) -> Self {
            Self {
                rp_id: "Example.com",
                rp_name: "Example",
                credential_id: "AAECAwQFBgcICQoLDA0ODw",
                user_handle: "AQID",
                user_name: "fixture@example.com",
                user_display_name: "Fixture",
                key,
                signature_count: 42,
            }
        }
    }

    #[test]
    fn equivalent_imports_preserve_credential_binding_and_assertion_counter() -> anyhow::Result<()>
    {
        let der = ImportedEs256Key::synthetic_pkcs8()?;
        let point = SecretKey::from_pkcs8_der(&der)?
            .public_key()
            .to_sec1_point(false);
        let coordinates = ImportedEs256Key::Coordinates {
            scalar: &[7; 32],
            x: point.x().ok_or_else(|| anyhow::anyhow!("missing x"))?,
            y: point.y().ok_or_else(|| anyhow::anyhow!("missing y"))?,
        };
        let credential =
            PasskeySecret::try_from(PasskeyImport::from(ImportedEs256Key::Pkcs8(&der)))?;
        assert_eq!(
            credential,
            PasskeySecret::try_from(PasskeyImport::from(coordinates))?
        );
        assert_eq!(credential.rp_id, "example.com");
        assert_eq!(credential.user_handle, "AQID");
        let request = WebsitePasskeyAssertionRequest {
            origin: "https://login.example.com".to_owned(),
            challenge: URL_SAFE_NO_PAD.encode([3; 32]),
            rp_id: "example.com".to_owned(),
            allow_credentials: vec![PasskeyCredentialDescriptor {
                id: "AAECAwQFBgcICQoLDA0ODw".to_owned(),
            }],
            user_verification: PasskeyUserVerification::Required,
        };
        let signed = request.prepare(slice::from_ref(&credential))?.sign()?;
        assert_eq!(u32::from(signed.updated_credential.signature_count), 43);
        Ok(())
    }

    #[test]
    fn malformed_keys_and_mismatched_coordinates_fail_closed() {
        for key in [
            ImportedEs256Key::Pkcs8(b"invalid key material"),
            ImportedEs256Key::Coordinates {
                scalar: &[7; 32],
                x: &[0; 32],
                y: &[0; 32],
            },
            ImportedEs256Key::Coordinates {
                scalar: &[0; 32],
                x: &[0; 32],
                y: &[0; 32],
            },
            ImportedEs256Key::Coordinates {
                scalar: &[7; 31],
                x: &[0; 32],
                y: &[0; 32],
            },
        ] {
            assert_eq!(
                PasskeySecret::try_from(PasskeyImport::from(key)).err(),
                Some(PasskeyImportRejection::InvalidKey)
            );
        }
    }

    #[test]
    fn imported_passkeys_require_usable_metadata_and_counter() -> anyhow::Result<()> {
        let der = ImportedEs256Key::synthetic_pkcs8()?;
        let fixture = || PasskeyImport::from(ImportedEs256Key::Pkcs8(&der));
        for (record, rejection) in [
            (
                PasskeyImport {
                    rp_id: "https://example.com",
                    ..fixture()
                },
                PasskeyImportRejection::InvalidRecord(PasskeyRecordField::RpId),
            ),
            (
                PasskeyImport {
                    user_handle: "",
                    ..fixture()
                },
                PasskeyImportRejection::InvalidRecord(PasskeyRecordField::UserHandle),
            ),
            (
                PasskeyImport {
                    credential_id: "AQID",
                    ..fixture()
                },
                PasskeyImportRejection::InvalidRecord(PasskeyRecordField::CredentialId),
            ),
            (
                PasskeyImport {
                    user_display_name: "",
                    ..fixture()
                },
                PasskeyImportRejection::InvalidRecord(PasskeyRecordField::UserDisplayName),
            ),
            (
                PasskeyImport {
                    signature_count: u32::MAX,
                    ..fixture()
                },
                PasskeyImportRejection::CounterExhausted,
            ),
        ] {
            assert_eq!(PasskeySecret::try_from(record).err(), Some(rejection));
        }
        Ok(())
    }
}
