//! Secret payload parse/serialize errors.

use super::validation::ValidationError;
use thiserror::Error;

pub type SecretPayloadResult<T> = Result<T, SecretPayloadError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(SecretPayloadErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why a secret payload was rejected, without its contents.")]
pub enum SecretPayloadError {
    #[error("Unknown secret type: {value}")]
    UnknownSecretType { value: String },

    #[error("Invalid login payload")]
    InvalidLogin,

    #[error("Invalid API key payload")]
    InvalidApiKey,

    #[error("Invalid seed phrase payload")]
    InvalidSeedPhrase,

    #[error("Invalid secure note payload")]
    InvalidSecureNote,

    #[error("Invalid passkey payload: {reason}")]
    InvalidPasskey { reason: String },

    #[error("Invalid passkey YAML payload")]
    InvalidPasskeyYaml,

    #[error("Passkeys must be created through the authenticated WebAuthn flow.")]
    PasskeyCreationRequiresAuthenticator,

    #[error("Invalid authenticator payload")]
    InvalidAuthenticator,

    #[error("Invalid credit card payload")]
    InvalidCreditCard,

    #[error("Invalid person payload")]
    InvalidPerson,

    #[error("Invalid address payload")]
    InvalidAddress,

    #[error("Invalid identity document payload")]
    InvalidIdentityDocument,

    #[error("Invalid international account payload")]
    InvalidInternationalAccount,

    #[error("Invalid domestic account payload")]
    InvalidDomesticAccount,

    #[error("Secret type {} has no personal data view", .secret_type.as_str())]
    PersonalDataViewUnavailable { secret_type: crate::SecretType },

    #[error("Invalid file attachment payload: {reason}")]
    InvalidFileAttachment { reason: String },

    #[error("Invalid file attachment YAML payload")]
    InvalidFileAttachmentYaml,

    #[error("Failed to serialize secret payload")]
    Serialize,

    #[error(transparent)]
    Validation(#[from] ValidationError),
}
