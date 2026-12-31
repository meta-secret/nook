//! Select evidence for the live session before projecting any browser metadata.
use super::{
    BrowserDeviceAccessSnapshotForSessionWithProtected, BrowserVaultAccessRows, LocalAccessProfile,
    NookDeviceAccessSnapshot, NookDeviceAccessText, NookDeviceVaultAccess, VaultAccessScope,
};
use crate::storage::device_access::{DeviceAccessProfileKey, PasskeyAccessProfile};
use crate::storage::keyring::{ProtectedKeyringLookup, ProtectedLocalKeyring};
use crate::{NookDatabase, NookError};
use nook_auth2::{CredentialFingerprint, UserHandleFingerprint};
use nook_core::{
    AppId, DeviceAccessKeyringObservation, DeviceAccessKeyringState, DeviceAccessProtectionKind,
    DeviceCredentialProfile, PersistedDeviceIdentityState, WrappedDeviceIdentity,
};

enum ProfileSource {
    Missing,
    Companion(AppId),
    UnrecognizedCompanion(String),
    Local(Box<ProtectedLocalKeyring>),
}

pub(super) struct SessionAccess {
    source: ProfileSource,
    keyring_state: DeviceAccessKeyringState,
}

impl From<BrowserDeviceAccessSnapshotForSessionWithProtected<'_>> for SessionAccess {
    fn from(request: BrowserDeviceAccessSnapshotForSessionWithProtected<'_>) -> Self {
        let BrowserDeviceAccessSnapshotForSessionWithProtected {
            session_device_id,
            session_unlocked,
            protected,
        } = request;
        let session_device_id = session_device_id.trim();
        let keyring_state = DeviceAccessKeyringObservation {
            session_device_id,
            session_unlocked,
            persisted_identity: match &protected {
                ProtectedKeyringLookup::Configured(_) => PersistedDeviceIdentityState::Established,
                ProtectedKeyringLookup::Unconfigured => {
                    PersistedDeviceIdentityState::NotEstablished
                }
            },
        }
        .keyring_state();
        let source = match session_device_id {
            "" => match protected {
                ProtectedKeyringLookup::Configured(keyring) => ProfileSource::Local(keyring),
                ProtectedKeyringLookup::Unconfigured => ProfileSource::Missing,
            },
            supplied => ProfileSource::requested(supplied, protected),
        };
        Self {
            keyring_state,
            source,
        }
    }
}

impl ProfileSource {
    fn requested(supplied: &str, protected: ProtectedKeyringLookup) -> Self {
        let Ok(id) = AppId::parse(supplied) else {
            return Self::UnrecognizedCompanion(supplied.to_owned());
        };
        match protected {
            ProtectedKeyringLookup::Configured(keyring) if keyring.app_id == id => {
                Self::Local(keyring)
            }
            ProtectedKeyringLookup::Configured(_) | ProtectedKeyringLookup::Unconfigured => {
                Self::Companion(id)
            }
        }
    }
}

struct StoredCredential<'a> {
    identity: &'a WrappedDeviceIdentity,
    recorded: DeviceCredentialProfile,
}

/// A recorded passkey only reaches the dashboard with its own wrapped credential.
#[derive(Clone)]
pub(super) enum CredentialEvidence {
    Absent,
    Unrecorded(CredentialFingerprint),
    Matching {
        fingerprint: CredentialFingerprint,
        profile: Box<PasskeyAccessProfile>,
    },
}

impl From<StoredCredential<'_>> for CredentialEvidence {
    fn from(stored: StoredCredential<'_>) -> Self {
        let StoredCredential { identity, recorded } = stored;
        let Ok(id) = identity.credential_id() else {
            return Self::Absent;
        };
        let fingerprint = CredentialFingerprint::from(&id);
        match recorded {
            DeviceCredentialProfile::Passkey(passkey)
                if passkey.credential_fingerprint == fingerprint.profile_label() =>
            {
                Self::Matching {
                    fingerprint,
                    profile: Box::new(passkey),
                }
            }
            DeviceCredentialProfile::Unrecorded | DeviceCredentialProfile::Passkey(_) => {
                Self::Unrecorded(fingerprint)
            }
        }
    }
}

impl From<&CredentialEvidence> for NookDeviceAccessText {
    fn from(evidence: &CredentialEvidence) -> Self {
        match evidence {
            CredentialEvidence::Absent => Self::UNKNOWN,
            CredentialEvidence::Unrecorded(fingerprint)
            | CredentialEvidence::Matching { fingerprint, .. } => fingerprint.clone().into(),
        }
    }
}

#[derive(Clone)]
pub(super) enum DeviceEvidence {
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
    pub(super) fn credential(&self) -> &CredentialEvidence {
        match self {
            Self::Missing | Self::Companion(_) => &CredentialEvidence::Absent,
            Self::Local { credential, .. } => credential,
        }
    }
}

impl SessionAccess {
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
                DeviceEvidence::Companion(label.into())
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
                let user_handle = match wrapped_identity.user_handle() {
                    Ok(id) => UserHandleFingerprint::from(&id).into(),
                    Err(_) => NookDeviceAccessText::UNKNOWN,
                };
                profiles.push(LocalAccessProfile {
                    app_id: app_id.clone(),
                    verified_vaults: profile.verified_vaults,
                });
                DeviceEvidence::Local {
                    app_id,
                    protection: DeviceAccessProtectionKind::classify(&wrapped_identity),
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
