//! Select evidence for the live session before projecting any browser metadata.
use super::{
    BrowserDeviceAccessSnapshotForSessionWithProtected, BrowserVaultAccessRows, LocalAccessProfile,
    NookDeviceAccessText, NookDeviceVaultAccess, NookPasskeyAttachmentState,
    NookPasskeyBackupState, NookPasskeyTimestampEvidence, NookPasskeyTransport,
    PasskeyCreatedAtEvidence, PasskeyLastUsedAtEvidence, VaultAccessScope,
};
use crate::storage::device_access::{DeviceAccessProfileKey, PasskeyAccessProfile};
use crate::storage::keyring::{ProtectedKeyringLookup, ProtectedLocalKeyring};
use crate::{NookDatabase, NookError};
use nook_auth2::{CredentialFingerprint, CredentialLabel, UserHandleFingerprint};
use nook_core::{
    AppId, AuthenticatorGuidEvidence, DeviceAccessKeyringObservation, DeviceAccessKeyringState,
    DeviceAccessProtectionKind, DeviceCredentialProfile, PersistedDeviceIdentityState,
    WrappedDeviceIdentity,
};
use wasm_bindgen::prelude::wasm_bindgen;

enum ProfileSource<'a> {
    Missing,
    Companion(AppId),
    UnrecognizedCompanion(&'a str),
    Local(Box<ProtectedLocalKeyring>),
}

pub(super) struct SessionAccess<'a> {
    source: ProfileSource<'a>,
    keyring_state: DeviceAccessKeyringState,
}

impl<'a> From<BrowserDeviceAccessSnapshotForSessionWithProtected<'a>> for SessionAccess<'a> {
    fn from(request: BrowserDeviceAccessSnapshotForSessionWithProtected<'a>) -> Self {
        let BrowserDeviceAccessSnapshotForSessionWithProtected {
            session_device_id,
            session_unlocked,
            protected,
        } = request;
        let session_device_id = session_device_id.trim();
        let keyring_state = DeviceAccessKeyringState::from(DeviceAccessKeyringObservation {
            session_device_id,
            session_unlocked,
            persisted_identity: match &protected {
                ProtectedKeyringLookup::Configured(_) => PersistedDeviceIdentityState::Established,
                ProtectedKeyringLookup::Unconfigured => {
                    PersistedDeviceIdentityState::NotEstablished
                }
            },
        });
        let source = match session_device_id {
            "" => match protected {
                ProtectedKeyringLookup::Configured(keyring) => ProfileSource::Local(keyring),
                ProtectedKeyringLookup::Unconfigured => ProfileSource::Missing,
            },
            supplied => {
                // A companion may supply a label even when a local key is selected.
                let Ok(id) = AppId::parse(supplied) else {
                    return Self {
                        source: ProfileSource::UnrecognizedCompanion(supplied),
                        keyring_state,
                    };
                };
                match protected {
                    ProtectedKeyringLookup::Configured(keyring) if keyring.app_id == id => {
                        ProfileSource::Local(keyring)
                    }
                    ProtectedKeyringLookup::Configured(_)
                    | ProtectedKeyringLookup::Unconfigured => ProfileSource::Companion(id),
                }
            }
        };
        Self {
            source,
            keyring_state,
        }
    }
}

struct StoredCredential<'a> {
    identity: &'a WrappedDeviceIdentity,
    recorded: DeviceCredentialProfile,
}

/// A recorded passkey only reaches the dashboard with its own wrapped credential.
#[derive(Clone)]
enum CredentialEvidence {
    Absent,
    Unrecorded(CredentialLabel),
    Matching(Box<PasskeyAccessProfile>),
}

impl From<StoredCredential<'_>> for CredentialEvidence {
    fn from(stored: StoredCredential<'_>) -> Self {
        let StoredCredential { identity, recorded } = stored;
        let Ok(id) = nook_core::WebAuthnCredentialId::try_from(identity) else {
            return Self::Absent;
        };
        let fingerprint = CredentialLabel::from(CredentialFingerprint::from(&id));
        match recorded {
            DeviceCredentialProfile::Passkey(passkey)
                if passkey.credential_fingerprint == fingerprint =>
            {
                Self::Matching(Box::new(passkey))
            }
            DeviceCredentialProfile::Unrecorded | DeviceCredentialProfile::Passkey(_) => {
                Self::Unrecorded(fingerprint)
            }
        }
    }
}

#[derive(Clone)]
enum DeviceEvidence {
    Missing,
    Companion(NookDeviceAccessText),
    Local {
        app_id: AppId,
        protection: DeviceAccessProtectionKind,
        credential: CredentialEvidence,
        user_handle: NookDeviceAccessText,
    },
}

impl DeviceEvidence {
    fn credential(&self) -> &CredentialEvidence {
        match self {
            Self::Missing | Self::Companion(_) => &CredentialEvidence::Absent,
            Self::Local { credential, .. } => credential,
        }
    }
}

impl SessionAccess<'_> {
    pub(super) async fn resolve(self) -> Result<NookDeviceAccessSnapshot, NookError> {
        let Self {
            source,
            keyring_state,
        } = self;
        let mut profiles = Vec::new();
        let evidence = match source {
            ProfileSource::Missing => DeviceEvidence::Missing,
            ProfileSource::UnrecognizedCompanion(label) => {
                // Keep the browser's label and existing storage errors. A malformed
                // identifier can never match a verified vault or a local profile.
                DeviceAccessProfileKey::companion().load().await?;
                DeviceEvidence::Companion(label.to_owned().into())
            }
            ProfileSource::Companion(app_id) => {
                profiles.push(LocalAccessProfile {
                    app_id: app_id.clone(),
                    verified_vaults: DeviceAccessProfileKey::companion()
                        .load()
                        .await?
                        .verified_vaults,
                });
                DeviceEvidence::Companion(app_id.into())
            }
            ProfileSource::Local(keyring) => {
                let ProtectedLocalKeyring {
                    app_id,
                    wrapped_identity,
                } = *keyring;
                let profile = DeviceAccessProfileKey::for_app_id(&app_id)
                    .await?
                    .load()
                    .await?;
                let credential = StoredCredential {
                    identity: &wrapped_identity,
                    recorded: profile.credential,
                }
                .into();
                let user_handle = match nook_core::WebAuthnUserHandle::try_from(&wrapped_identity) {
                    Ok(id) => UserHandleFingerprint::from(&id).into(),
                    Err(_) => NookDeviceAccessText::UNKNOWN,
                };
                profiles.push(LocalAccessProfile {
                    app_id: app_id.clone(),
                    verified_vaults: profile.verified_vaults,
                });
                DeviceEvidence::Local {
                    app_id,
                    protection: DeviceAccessProtectionKind::from(&wrapped_identity),
                    credential,
                    user_handle,
                }
            }
        };
        let vaults = NookDeviceVaultAccess::vault_access_rows(BrowserVaultAccessRows {
            registry: NookDatabase::list_vault_registry_entries().await?,
            profiles: &profiles,
            keyring: VaultAccessScope::AllLocalVaults,
        });
        Ok(NookDeviceAccessSnapshot {
            evidence,
            keyring_state,
            vaults,
        })
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookDeviceAccessSnapshot {
    evidence: DeviceEvidence,
    keyring_state: nook_core::DeviceAccessKeyringState,
    vaults: Vec<NookDeviceVaultAccess>,
}

#[wasm_bindgen]
impl NookDeviceAccessSnapshot {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn protection(&self) -> nook_core::DeviceAccessProtectionKind {
        match &self.evidence {
            DeviceEvidence::Missing => DeviceAccessProtectionKind::Missing,
            DeviceEvidence::Companion(_) => DeviceAccessProtectionKind::CompanionSession,
            DeviceEvidence::Local { protection, .. } => *protection,
        }
    }

    #[wasm_bindgen(getter, js_name = keyringState)]
    #[must_use]
    pub fn keyring_state(&self) -> nook_core::DeviceAccessKeyringState {
        self.keyring_state
    }

    #[wasm_bindgen(getter, js_name = deviceId)]
    pub fn device_id(&self) -> NookDeviceAccessText {
        match &self.evidence {
            DeviceEvidence::Missing => NookDeviceAccessText::UNKNOWN,
            DeviceEvidence::Companion(label) => label.clone(),
            DeviceEvidence::Local { app_id, .. } => app_id.clone().into(),
        }
    }

    #[wasm_bindgen(getter, js_name = credentialId)]
    pub fn credential_id(&self) -> NookDeviceAccessText {
        let label = match self.evidence.credential() {
            CredentialEvidence::Absent => return NookDeviceAccessText::UNKNOWN,
            CredentialEvidence::Unrecorded(fingerprint) => fingerprint,
            CredentialEvidence::Matching(profile) => &profile.credential_fingerprint,
        };
        label.clone().into()
    }

    #[wasm_bindgen(getter, js_name = userHandleId)]
    pub fn user_handle_id(&self) -> NookDeviceAccessText {
        match &self.evidence {
            DeviceEvidence::Missing | DeviceEvidence::Companion(_) => NookDeviceAccessText::UNKNOWN,
            DeviceEvidence::Local { user_handle, .. } => user_handle.clone(),
        }
    }

    #[wasm_bindgen(getter, js_name = passkeyName)]
    pub fn passkey_name(&self) -> NookDeviceAccessText {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return NookDeviceAccessText::UNKNOWN;
        };
        profile.nook_name.clone().into()
    }

    #[wasm_bindgen(getter, js_name = providerLabel)]
    pub fn provider_label(&self) -> NookDeviceAccessText {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return NookDeviceAccessText::UNKNOWN;
        };
        profile.provider_label.clone().into()
    }

    #[wasm_bindgen(getter, js_name = createdAt)]
    pub fn created_at(&self) -> NookPasskeyTimestampEvidence {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return PasskeyCreatedAtEvidence::Unavailable.into();
        };
        profile.created_at.clone().into()
    }

    #[wasm_bindgen(getter, js_name = lastUsedAt)]
    pub fn last_used_at(&self) -> NookPasskeyTimestampEvidence {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return PasskeyLastUsedAtEvidence::Unavailable.into();
        };
        profile.last_used_at.clone().into()
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn attachment(&self) -> NookPasskeyAttachmentState {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return NookPasskeyAttachmentState::Unknown;
        };
        profile.observation.attachment.into()
    }

    #[wasm_bindgen]
    pub fn transports(&self) -> Vec<NookPasskeyTransport> {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return Vec::new();
        };
        profile
            .observation
            .transports
            .iter()
            .map(|&kind| NookPasskeyTransport { kind })
            .collect()
    }

    #[wasm_bindgen(getter, js_name = backupState)]
    #[must_use]
    pub fn backup_state(&self) -> NookPasskeyBackupState {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return NookPasskeyBackupState::Unknown;
        };
        profile.observation.backup_state.into()
    }

    #[wasm_bindgen(getter)]
    pub fn aaguid(&self) -> NookDeviceAccessText {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return NookDeviceAccessText::UNKNOWN;
        };
        match &profile.observation.aaguid {
            AuthenticatorGuidEvidence::Reported(guid) => guid.clone().into(),
            AuthenticatorGuidEvidence::NotReported => NookDeviceAccessText::UNKNOWN,
        }
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn keeper(&self) -> nook_core::PasskeyKeeperKind {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return nook_core::PasskeyKeeperKind::Unknown;
        };
        nook_core::PasskeyKeeperKind::from(&profile.observation.aaguid)
    }

    #[wasm_bindgen(getter, js_name = observedBrowser)]
    #[must_use]
    pub fn observed_browser(&self) -> nook_core::PasskeyObservedBrowser {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return nook_core::PasskeyObservedBrowser::Unknown;
        };
        profile.observation.browser
    }

    #[wasm_bindgen(getter, js_name = observedPlatform)]
    #[must_use]
    pub fn observed_platform(&self) -> nook_core::PasskeyObservedPlatform {
        let CredentialEvidence::Matching(profile) = self.evidence.credential() else {
            return nook_core::PasskeyObservedPlatform::Unknown;
        };
        profile.observation.platform
    }

    #[wasm_bindgen]
    pub fn vaults(&self) -> Vec<NookDeviceVaultAccess> {
        self.vaults.clone()
    }
}
