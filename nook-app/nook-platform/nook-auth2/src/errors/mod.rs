//! Typed errors for portable vault key-access primitives.

mod age_crypto;
mod device_key_protection;
mod enrollment;
mod multi_device;
mod password;
mod secret_payload;
mod validation;
mod vault_crypto;

pub use age_crypto::{AgeCryptoError, AgeCryptoErrorKind};
pub use device_key_protection::{
    DeviceKeyProtectionError, DeviceKeyProtectionErrorKind, DeviceKeyProtectionField,
    DeviceKeyProtectionResult, EncodedDeviceKeyProtectionField,
};
pub use enrollment::{EnrollmentError, EnrollmentErrorKind, EnrollmentField, EnrollmentResult};
pub use multi_device::{MultiDeviceError, MultiDeviceErrorKind, MultiDeviceResult};
pub use password::{PasswordError, PasswordErrorKind, PasswordResult};
pub use secret_payload::{SecretPayloadError, SecretPayloadErrorKind, SecretPayloadResult};
pub use validation::{ValidationError, ValidationKind, ValidationResult};
pub use vault_crypto::{VaultCryptoError, VaultCryptoErrorKind, VaultCryptoResult};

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
