#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Portable client/session decisions shared by browser and future native hosts.
//!
//! Hosts own rendering, timers, storage queues, and browser ceremonies. This
//! module owns the state transitions and predicates that must behave the same
//! in every client.

use nook_i18n::{TranslateFromCatalogRequest, TranslationCatalog, TranslationKey, keys};
use wasm_bindgen::prelude::wasm_bindgen;

mod connection;
mod join_connect;
mod sync_policy;

pub use connection::{
    ActiveVaultStore, JoinEnrollmentState, VaultConnectGateDecision, VaultConnectProbeDecision,
    VaultSwitchDecision,
};
pub use join_connect::{
    JoinConnectEnrollment, JoinConnectRequest, JoinConnectSource, UnknownJoinEnrollmentState,
};
pub use sync_policy::{
    UnauthenticatedSyncDecision, VaultAccessObservation, VaultStorageSyncDecision,
    VaultSyncTimerStartDecision, VaultSyncTimerTickDecision,
};

#[wasm_bindgen]
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    strum::IntoStaticStr,
    serde::Deserialize,
    serde::Serialize,
)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum DeviceProtectionStatus {
    #[default]
    Loading = 0,
    Missing = 1,
    Passkey = 3,
    Unlocked = 6,
    Error = 7,
    // The persisted status uses the published V3 protection tag.
    #[serde(rename = "word-pin")]
    #[strum(serialize = "word-pin")]
    DevicePassphrase = 9,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceIdentityInitializationMode {
    RequireCompletedAuthorization,
    AllowPendingAuthorization,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderSyncVisibility {
    Visible,
    Quiet,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderSyncFailureHandling {
    Capture,
    Propagate,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderSyncFreshness {
    Scheduled,
    Forced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("unknown persisted device protection status")]
pub struct InvalidDeviceProtectionStatus;

impl DeviceProtectionStatus {
    pub fn from_persisted(value: &str) -> Result<Self, InvalidDeviceProtectionStatus> {
        use serde::Deserialize;
        use serde::de::value::{Error, StrDeserializer};

        let status = Self::deserialize(StrDeserializer::<Error>::new(value))
            .map_err(|_| InvalidDeviceProtectionStatus)?;
        match status {
            Self::Missing | Self::Passkey | Self::DevicePassphrase => Ok(status),
            Self::Loading | Self::Unlocked | Self::Error => Err(InvalidDeviceProtectionStatus),
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        self.into()
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SentinelVaultUnlockState {
    #[default]
    NotSentinel,
    Unlocked,
    AwaitingShares,
    CeremonyRequired,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultEditDecision {
    Allowed,
    BlockedSecurityConflict,
    BlockedByArchitecture,
}

#[derive(Debug, PartialEq, Eq)]
pub enum VaultEditMessage {
    Allowed,
    Blocked(String),
}
#[derive(Debug, PartialEq, Eq)]
pub enum VaultEditTranslation {
    Allowed,
    SecurityConflict(keys::AuthStorageKey),
    Architecture(keys::ArchitectureModesKey),
}

impl VaultEditDecision {
    #[must_use]
    pub const fn translation_key(self) -> VaultEditTranslation {
        match self {
            Self::Allowed => VaultEditTranslation::Allowed,
            Self::BlockedSecurityConflict => {
                VaultEditTranslation::SecurityConflict(keys::AuthStorageKey::SecurityConflictEdits)
            }
            Self::BlockedByArchitecture => VaultEditTranslation::Architecture(
                keys::ArchitectureModesKey::SentinelSecretCreationBlocked,
            ),
        }
    }
}

impl crate::EditBlockMessageRequest<'_> {
    fn blocked_message(self, key: impl TranslationKey) -> VaultEditMessage {
        VaultEditMessage::Blocked(TranslationCatalog::translate_from_catalog(
            TranslateFromCatalogRequest {
                catalog_json: self.catalog_json,
                locale: self.locale,
                key,
            },
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultClientPolicy;

impl VaultClientPolicy {
    #[must_use]
    pub const fn edit_block_reason(request: crate::EditBlockReasonRequest) -> VaultEditDecision {
        if request.security_conflict_count.is_nonzero() {
            return VaultEditDecision::BlockedSecurityConflict;
        }
        if !matches!(
            request.architecture_allows_secret_creation,
            crate::VaultSecretCreationPermission::Allowed
        ) {
            return VaultEditDecision::BlockedByArchitecture;
        }
        VaultEditDecision::Allowed
    }

    #[must_use]
    pub const fn edits_blocked(request: crate::EditsBlockedRequest) -> bool {
        !matches!(
            Self::edit_block_reason(crate::EditBlockReasonRequest {
                security_conflict_count: request.security_conflict_count,
                architecture_allows_secret_creation: request.architecture_allows_secret_creation
            }),
            VaultEditDecision::Allowed
        )
    }

    #[must_use]
    pub fn edit_block_message(request: crate::EditBlockMessageRequest<'_>) -> VaultEditMessage {
        let translation = Self::edit_block_reason(crate::EditBlockReasonRequest {
            security_conflict_count: request.security_conflict_count,
            architecture_allows_secret_creation: request.architecture_allows_secret_creation,
        })
        .translation_key();
        match translation {
            VaultEditTranslation::Allowed => VaultEditMessage::Allowed,
            VaultEditTranslation::SecurityConflict(key) => request.blocked_message(key),
            VaultEditTranslation::Architecture(key) => request.blocked_message(key),
        }
    }

    #[must_use]
    pub const fn should_auto_unlock(request: crate::ShouldAutoUnlockRequest) -> bool {
        !matches!(
            request.session_explicitly_locked,
            crate::VaultSessionLockIntent::ExplicitlyLocked
        ) && matches!(
            request.local_vault_present,
            crate::LocalVaultPresence::Present
        ) && request.sync_provider_count.is_zero()
            && !matches!(
                request.provider_setup_active,
                crate::ProviderSetupState::Active
            )
            && !matches!(
                request.add_provider_open,
                crate::AddProviderPromptState::Open
            )
    }

    #[must_use]
    pub const fn should_show_login_vault_picker(
        request: crate::ShouldShowLoginVaultPickerRequest,
    ) -> bool {
        !matches!(
            request.authenticated,
            crate::VaultAuthenticationState::Authenticated
        ) && request.local_vault_count.is_multiple()
            && !matches!(request.vault_selected, crate::VaultSelectionState::Selected)
            && !matches!(
                request.provider_setup_active,
                crate::ProviderSetupState::Active
            )
            && !matches!(
                request.add_provider_open,
                crate::AddProviderPromptState::Open
            )
            && matches!(
                request.session_explicitly_locked,
                crate::VaultSessionLockIntent::ExplicitlyLocked
            )
    }

    #[must_use]
    pub const fn normalized_secret_page_offset(
        total: crate::SecretRecordCount,
        requested_offset: crate::SecretPageOffset,
        page_size: crate::SecretPageLimit,
    ) -> crate::SecretPageOffset {
        requested_offset.normalized_for(total, page_size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_i18n::AppLocale;

    #[test]
    fn edit_blocking_has_security_first_precedence() {
        assert_eq!(
            VaultClientPolicy::edit_block_reason(crate::EditBlockReasonRequest {
                security_conflict_count: 1.into(),
                architecture_allows_secret_creation: (false).into()
            }),
            VaultEditDecision::BlockedSecurityConflict
        );
        assert_eq!(
            VaultClientPolicy::edit_block_reason(crate::EditBlockReasonRequest {
                security_conflict_count: 0.into(),
                architecture_allows_secret_creation: (false).into()
            }),
            VaultEditDecision::BlockedByArchitecture
        );
        assert_eq!(
            VaultClientPolicy::edit_block_reason(crate::EditBlockReasonRequest {
                security_conflict_count: 0.into(),
                architecture_allows_secret_creation: (true).into()
            }),
            VaultEditDecision::Allowed
        );
        assert_eq!(
            VaultEditDecision::BlockedSecurityConflict.translation_key(),
            VaultEditTranslation::SecurityConflict(keys::AuthStorageKey::SecurityConflictEdits)
        );
        assert_eq!(
            VaultEditDecision::BlockedByArchitecture.translation_key(),
            VaultEditTranslation::Architecture(
                keys::ArchitectureModesKey::SentinelSecretCreationBlocked
            )
        );
        assert_eq!(
            VaultEditDecision::Allowed.translation_key(),
            VaultEditTranslation::Allowed
        );
        assert!(VaultClientPolicy::edits_blocked(
            crate::EditsBlockedRequest {
                security_conflict_count: 1.into(),
                architecture_allows_secret_creation: (true).into()
            }
        ));
        assert!(!VaultClientPolicy::edits_blocked(
            crate::EditsBlockedRequest {
                security_conflict_count: 0.into(),
                architecture_allows_secret_creation: (true).into()
            }
        ));
        assert_eq!(
            VaultClientPolicy::edit_block_message(crate::EditBlockMessageRequest {
                security_conflict_count: 1.into(),
                architecture_allows_secret_creation: (false).into(),
                catalog_json: AppLocale::get_translation_catalog("en"),
                locale: "en"
            }),
            VaultEditMessage::Blocked(
                "Security conflict detected. Sync from all devices before editing.".to_owned()
            )
        );
        assert_eq!(
            VaultClientPolicy::edit_block_message(crate::EditBlockMessageRequest {
                security_conflict_count: 0.into(),
                architecture_allows_secret_creation: (false).into(),
                catalog_json: AppLocale::get_translation_catalog("en"),
                locale: "en"
            }),
            VaultEditMessage::Blocked(
                "Sentinel secret creation is locked until the required encrypted key shares are present.".to_owned()
            )
        );
        assert_eq!(
            VaultClientPolicy::edit_block_message(crate::EditBlockMessageRequest {
                security_conflict_count: 0.into(),
                architecture_allows_secret_creation: (true).into(),
                catalog_json: "{}",
                locale: "en"
            }),
            VaultEditMessage::Allowed
        );
    }

    #[test]
    fn auto_unlock_requires_an_unlocked_local_key_only_session() {
        assert!(VaultClientPolicy::should_auto_unlock(
            crate::ShouldAutoUnlockRequest {
                session_explicitly_locked: (false).into(),
                local_vault_present: (true).into(),
                sync_provider_count: 0.into(),
                provider_setup_active: (false).into(),
                add_provider_open: (false).into()
            }
        ));
        for blocked in [
            (true, true, 0_usize, false, false),
            (false, false, 0, false, false),
            (false, true, 1, false, false),
            (false, true, 0, true, false),
            (false, true, 0, false, true),
        ] {
            assert!(!VaultClientPolicy::should_auto_unlock(
                crate::ShouldAutoUnlockRequest {
                    session_explicitly_locked: (blocked.0).into(),
                    local_vault_present: (blocked.1).into(),
                    sync_provider_count: blocked.2.into(),
                    provider_setup_active: (blocked.3).into(),
                    add_provider_open: (blocked.4).into()
                }
            ));
        }
    }

    #[test]
    fn provider_connect_and_sync_guards_are_portable() {}

    #[test]
    fn login_picker_is_only_for_explicitly_locked_multi_vault_sessions() {
        assert!(VaultClientPolicy::should_show_login_vault_picker(
            crate::ShouldShowLoginVaultPickerRequest {
                authenticated: (false).into(),
                local_vault_count: 2.into(),
                vault_selected: (false).into(),
                provider_setup_active: (false).into(),
                add_provider_open: (false).into(),
                session_explicitly_locked: (true).into()
            }
        ));
        assert!(!VaultClientPolicy::should_show_login_vault_picker(
            crate::ShouldShowLoginVaultPickerRequest {
                authenticated: (true).into(),
                local_vault_count: 2.into(),
                vault_selected: (false).into(),
                provider_setup_active: (false).into(),
                add_provider_open: (false).into(),
                session_explicitly_locked: (true).into()
            }
        ));
        assert!(!VaultClientPolicy::should_show_login_vault_picker(
            crate::ShouldShowLoginVaultPickerRequest {
                authenticated: (false).into(),
                local_vault_count: 1.into(),
                vault_selected: (false).into(),
                provider_setup_active: (false).into(),
                add_provider_open: (false).into(),
                session_explicitly_locked: (true).into()
            }
        ));
        assert!(!VaultClientPolicy::should_show_login_vault_picker(
            crate::ShouldShowLoginVaultPickerRequest {
                authenticated: (false).into(),
                local_vault_count: 2.into(),
                vault_selected: (true).into(),
                provider_setup_active: (false).into(),
                add_provider_open: (false).into(),
                session_explicitly_locked: (true).into()
            }
        ));
        assert!(!VaultClientPolicy::should_show_login_vault_picker(
            crate::ShouldShowLoginVaultPickerRequest {
                authenticated: (false).into(),
                local_vault_count: 2.into(),
                vault_selected: (false).into(),
                provider_setup_active: (true).into(),
                add_provider_open: (false).into(),
                session_explicitly_locked: (true).into()
            }
        ));
        assert!(!VaultClientPolicy::should_show_login_vault_picker(
            crate::ShouldShowLoginVaultPickerRequest {
                authenticated: (false).into(),
                local_vault_count: 2.into(),
                vault_selected: (false).into(),
                provider_setup_active: (false).into(),
                add_provider_open: (true).into(),
                session_explicitly_locked: (true).into()
            }
        ));
        assert!(!VaultClientPolicy::should_show_login_vault_picker(
            crate::ShouldShowLoginVaultPickerRequest {
                authenticated: (false).into(),
                local_vault_count: 2.into(),
                vault_selected: (false).into(),
                provider_setup_active: (false).into(),
                add_provider_open: (false).into(),
                session_explicitly_locked: (false).into()
            }
        ));
    }

    #[test]
    fn persisted_device_protection_status_is_parsed_once_in_core() {
        assert_eq!(
            DeviceProtectionStatus::from_persisted("word-pin"),
            Ok(DeviceProtectionStatus::DevicePassphrase)
        );
        assert_eq!(
            DeviceProtectionStatus::DevicePassphrase.as_str(),
            "word-pin"
        );
        assert_eq!(
            DeviceProtectionStatus::from_persisted("device-passphrase"),
            Err(InvalidDeviceProtectionStatus)
        );
        assert_eq!(
            DeviceProtectionStatus::from_persisted("passkey"),
            Ok(DeviceProtectionStatus::Passkey)
        );
        assert_eq!(
            DeviceProtectionStatus::from_persisted("pin"),
            Err(InvalidDeviceProtectionStatus)
        );
        assert_eq!(
            DeviceProtectionStatus::from_persisted("future"),
            Err(InvalidDeviceProtectionStatus)
        );
        for transient in [
            DeviceProtectionStatus::Loading,
            DeviceProtectionStatus::Unlocked,
            DeviceProtectionStatus::Error,
        ] {
            assert_eq!(
                DeviceProtectionStatus::from_persisted(transient.as_str()),
                Err(InvalidDeviceProtectionStatus)
            );
        }
        assert_eq!(DeviceProtectionStatus::Unlocked.as_str(), "unlocked");
        assert_eq!(DeviceProtectionStatus::Passkey as u32, 3);
        assert!(DeviceProtectionStatus::from_persisted("plaintext").is_err());
        assert_eq!(DeviceProtectionStatus::Unlocked as u32, 6);
        assert_eq!(DeviceProtectionStatus::Error as u32, 7);
        assert!(serde_json::from_str::<DeviceProtectionStatus>(r#""pin-setup""#).is_err());
    }

    #[test]
    fn secret_page_offset_moves_to_the_last_non_empty_page() {
        assert_eq!(
            usize::from(VaultClientPolicy::normalized_secret_page_offset(
                101.into(),
                150.into(),
                50.into()
            )),
            100
        );
        assert_eq!(
            usize::from(VaultClientPolicy::normalized_secret_page_offset(
                100.into(),
                100.into(),
                50.into()
            )),
            50
        );
        assert_eq!(
            usize::from(VaultClientPolicy::normalized_secret_page_offset(
                100.into(),
                50.into(),
                50.into()
            )),
            50
        );
        assert_eq!(
            usize::from(VaultClientPolicy::normalized_secret_page_offset(
                0.into(),
                50.into(),
                50.into()
            )),
            50
        );
        assert_eq!(
            usize::from(VaultClientPolicy::normalized_secret_page_offset(
                100.into(),
                100.into(),
                0.into()
            )),
            100
        );
    }
}

mod states;
pub use states::*;
mod requests;
pub use requests::*;
