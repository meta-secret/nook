#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use super::{ValidationError, ValidationResult, VaultType, wasm_bindgen};
use serde::{Deserialize, Serialize};

/// User intent at the boundary where a sync provider is first connected.
///
/// An empty provider may become a backup target for a vault the user is
/// creating, but it must never satisfy an explicit request to open a vault
/// that already exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumString)]
#[strum(serialize_all = "kebab-case")]
pub enum VaultConnectIntent {
    CreateNew,
    OpenExisting,
    AddSyncProvider,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown vault connect intent")]
pub struct UnknownVaultConnectIntent(#[from] strum::ParseError);

impl VaultConnectIntent {
    pub fn parse(value: &str) -> Result<Self, UnknownVaultConnectIntent> {
        Ok(value.parse()?)
    }

    #[must_use]
    pub const fn permits_empty_remote_genesis(self) -> bool {
        matches!(self, Self::CreateNew | Self::AddSyncProvider)
    }
}

/// Compile-time application capability presented to vault domain operations.
///
/// Production browser artifacts use exactly one of `Simple`, `Sentinel`, or
/// `Extension`. `UnifiedDevelopment` exists only for the local/test bundle and
/// is never emitted as a production web artifact.
#[wasm_bindgen]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default, strum::EnumString,
)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum VaultApplication {
    #[default]
    UnifiedDevelopment,
    Simple,
    Sentinel,
    Extension,
}

impl VaultApplication {
    pub fn parse(value: &str) -> ValidationResult<Self> {
        value
            .parse()
            .map_err(|_| ValidationError::UnknownVaultApplication {
                application: value.to_owned(),
            })
    }

    #[must_use]
    pub const fn permits_vault_type(self, vault_type: VaultType) -> bool {
        match self {
            Self::UnifiedDevelopment => true,
            Self::Simple | Self::Extension => matches!(vault_type, VaultType::Simple),
            Self::Sentinel => matches!(vault_type, VaultType::Sentinel),
        }
    }

    #[must_use]
    pub const fn is_simple(self) -> bool {
        matches!(self, Self::Simple)
    }

    #[must_use]
    pub const fn is_sentinel(self) -> bool {
        matches!(self, Self::Sentinel)
    }

    #[must_use]
    pub const fn supports_extension(self) -> bool {
        !self.is_sentinel()
    }

    pub fn validate_vault_type(self, vault_type: VaultType) -> ValidationResult<()> {
        if self.permits_vault_type(vault_type) {
            return Ok(());
        }
        Err(ValidationError::VaultApplicationTypeMismatch {
            application: match self {
                Self::UnifiedDevelopment => "unified-development".to_owned(),
                Self::Simple => "simple".to_owned(),
                Self::Sentinel => "sentinel".to_owned(),
                Self::Extension => "extension".to_owned(),
            },
            vault_type: match vault_type {
                VaultType::Simple => "simple".to_owned(),
                VaultType::Sentinel => "sentinel".to_owned(),
            },
        })
    }

    pub fn validate_session_access(self, vault_type: VaultType) -> ValidationResult<()> {
        self.validate_vault_type(vault_type)
    }

    pub fn validate_extension_approval(self, vault_type: VaultType) -> ValidationResult<()> {
        if vault_type == VaultType::Sentinel {
            return Err(ValidationError::SentinelExtensionForbidden);
        }
        self.validate_extension_keyring_approval()?;
        self.validate_session_access(vault_type)
    }

    /// Only the Simple app, or the unified development harness, adds the
    /// browser extension to a keyring: Sentinel never connects to it.
    pub fn validate_extension_keyring_approval(self) -> ValidationResult<()> {
        match self {
            Self::Simple | Self::UnifiedDevelopment => Ok(()),
            Self::Sentinel => Err(ValidationError::ExtensionApprovalApplicationForbidden {
                application: "sentinel".to_owned(),
            }),
            Self::Extension => Err(ValidationError::ExtensionApprovalApplicationForbidden {
                application: "extension".to_owned(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_applications_accept_only_their_vault_type() {
        assert!(
            VaultApplication::Simple
                .validate_session_access(VaultType::Simple)
                .is_ok()
        );
        assert!(
            VaultApplication::Sentinel
                .validate_session_access(VaultType::Sentinel)
                .is_ok()
        );
        assert!(
            VaultApplication::Extension
                .validate_session_access(VaultType::Simple)
                .is_ok()
        );
        assert_eq!(
            VaultApplication::Simple.validate_session_access(VaultType::Sentinel),
            Err(ValidationError::VaultApplicationTypeMismatch {
                application: "simple".to_owned(),
                vault_type: "sentinel".to_owned(),
            })
        );
        assert_eq!(
            VaultApplication::Sentinel.validate_session_access(VaultType::Simple),
            Err(ValidationError::VaultApplicationTypeMismatch {
                application: "sentinel".to_owned(),
                vault_type: "simple".to_owned(),
            })
        );
        assert_eq!(
            VaultApplication::Extension.validate_session_access(VaultType::Sentinel),
            Err(ValidationError::VaultApplicationTypeMismatch {
                application: "extension".to_owned(),
                vault_type: "sentinel".to_owned(),
            })
        );
    }

    #[test]
    fn application_capabilities_are_owned_by_the_application_enum() {
        assert!(VaultApplication::Simple.is_simple());
        assert!(!VaultApplication::Simple.is_sentinel());
        assert!(VaultApplication::Simple.supports_extension());

        assert!(!VaultApplication::Sentinel.is_simple());
        assert!(VaultApplication::Sentinel.is_sentinel());
        assert!(!VaultApplication::Sentinel.supports_extension());

        assert!(VaultApplication::UnifiedDevelopment.supports_extension());
        assert!(VaultApplication::Extension.supports_extension());
    }

    #[test]
    fn unknown_vault_intent_does_not_echo_the_input() {
        assert!(
            matches!(VaultConnectIntent::parse("sensitive-input"), Err(error)
            if error.to_string() == "unknown vault connect intent" && !format!("{error:?}").contains("sensitive-input"))
        );
    }

    #[test]
    fn existing_vault_intent_rejects_empty_remote_genesis() {
        assert!(VaultConnectIntent::CreateNew.permits_empty_remote_genesis());
        assert!(VaultConnectIntent::AddSyncProvider.permits_empty_remote_genesis());
        assert!(!VaultConnectIntent::OpenExisting.permits_empty_remote_genesis());
        assert_eq!(
            VaultConnectIntent::parse("open-existing"),
            Ok(VaultConnectIntent::OpenExisting)
        );
    }

    #[test]
    fn legacy_migration_application_is_not_supported() {
        assert_eq!(
            VaultApplication::parse("legacy-migration"),
            Err(ValidationError::UnknownVaultApplication {
                application: "legacy-migration".to_owned(),
            })
        );
    }

    #[test]
    fn extension_approval_is_forbidden_for_sentinel() {
        assert!(
            VaultApplication::Simple
                .validate_extension_approval(VaultType::Simple)
                .is_ok()
        );
        assert_eq!(
            VaultApplication::Sentinel.validate_extension_approval(VaultType::Sentinel),
            Err(ValidationError::SentinelExtensionForbidden)
        );
        assert_eq!(
            VaultApplication::Extension.validate_extension_approval(VaultType::Simple),
            Err(ValidationError::ExtensionApprovalApplicationForbidden {
                application: "extension".to_owned(),
            })
        );
    }

    #[test]
    fn only_the_simple_app_adds_the_extension_to_a_keyring() {
        for allowed in [
            VaultApplication::Simple,
            VaultApplication::UnifiedDevelopment,
        ] {
            assert!(allowed.validate_extension_keyring_approval().is_ok());
        }
        for (refused, name) in [
            (VaultApplication::Sentinel, "sentinel"),
            (VaultApplication::Extension, "extension"),
        ] {
            assert_eq!(
                refused.validate_extension_keyring_approval(),
                Err(ValidationError::ExtensionApprovalApplicationForbidden {
                    application: name.to_owned(),
                })
            );
        }
    }
}
