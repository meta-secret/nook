//! Errors of keyring names, secret and passkey records, app inventories,
//! the companion extension, and release metadata become typed failures; a
//! wrapped domain error derives its own reason.

use nook_auth2::{PublicKeyringLabelError, PublicKeyringLabelErrorKind};

use super::super::{EngineFailure, EnginePrecondition, FormatFailure, NookFailure, VaultFailure};
use crate::format_history::FormatHistoryError;
use nook_companion_core::{
    CompanionPairingError, CompanionPairingErrorKind, ExtensionVaultEventLogResponseError,
    ImportedExtensionEventLogError, LoginObservationError, LoginObservationErrorKind,
};

use crate::{
    IdentityAppInventoryError, IdentityAppInventoryErrorKind, PasskeyDetailReadError,
    PasskeyDetailReadErrorKind, ProviderDraftMismatch, SecretHistoryError, SecretHistoryErrorKind,
    SentinelDeliveryNotPending, VaultHostPolicyError, VaultHostPolicyErrorKind,
};

impl From<&PublicKeyringLabelError> for NookFailure {
    fn from(error: &PublicKeyringLabelError) -> Self {
        Self::Vault(VaultFailure::KeyringLabel(
            PublicKeyringLabelErrorKind::from(error),
        ))
    }
}

impl From<&SecretHistoryError> for NookFailure {
    fn from(error: &SecretHistoryError) -> Self {
        Self::Vault(VaultFailure::SecretHistory(SecretHistoryErrorKind::from(
            error,
        )))
    }
}

impl From<&PasskeyDetailReadError> for NookFailure {
    fn from(error: &PasskeyDetailReadError) -> Self {
        match error {
            PasskeyDetailReadError::Vault(inner) => Self::from(inner),
            PasskeyDetailReadError::NotFound
            | PasskeyDetailReadError::WrongKind
            | PasskeyDetailReadError::ConflictingReplacements
            | PasskeyDetailReadError::BrokenLineage => Self::Vault(VaultFailure::PasskeyDetail(
                PasskeyDetailReadErrorKind::from(error),
            )),
        }
    }
}

impl From<&IdentityAppInventoryError> for NookFailure {
    fn from(error: &IdentityAppInventoryError) -> Self {
        match error {
            IdentityAppInventoryError::Event(inner) => Self::from(inner),
            IdentityAppInventoryError::Member(inner) => Self::from(inner),
            IdentityAppInventoryError::IncompleteHistory
            | IdentityAppInventoryError::UnlinkedVault => Self::Vault(
                VaultFailure::IdentityAppInventory(IdentityAppInventoryErrorKind::from(error)),
            ),
        }
    }
}

impl From<&CompanionPairingError> for NookFailure {
    fn from(error: &CompanionPairingError) -> Self {
        Self::Vault(VaultFailure::CompanionPairing(
            CompanionPairingErrorKind::from(error),
        ))
    }
}

impl From<&VaultHostPolicyError> for NookFailure {
    fn from(error: &VaultHostPolicyError) -> Self {
        Self::Vault(VaultFailure::VaultHost(VaultHostPolicyErrorKind::from(
            error,
        )))
    }
}

impl From<&LoginObservationError> for NookFailure {
    fn from(error: &LoginObservationError) -> Self {
        Self::Vault(VaultFailure::LoginObservation(
            LoginObservationErrorKind::from(error),
        ))
    }
}

impl From<&ImportedExtensionEventLogError> for NookFailure {
    fn from(ImportedExtensionEventLogError: &ImportedExtensionEventLogError) -> Self {
        Self::Vault(VaultFailure::ImportedExtensionEventLogInconsistent)
    }
}

impl From<&ExtensionVaultEventLogResponseError> for NookFailure {
    fn from(ExtensionVaultEventLogResponseError: &ExtensionVaultEventLogResponseError) -> Self {
        Self::Vault(VaultFailure::ExtensionEventLogMismatch)
    }
}

impl From<&SentinelDeliveryNotPending> for NookFailure {
    fn from(SentinelDeliveryNotPending: &SentinelDeliveryNotPending) -> Self {
        Self::Engine(EngineFailure::Precondition(
            EnginePrecondition::SentinelDeliveryNotPending,
        ))
    }
}

/// A draft operation for another provider's draft is a caller bug: the
/// engine got an argument it cannot take.
impl From<&ProviderDraftMismatch> for NookFailure {
    fn from(ProviderDraftMismatch: &ProviderDraftMismatch) -> Self {
        Self::Engine(EngineFailure::Input)
    }
}

/// Every format-history failure is bundled metadata that did not decode.
impl From<&FormatHistoryError> for NookFailure {
    fn from(error: &FormatHistoryError) -> Self {
        match error {
            FormatHistoryError::Json(_)
            | FormatHistoryError::Version(_)
            | FormatHistoryError::Order
            | FormatHistoryError::Description(_)
            | FormatHistoryError::Current(_) => Self::Format(FormatFailure::Decode),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EventError, EventErrorKind};

    #[test]
    fn record_errors_keep_their_kind_and_wrapped_reason() {
        for (failure, expected) in [
            (
                NookFailure::from(&PublicKeyringLabelError::TooLong),
                NookFailure::Vault(VaultFailure::KeyringLabel(
                    PublicKeyringLabelErrorKind::TooLong,
                )),
            ),
            (
                NookFailure::from(&IdentityAppInventoryError::Event(
                    EventError::IncompleteEventManifest,
                )),
                NookFailure::Vault(VaultFailure::Event(EventErrorKind::IncompleteEventManifest)),
            ),
            (
                NookFailure::from(&VaultHostPolicyError::InvalidUrl(
                    "https://user:secret@example.test".to_owned(),
                )),
                NookFailure::Vault(VaultFailure::VaultHost(
                    VaultHostPolicyErrorKind::InvalidUrl,
                )),
            ),
            (
                NookFailure::from(&SentinelDeliveryNotPending),
                NookFailure::Engine(EngineFailure::Precondition(
                    EnginePrecondition::SentinelDeliveryNotPending,
                )),
            ),
        ] {
            assert_eq!(failure, expected);
        }
    }
}
