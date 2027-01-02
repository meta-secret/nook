//! Secret payload parse/serialize errors.

use super::passkey_authenticator::PasskeyKeyError;
use super::secret_types::FILE_ATTACHMENT_MAX_BYTES;
use crate::{ValidationError, VaultYamlError};
use nook_auth2::UnknownSecretType;
use nook_event_log::Base64EncodingError;
use nook_i18n::keys;
use std::num::TryFromIntError;
use thiserror::Error;

pub type SecretPayloadResult<T> = Result<T, SecretPayloadError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(SecretPayloadErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why a secret payload was rejected, without its contents.")]
pub enum SecretPayloadError {
    #[error("{0}")]
    UnknownSecretType(#[from] UnknownSecretType),

    #[error("Invalid login payload")]
    InvalidLogin(#[source] VaultYamlError),

    #[error("Invalid API key payload")]
    InvalidApiKey(#[source] VaultYamlError),

    #[error("{0}")]
    InvalidSeedPhrase(#[from] SeedPhraseError),

    #[error("Invalid secure note payload")]
    InvalidSecureNote(#[source] VaultYamlError),

    #[error("Invalid passkey payload: {reason}")]
    InvalidPasskey {
        #[from]
        reason: PasskeyPayloadError,
    },

    #[error("Invalid passkey YAML payload")]
    InvalidPasskeyYaml(#[source] VaultYamlError),

    #[error("Passkeys must be created through the authenticated WebAuthn flow.")]
    PasskeyCreationRequiresAuthenticator,

    #[error("Invalid authenticator payload")]
    InvalidAuthenticator(#[source] VaultYamlError),

    #[error("Invalid credit card payload")]
    InvalidCreditCard(#[source] VaultYamlError),

    #[error("Invalid person payload")]
    InvalidPerson(#[source] VaultYamlError),

    #[error("Invalid address payload")]
    InvalidAddress(#[source] VaultYamlError),

    #[error("Invalid identity document payload")]
    InvalidIdentityDocument(#[source] VaultYamlError),

    #[error("Invalid international account payload")]
    InvalidInternationalAccount(#[source] VaultYamlError),

    #[error("Invalid domestic account payload")]
    InvalidDomesticAccount(#[source] VaultYamlError),

    #[error("Secret type {secret_type} has no personal data view")]
    PersonalDataViewUnavailable { secret_type: crate::SecretType },

    #[error("Invalid file attachment payload: {reason}")]
    InvalidFileAttachment {
        #[from]
        reason: FileAttachmentError,
    },

    #[error("Invalid file attachment YAML payload")]
    InvalidFileAttachmentYaml(#[source] VaultYamlError),

    #[error("Failed to serialize secret payload")]
    Serialize(#[source] VaultYamlError),

    #[error("{0}")]
    Validation(#[from] ValidationError),
}

/// Syntax errors can echo plaintext. Mnemonic admission only reports counts and indices.
#[derive(Debug, Error)]
pub enum SeedPhraseError {
    #[error("Invalid seed phrase payload")]
    Yaml(#[source] VaultYamlError),
    #[error("{}", keys::ErrorsKey::ValidationBip39Empty)]
    Empty,
    #[error("{}", keys::ErrorsKey::ValidationBip39Invalid)]
    Invalid(#[from] bip39::Error),
}

#[derive(Clone, Copy, Debug, strum::Display)]
pub enum PasskeyFieldName {
    #[strum(serialize = "ES256 private key")]
    PrivateKey,
    #[strum(serialize = "ES256 public key")]
    PublicKey,
    #[strum(serialize = "RP id")]
    RpId,
    #[strum(serialize = "RP name")]
    RpName,
    #[strum(serialize = "user name")]
    UserName,
    #[strum(serialize = "user display name")]
    UserDisplayName,
    #[strum(serialize = "credential id")]
    CredentialId,
    #[strum(serialize = "user handle")]
    UserHandle,
}

#[derive(Debug, Error)]
pub enum PasskeyPayloadError {
    #[error("{0} has an invalid length or surrounding whitespace")]
    TextLength(PasskeyFieldName),
    #[error("{0} contains control characters")]
    Control(PasskeyFieldName),
    #[error("{0} is not canonical base64url")]
    Encoding(PasskeyFieldName, #[source] Base64EncodingError),
    #[error("{0} is not canonical base64url")]
    Noncanonical(PasskeyFieldName),
    #[error("{0} has an invalid byte length")]
    ByteLength(PasskeyFieldName),
    #[error("RP id must be a canonical DNS domain or localhost")]
    Domain,
    #[error("passkey credentials must be discoverable")]
    Discoverability,
    #[error("backup state requires backup eligibility")]
    BackupState,
    #[error("public key is not canonical base64url")]
    PublicKeyEncoding(#[source] Base64EncodingError),
    #[error("Conflicting passkey record type")]
    RecordTypeConflict,
    #[error("Conflicting passkey identity or key material")]
    IdentityConflict,
    #[error("passkey key material is invalid")]
    Key(#[from] PasskeyKeyError),
}

#[derive(Debug, Error)]
pub enum FileAttachmentError {
    #[error("title is required")]
    TitleRequired,
    #[error("title is too long")]
    TitleLength,
    #[error("title contains control characters")]
    TitleControl,
    #[error("file name is required")]
    NameRequired,
    #[error("file name is too long")]
    NameLength,
    #[error("file name must not contain path separators")]
    PathSeparator,
    #[error("file name contains control characters")]
    NameControl,
    #[error("mime type is required")]
    MimeRequired,
    #[error("mime type is too long")]
    MimeLength,
    #[error("mime type contains control characters")]
    MimeControl,
    #[error("mime type has an invalid format")]
    MimeFormat,
    #[error("content is not valid standard base64")]
    Encoding(#[source] Base64EncodingError),
    #[error("file content is empty")]
    Empty,
    #[error("sizeBytes does not match decoded content length")]
    SizeOverflow(#[from] TryFromIntError),
    #[error("sizeBytes does not match decoded content length")]
    SizeMismatch,
    #[error("file exceeds the {FILE_ATTACHMENT_MAX_BYTES}-byte limit")]
    TooLarge,
    #[error("content is not canonical standard base64")]
    Noncanonical,
}

#[cfg(test)]
mod tests {
    use super::{SecretPayloadError, VaultYamlError};
    use crate::{SecretType, SecretValue};
    use std::error::Error;

    #[test]
    fn malformed_payload_does_not_retain_yaml_input() {
        let Err(error) = SecretValue::from_yaml_str(SecretType::Login, "sensitive-input") else {
            panic!("a plain string cannot be a login");
        };
        assert!(matches!(error, SecretPayloadError::InvalidLogin(_)));
        assert!(!format!("{error:?} {error}").contains("sensitive-input"));
        let Some(VaultYamlError::Located(location)) = error
            .source()
            .and_then(|cause| cause.downcast_ref::<VaultYamlError>())
        else {
            panic!("expected a YAML location");
        };
        assert_eq!((location.line(), location.column()), (1, 1));
        assert!(error.source().and_then(Error::source).is_none());
    }
}
