//! Typed errors for portable vault key-access primitives.

mod age_crypto;
mod age_input;
mod device_identity;
mod device_key_protection;
mod encoding;
mod enrollment;
mod multi_device;
mod password;
mod recovery;
mod sentinel;
mod validation;
mod vault_crypto;

pub use age_crypto::{AgeCryptoError, AgeCryptoErrorKind, AgeEncryptionSetupError};
pub use age_input::{AgeHeaderError, AgeReadError};
pub use device_identity::DeviceIdentityFailure;
pub use device_key_protection::{
    DeviceIdentityError, DeviceKeyDecryptionError, DeviceKeyDerivationError,
    DeviceKeyProtectionError, DeviceKeyProtectionErrorKind, DeviceKeyProtectionField,
    DeviceKeyProtectionResult, DeviceKeyRandomError, EncodedDeviceKeyProtectionField,
    ProtectionFieldError,
};
pub use encoding::{DirectoryEncodingError, JsonFailure, JsonInputError, PayloadWriteError};
pub use enrollment::{
    EnrollmentCodeError, EnrollmentDecryptionError, EnrollmentError, EnrollmentErrorKind,
    EnrollmentField, EnrollmentParameterError, EnrollmentRandomError, EnrollmentResult,
    SharedGrantError,
};
pub use multi_device::{MultiDeviceError, MultiDeviceErrorKind, MultiDeviceResult};
pub use password::{PasswordError, PasswordErrorKind, PasswordResult};
pub use recovery::RecoverySealError;
pub use sentinel::{
    CompressedPayloadError, SentinelHexError, SentinelPayloadError, SentinelShareError,
    SentinelSignatureError, SentinelThresholdError,
};
pub use validation::{
    AuthenticatorIssuerHostsError, AuthenticatorSecretError, AuthenticatorUriError,
    CalendarDateError, CreditCardExpirationError, SigningSeedError, SymmetricKeyError,
    ValidationError, ValidationKind, ValidationResult,
};
pub use vault_crypto::{
    VaultCryptoError, VaultCryptoErrorKind, VaultCryptoResult, VaultDecryptionSetupError,
};

/// The protocol whose numeric version was rejected at the wire boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UnsupportedProtocolVersion {
    #[error("unsupported device-key protection version")]
    DeviceKeyProtection,
    #[error("unsupported Sentinel genesis version")]
    SentinelGenesis,
    #[error("unsupported Sentinel share version")]
    SentinelShare,
    #[error("unsupported Sentinel unlock version")]
    SentinelUnlock,
}
