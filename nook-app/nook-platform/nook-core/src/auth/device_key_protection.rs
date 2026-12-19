//! Compatibility exports for device identity protection.

pub use nook_auth2::{
    AwaitingPasskeyAssertion, ConfirmedDevicePassphrase, DeviceIdentityProtection,
    DeviceKeyProtectionSetup, DeviceKeyProtectionVersion, DevicePassphraseEntry,
    DevicePassphraseUnlock, GeneratedDevicePassphrase, PasskeyAssertionRequest,
    PasskeyDeviceIdentityMaterial, PasskeyDeviceProtectionMode, PasskeyIdentityUnlock,
    PasskeyMemberSigner, PasskeyProtectionInput, PasskeyRecordMetadata, PasskeyRecoveryInput,
    PasskeyRecoveryRequest, PasskeyRegistration, PasskeyRegistrationInput,
    PasskeyRegistrationOutcome, PasskeyRegistrationPrfOutput, PasskeyRegistrationResolution,
    WebAuthnCredentialId, WebAuthnPrfInput, WebAuthnPrfOutput, WebAuthnUserHandle,
    WrappedDeviceIdentity,
};
