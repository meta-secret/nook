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
    InvalidLogin(#[source] serde_yaml::Error),

    #[error("Invalid API key payload")]
    InvalidApiKey(#[source] serde_yaml::Error),

    #[error("Invalid seed phrase payload")]
    InvalidSeedPhrase(#[source] serde_yaml::Error),

    #[error("Invalid secure note payload")]
    InvalidSecureNote(#[source] serde_yaml::Error),

    #[error("Invalid passkey payload: {reason}")]
    InvalidPasskey { reason: String },

    #[error("Invalid passkey YAML payload")]
    InvalidPasskeyYaml(#[source] serde_yaml::Error),

    #[error("Passkeys must be created through the authenticated WebAuthn flow.")]
    PasskeyCreationRequiresAuthenticator,

    #[error("Invalid authenticator payload")]
    InvalidAuthenticator(#[source] serde_yaml::Error),

    #[error("Invalid credit card payload")]
    InvalidCreditCard(#[source] serde_yaml::Error),

    #[error("Invalid person payload")]
    InvalidPerson(#[source] serde_yaml::Error),

    #[error("Invalid address payload")]
    InvalidAddress(#[source] serde_yaml::Error),

    #[error("Invalid identity document payload")]
    InvalidIdentityDocument(#[source] serde_yaml::Error),

    #[error("Invalid international account payload")]
    InvalidInternationalAccount(#[source] serde_yaml::Error),

    #[error("Invalid domestic account payload")]
    InvalidDomesticAccount(#[source] serde_yaml::Error),

    #[error("Secret type {} has no personal data view", .secret_type.as_str())]
    PersonalDataViewUnavailable { secret_type: crate::SecretType },

    #[error("Invalid file attachment payload: {reason}")]
    InvalidFileAttachment { reason: String },

    #[error("Invalid file attachment YAML payload")]
    InvalidFileAttachmentYaml(#[source] serde_yaml::Error),

    #[error("Failed to serialize secret payload")]
    Serialize(#[source] serde_yaml::Error),

    #[error(transparent)]
    Validation(#[from] ValidationError),
}
