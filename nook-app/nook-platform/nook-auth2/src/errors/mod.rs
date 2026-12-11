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
    DeviceKeyProtectionError, DeviceKeyProtectionErrorKind, DeviceKeyProtectionResult,
};
pub use enrollment::{EnrollmentError, EnrollmentErrorKind, EnrollmentResult};
pub use multi_device::{MultiDeviceError, MultiDeviceErrorKind, MultiDeviceResult};
pub use password::{PasswordError, PasswordErrorKind, PasswordResult};
pub use secret_payload::{SecretPayloadError, SecretPayloadErrorKind, SecretPayloadResult};
pub use validation::{ValidationError, ValidationKind, ValidationResult};
pub use vault_crypto::{VaultCryptoError, VaultCryptoErrorKind, VaultCryptoResult};
