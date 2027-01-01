//! Keyring recovery targeting and the keyring retired by a committed reset.
use nook_core::{AppId, KeyringId};
use serde::{Deserialize, Serialize};
use std::slice;

#[derive(Clone, Debug)]
pub(crate) enum RecoveryTarget {
    Unspecified,
    App(AppId),
}

/// The cleanup wire uses a nullable app-id scalar.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub(crate) enum RetiredInstallation {
    Unattributed,
    App(AppId),
}

pub(super) enum RecoveryScope {
    Installation {
        retired: RetiredInstallation,
        profiles: Vec<AppId>,
    },
    LocalKeyring(RetiredLocalKeyring),
}
pub(super) struct RetiredLocalKeyring {
    pub(super) keyring_id: KeyringId,
    pub(super) app_id: AppId,
}
impl From<RecoveryScope> for RetiredInstallation {
    fn from(scope: RecoveryScope) -> Self {
        match scope {
            RecoveryScope::Installation { retired, .. } => retired,
            RecoveryScope::LocalKeyring(retired) => Self::App(retired.app_id),
        }
    }
}

impl RecoveryScope {
    pub(super) fn retired_profiles(&self) -> &[AppId] {
        match self {
            Self::Installation { profiles, .. } => profiles,
            Self::LocalKeyring(retired) => slice::from_ref(&retired.app_id),
        }
    }
    pub(super) fn retires_keyring(&self, keyring_id: &KeyringId) -> bool {
        matches!(self, Self::LocalKeyring(retired) if &retired.keyring_id == keyring_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_the_nullable_app_id() -> anyhow::Result<()> {
        for (raw, expected) in [
            ("null", RetiredInstallation::Unattributed),
            (
                r#""0123456789abcdef""#,
                RetiredInstallation::App(AppId::parse("0123456789abcdef")?),
            ),
        ] {
            let target: RetiredInstallation = serde_json::from_str(raw)?;
            assert_eq!(target, expected);
            assert_eq!(serde_json::to_string(&target)?, raw);
        }
        assert!(serde_json::from_str::<RetiredInstallation>(r#""bad-id""#).is_err());
        Ok(())
    }
}
