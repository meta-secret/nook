#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{
    DEVICE_ACCESS_PROVIDER_LABEL_MAX_CHARS, DeviceAccessKeyringState,
    DeviceAccessProfileDecodeResult, DeviceAccessProfileV1, DeviceAccessProfileVersionEnvelope,
    DeviceAccessProfileVersions, DeviceAccessProtectionKind, DeviceAccessProviderLabelError,
    DeviceCredentialProfile, PasskeyAccessProfile,
};
use crate::{
    AppId, Keyring, KeyringDirectory, KeyringVaultBinding, StoreId, WrappedDeviceIdentity,
};
use nook_app_common::VersionFamily;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyringVaultAppGrantKind {
    NotLinked,
    NotGranted,
    Granted,
}

/// Inputs for selecting keyrings linked to one vault.
pub struct KeyringVaultLinksRequest<'a> {
    pub directory: &'a KeyringDirectory,
    pub store_id: &'a StoreId,
}

/// Owns the keyring-directory lookup for a selected vault.
pub struct KeyringVaultLinks<'a> {
    directory: &'a KeyringDirectory,
    store_id: &'a StoreId,
}

impl<'a> From<KeyringVaultLinksRequest<'a>> for KeyringVaultLinks<'a> {
    fn from(request: KeyringVaultLinksRequest<'a>) -> Self {
        Self {
            directory: request.directory,
            store_id: request.store_id,
        }
    }
}

impl<'a> KeyringVaultLinks<'a> {
    /// Return keyrings whose typed DEK grants link them to the selected vault.
    #[must_use]
    pub fn collect(&self) -> Vec<&'a Keyring> {
        self.directory
            .keyrings()
            .iter()
            .filter(|keyring| keyring.owns_vault(self.store_id))
            .collect()
    }
}

/// Owns one keyring/app/vault grant classification query.
pub struct KeyringVaultAppGrant<'a> {
    pub keyring: &'a Keyring,
    pub store_id: &'a StoreId,
    pub app_id: &'a AppId,
}

impl KeyringVaultAppGrant<'_> {
    #[must_use]
    pub fn classify(&self) -> KeyringVaultAppGrantKind {
        let KeyringVaultBinding::Bound(vault) = self.keyring.vault_dek(self.store_id) else {
            return KeyringVaultAppGrantKind::NotLinked;
        };
        if !self.keyring.has_app_id(self.app_id) {
            return KeyringVaultAppGrantKind::NotGranted;
        }
        match vault.app_envelopes(self.app_id) {
            nook_auth2::KeyringVaultAppEnvelopes::Granted { .. } => {
                KeyringVaultAppGrantKind::Granted
            }
            nook_auth2::KeyringVaultAppEnvelopes::NotGranted => {
                KeyringVaultAppGrantKind::NotGranted
            }
        }
    }
}

impl DeviceAccessProfileV1 {
    /// Decode a persisted device-access profile at its schema boundary.
    #[must_use]
    pub fn decode(raw: &str) -> DeviceAccessProfileDecodeResult {
        let Ok(envelope) = serde_json::from_str::<DeviceAccessProfileVersionEnvelope>(raw) else {
            return DeviceAccessProfileDecodeResult::Invalid;
        };
        if envelope.version > DeviceAccessProfileVersions::CURRENT {
            return DeviceAccessProfileDecodeResult::FutureVersion;
        }
        let Ok(stored) = serde_json::from_str(raw) else {
            return DeviceAccessProfileDecodeResult::Invalid;
        };
        let profile = DeviceAccessProfileVersions::V1(stored).curr();
        match &profile.credential {
            DeviceCredentialProfile::Passkey(passkey)
                if passkey.credential_fingerprint.trim().is_empty() =>
            {
                DeviceAccessProfileDecodeResult::Invalid
            }
            DeviceCredentialProfile::Unrecorded | DeviceCredentialProfile::Passkey(_) => {
                DeviceAccessProfileDecodeResult::Current(Box::new(profile))
            }
        }
    }
}

impl From<&WrappedDeviceIdentity> for DeviceAccessProtectionKind {
    fn from(record: &WrappedDeviceIdentity) -> Self {
        match record {
            WrappedDeviceIdentity::WordPin(_) => Self::DevicePassphrase,
            WrappedDeviceIdentity::PasskeyDerived(_) => Self::PasskeyStandard,
            WrappedDeviceIdentity::PasskeyWrappedLocal(_) => Self::PasskeyAntiHacker,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistedDeviceIdentityState {
    NotEstablished,
    Established,
}

/// Captures the browser/session observations used to classify device keyring state.
pub struct DeviceAccessKeyringObservation<'a> {
    pub session_unlocked: DeviceSessionLockState,
    pub session_device_id: &'a str,
    pub persisted_identity: PersistedDeviceIdentityState,
}

impl From<DeviceAccessKeyringObservation<'_>> for DeviceAccessKeyringState {
    fn from(observation: DeviceAccessKeyringObservation<'_>) -> Self {
        if matches!(
            observation.session_unlocked,
            DeviceSessionLockState::Unlocked
        ) {
            Self::Unlocked
        } else if !observation.session_device_id.trim().is_empty()
            || matches!(
                observation.persisted_identity,
                PersistedDeviceIdentityState::Established
            )
        {
            Self::Locked
        } else {
            Self::Missing
        }
    }
}

impl PasskeyAccessProfile {
    /// Stable, non-secret correlation id for a Nook-managed `WebAuthn` credential.
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: hashes the browser WebAuthn credential-id ArrayBuffer bytes"
        )
    )]
    pub fn credential_identifier(credential_id: &[u8]) -> String {
        Self::short_identifier("passkey", credential_id)
    }

    /// Stable, non-secret correlation id for the RP-scoped `WebAuthn` user handle.
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: hashes the browser WebAuthn user-handle ArrayBuffer bytes"
        )
    )]
    pub fn user_handle_identifier(user_handle: &[u8]) -> String {
        Self::short_identifier("user", user_handle)
    }

    pub fn normalize_provider_label(value: &str) -> Result<String, DeviceAccessProviderLabelError> {
        let value = value.trim();
        if value.chars().count() > DEVICE_ACCESS_PROVIDER_LABEL_MAX_CHARS {
            return Err(DeviceAccessProviderLabelError::TooLong);
        }
        if value.chars().any(char::is_control) {
            return Err(DeviceAccessProviderLabelError::ContainsControlCharacter);
        }
        Ok(value.to_owned())
    }

    pub fn normalize_name(value: &str) -> Result<String, DeviceAccessProviderLabelError> {
        Self::normalize_provider_label(value)
    }

    fn short_identifier(prefix: &str, bytes: &[u8]) -> String {
        let digest = Sha256::digest(bytes);
        let short = digest.into_iter().take(8).collect::<Vec<_>>();
        format!("{prefix}_{}", hex::encode(short))
    }
}

/// Non-secret session evidence; this value does not authorize keyring access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceSessionLockState {
    Locked,
    Unlocked,
}
impl From<bool> for DeviceSessionLockState {
    fn from(unlocked: bool) -> Self {
        if unlocked {
            Self::Unlocked
        } else {
            Self::Locked
        }
    }
}
