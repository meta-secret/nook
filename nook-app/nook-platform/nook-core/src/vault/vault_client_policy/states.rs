#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Independent observations and intents for vault client policy.

use serde::Deserialize;
use thiserror::Error;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultSecretCreationPermission {
    Denied,
    Allowed,
}
impl From<bool> for VaultSecretCreationPermission {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Allowed
        } else {
            Self::Denied
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, tsify::Tsify)]
#[serde(rename_all = "camelCase")]
pub enum VaultAuthenticationState {
    Unauthenticated,
    Authenticated,
}
impl From<bool> for VaultAuthenticationState {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Authenticated
        } else {
            Self::Unauthenticated
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultSessionLockIntent {
    Automatic,
    ExplicitlyLocked,
}
impl From<bool> for VaultSessionLockIntent {
    fn from(observed: bool) -> Self {
        if observed {
            Self::ExplicitlyLocked
        } else {
            Self::Automatic
        }
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "u32")]
pub enum LocalVaultPresence {
    Absent,
    Present,
}
#[derive(Debug, Error)]
#[error("invalid local vault presence")]
pub struct InvalidLocalVaultPresence;

impl TryFrom<u32> for LocalVaultPresence {
    type Error = InvalidLocalVaultPresence;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: accepts the wasm-bindgen presence discriminant"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            value if value == Self::Absent as u32 => Ok(Self::Absent),
            value if value == Self::Present as u32 => Ok(Self::Present),
            _ => Err(InvalidLocalVaultPresence),
        }
    }
}

impl From<bool> for LocalVaultPresence {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Present
        } else {
            Self::Absent
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderSetupState {
    Inactive,
    Active,
}
impl From<bool> for ProviderSetupState {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Active
        } else {
            Self::Inactive
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddProviderPromptState {
    Closed,
    Open,
}
impl From<bool> for AddProviderPromptState {
    fn from(observed: bool) -> Self {
        if observed { Self::Open } else { Self::Closed }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultSelectionState {
    Unselected,
    Selected,
}
impl From<bool> for VaultSelectionState {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Selected
        } else {
            Self::Unselected
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceProtectionReadiness {
    Locked,
    Ready,
}
impl From<bool> for DeviceProtectionReadiness {
    fn from(observed: bool) -> Self {
        if observed { Self::Ready } else { Self::Locked }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultVerificationState {
    Idle,
    Verifying,
}
impl From<bool> for VaultVerificationState {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Verifying
        } else {
            Self::Idle
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultFanOutSyncState {
    Idle,
    Syncing,
}
impl From<bool> for VaultFanOutSyncState {
    fn from(observed: bool) -> Self {
        if observed { Self::Syncing } else { Self::Idle }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultProviderSyncState {
    Idle,
    Syncing,
}
impl From<bool> for VaultProviderSyncState {
    fn from(observed: bool) -> Self {
        if observed { Self::Syncing } else { Self::Idle }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultSyncActivity {
    Idle,
    Syncing,
}
impl From<bool> for VaultSyncActivity {
    fn from(observed: bool) -> Self {
        if observed { Self::Syncing } else { Self::Idle }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultSaveActivity {
    Idle,
    Saving,
}
impl From<bool> for VaultSaveActivity {
    fn from(observed: bool) -> Self {
        if observed { Self::Saving } else { Self::Idle }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultSyncIntent {
    Scheduled,
    Forced,
}
impl From<bool> for VaultSyncIntent {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Forced
        } else {
            Self::Scheduled
        }
    }
}

/// Whether a one-time invite code is being issued or joined; the periodic
/// sync skips while it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultInviteActivity {
    Idle,
    Busy,
}
impl From<bool> for VaultInviteActivity {
    fn from(observed: bool) -> Self {
        if observed { Self::Busy } else { Self::Idle }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultSyncChange {
    Unchanged,
    Changed,
}
impl From<bool> for VaultSyncChange {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Changed
        } else {
            Self::Unchanged
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultJoinApprovalWait {
    NotWaiting,
    Waiting,
}
impl From<bool> for VaultJoinApprovalWait {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Waiting
        } else {
            Self::NotWaiting
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultIdleExpiration {
    Active,
    Expired,
}
impl From<bool> for VaultIdleExpiration {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Expired
        } else {
            Self::Active
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteVaultCredentialPresence {
    Absent,
    Present,
}
impl From<bool> for RemoteVaultCredentialPresence {
    fn from(observed: bool) -> Self {
        if observed {
            Self::Present
        } else {
            Self::Absent
        }
    }
}
