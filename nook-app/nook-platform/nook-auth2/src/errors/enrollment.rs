//! Enrollment-code envelope and crypto errors.

use super::{JsonInputError, PayloadWriteError, ProtectionFieldError, ValidationError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EnrollmentParameterError {
    #[error("Unsupported enrollment key derivation algorithm.")]
    Kdf(#[source] strum::ParseError),
    #[error("Unsupported enrollment cipher.")]
    Cipher(#[source] strum::ParseError),
    #[error("Unsupported enrollment work factor.")]
    WorkFactor,
}

#[derive(Debug, Error)]
pub enum EnrollmentCodeError {
    #[error("The enrollment code does not match the requested entry.")]
    Invalid,
    #[error("The enrollment code is empty.")]
    Empty,
    #[error("Invalid enrollment code encoding.")]
    Encoding(#[source] ProtectionFieldError),
    #[error("Invalid enrollment code JSON.")]
    Json(#[source] JsonInputError),
    #[error("Invalid enrollment initialization vector length.")]
    IvLength,
}

#[derive(Debug, Error)]
pub enum EnrollmentDecryptionError {
    #[error("Invalid enrollment payload.")]
    Payload,
    #[error("Failed to decode the enrollment payload.")]
    Decode(#[source] JsonInputError),
    #[error("Invalid enrollment keyring.")]
    Keyring(#[source] EnrollmentField),
    #[error("Enrollment encryption failed.")]
    Encrypt(#[source] aes_gcm::Error),
    #[error("Enrollment authentication failed.")]
    Decrypt(#[source] aes_gcm::Error),
}

#[derive(Debug, Error)]
pub enum SharedGrantError {
    #[error("Invalid shared provider grant.")]
    Invalid,
    #[error("Invalid shared provider account.")]
    Account(#[source] ValidationError),
}

pub type EnrollmentResult<T> = Result<T, EnrollmentError>;

/// Drive invitations keep their fixed public diagnostic even on a platform failure.
#[derive(Debug, Error)]
pub enum EnrollmentRandomError {
    #[error("{0}")]
    Bytes(#[source] getrandom::Error),

    #[error("Drive invite")]
    DriveInvite(#[source] getrandom::Error),
}

/// Stable enrollment diagnostics distinguish the stored identity from the keyring input.
#[derive(Debug, PartialEq, Eq, Error, strum::Display)]
#[strum(serialize_all = "snake_case")]
pub enum EnrollmentField {
    Salt,
    #[strum(serialize = "iv")]
    InitializationVector,
    #[strum(serialize = "ct")]
    Ciphertext,
    IssuedAt,
    IdentityId(#[source] ValidationError),
    IdentityLabel,
    InviteVaults,
    KeyringId(#[source] ValidationError),
}

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(EnrollmentErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why an enrollment code failed, without its contents.")]
pub enum EnrollmentError {
    #[error("A passphrase is required to encrypt the enrollment code.")]
    EncryptPasswordRequired,

    #[error("Enrollment payload requires an entry id.")]
    EntryIdRequired,

    #[error("Enter the one-time passphrase for this enrollment code.")]
    DecryptPasswordRequired,

    #[error("Invalid enrollment code.")]
    InvalidCode(#[from] EnrollmentCodeError),

    #[error("Unsupported enrollment encryption parameters.")]
    UnsupportedEncryptionParameters(#[from] EnrollmentParameterError),

    #[error("Enrollment code is missing KDF parameters.")]
    MissingKdfParameters,

    #[error("Enrollment code is missing entry_id.")]
    MissingEntryId,

    #[error("Enrollment code has an invalid entry_label.")]
    InvalidEntryLabel,

    #[error("Enrollment code is missing {field}.")]
    MissingField {
        #[from]
        field: EnrollmentField,
    },

    #[error("Enrollment code is missing provider details.")]
    MissingProviderDetails,

    #[error("GitHub provider in enrollment code is malformed.")]
    MalformedGithubProvider,

    #[error("OAuth file provider in enrollment code is malformed.")]
    MalformedOauthFileProvider,

    #[error("S3 provider in enrollment code is malformed.")]
    MalformedS3Provider,

    #[error("Shared provider grant in enrollment code is malformed.")]
    MalformedSharedProviderGrant(#[from] SharedGrantError),

    #[error("Unsupported provider type: {provider_type}")]
    UnsupportedProviderType { provider_type: String },

    #[error("This passphrase does not decrypt this enrollment code.")]
    WrongPassword(#[from] EnrollmentDecryptionError),

    #[error("Failed to generate enrollment random bytes: {0}")]
    RandomBytes(#[from] EnrollmentRandomError),

    #[error("Failed to serialize enrollment code")]
    Serialize(#[source] PayloadWriteError),

    #[error("Failed to parse enrollment code JSON")]
    Json(#[source] JsonInputError),
}

#[cfg(test)]
impl EnrollmentError {
    pub(crate) fn assert_rejection(&self, expected: &Self) {
        assert_eq!(
            EnrollmentErrorKind::from(self),
            EnrollmentErrorKind::from(expected)
        );
        if let (
            Self::MissingField { field },
            Self::MissingField {
                field: expected_field,
            },
        ) = (self, expected)
        {
            assert_eq!(field, expected_field);
        }
        assert_eq!(self.to_string(), expected.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::{EnrollmentError, EnrollmentErrorKind, EnrollmentRandomError};
    use getrandom::Error as RandomError;
    use std::error::Error;

    #[test]
    fn random_failures_keep_the_platform_cause_and_distinct_diagnostics() {
        let source = RandomError::UNSUPPORTED;
        for (failure, diagnostic) in [
            (EnrollmentRandomError::Bytes(source), source.to_string()),
            (
                EnrollmentRandomError::DriveInvite(source),
                "Drive invite".to_owned(),
            ),
        ] {
            let error = EnrollmentError::from(failure);
            assert_eq!(
                EnrollmentErrorKind::from(&error),
                EnrollmentErrorKind::RandomBytes
            );
            assert_eq!(
                error.to_string(),
                format!("Failed to generate enrollment random bytes: {diagnostic}")
            );
            assert_eq!(
                error
                    .source()
                    .and_then(Error::source)
                    .and_then(|cause| cause.downcast_ref::<RandomError>()),
                Some(&source)
            );
        }
    }
}
