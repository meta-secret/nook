//! Refusals: the operation stopped for a reason the person can act on.

use nook_i18n::keys::{self, PasswordImportKey};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::NookFailure;
use super::report::{FailureMessage, MessageKey};
use crate::{PasskeyAuthenticatorError, PasswordManagerImportError, ProtonPassImportError};

/// Why an operation was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum Refusal {
    /// An invite cannot be redeemed here.
    Invite(InviteRefusal),
    /// A vault's folder on a provider holds another vault's events.
    VaultFolderHoldsAnotherVault,
    /// A Sentinel vault opens only through its opened-share ceremony.
    SentinelCeremonyRequired,
    /// This device must authorize its protected key first.
    DeviceProtectionAuthorizationRequired,
    /// A CSV or KDBX password-manager export was refused.
    PasswordImport(PasswordManagerImportError),
    /// A Proton Pass export was refused.
    ProtonPassImport(ProtonPassImportRefusal),
    /// A passkey ceremony or the vault's passkey authenticator refused.
    Passkey(PasskeyRefusal),
}

impl From<Refusal> for FailureMessage {
    /// A refusal names what to fix. A passkey or Sentinel ceremony refusal
    /// shows its operation's message: the host runs the ceremony that
    /// resolves it, and the right words depend on that ceremony.
    fn from(failure: Refusal) -> Self {
        match failure {
            Refusal::Invite(refusal) => Self::Own(MessageKey::from(refusal)),
            Refusal::VaultFolderHoldsAnotherVault => Self::Own(MessageKey::from(
                keys::AuthStorageKey::VaultFolderHoldsAnotherVault,
            )),
            Refusal::DeviceProtectionAuthorizationRequired => Self::Own(MessageKey::from(
                keys::ErrorsKey::DeviceProtectionAuthorizationRequired,
            )),
            Refusal::PasswordImport(refusal) => {
                Self::Own(MessageKey::from(PasswordImportKey::from(refusal)))
            }
            Refusal::ProtonPassImport(refusal) => {
                Self::Own(MessageKey::from(PasswordImportKey::from(refusal)))
            }
            Refusal::SentinelCeremonyRequired | Refusal::Passkey(_) => Self::Operation,
        }
    }
}

/// Why an invite cannot be redeemed here.
#[cfg_attr(test, derive(strum::EnumIter))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum InviteRefusal {
    /// The joining client rejected the invite after its signed expiry.
    Expired,
    /// Another installation has already redeemed this one-time invite.
    AlreadyUsed,
    /// The joining account cannot see the shared keyring at the provider.
    KeyringNotVisible,
    /// The keyring log at the provider does not hold the issued invite yet.
    NotPublished,
    /// The keyring log rejected, or did not keep, this device's join.
    NotAccepted,
    /// The keyring log revoked this installation.
    InstallationRemoved,
    /// This browser's app key already holds another keyring, and one passkey
    /// holds one keyring.
    KeyInUse,
}

impl From<InviteRefusal> for MessageKey {
    fn from(reason: InviteRefusal) -> Self {
        match reason {
            InviteRefusal::Expired => Self::from(keys::JoinKey::InviteExpired),
            InviteRefusal::AlreadyUsed => Self::from(keys::JoinKey::InviteAlreadyUsed),
            InviteRefusal::KeyringNotVisible => Self::from(keys::JoinKey::InviteKeyringNotVisible),
            InviteRefusal::NotPublished => Self::from(keys::JoinKey::InviteNotPublished),
            InviteRefusal::NotAccepted => Self::from(keys::JoinKey::InviteNotAccepted),
            InviteRefusal::InstallationRemoved => Self::from(keys::JoinKey::InstallationRemoved),
            InviteRefusal::KeyInUse => Self::from(keys::ErrorsKey::IdentityJoinPasskeyInUse),
        }
    }
}

impl From<PasswordManagerImportError> for PasswordImportKey {
    /// Safe, actionable rejection for a CSV or KDBX import.
    fn from(reason: PasswordManagerImportError) -> Self {
        match reason {
            PasswordManagerImportError::PasswordRequired => Self::PasswordRequired,
            PasswordManagerImportError::UnlockFailed => Self::InvalidPassword,
            PasswordManagerImportError::TooLarge => Self::KdbxTooLarge,
            PasswordManagerImportError::CsvTooLarge => Self::ExportTooLarge,
            PasswordManagerImportError::CostTooHigh => Self::CostTooHigh,
            PasswordManagerImportError::Unsupported => Self::UnsupportedProtection,
            PasswordManagerImportError::Invalid => Self::InvalidExport,
        }
    }
}

impl From<&PasswordManagerImportError> for NookFailure {
    fn from(error: &PasswordManagerImportError) -> Self {
        Self::Refusal(Refusal::PasswordImport(*error))
    }
}

/// Why a Proton Pass export was refused, without archive paths, JSON
/// fragments, or parser errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum ProtonPassImportRefusal {
    ExportTooLarge,
    EncryptedExport,
    InvalidPassword,
    UnsupportedEncryption,
    MissingDataFile,
    InvalidExport,
    InvalidData,
}

impl From<ProtonPassImportRefusal> for PasswordImportKey {
    fn from(reason: ProtonPassImportRefusal) -> Self {
        match reason {
            ProtonPassImportRefusal::EncryptedExport => Self::PasswordRequired,
            ProtonPassImportRefusal::InvalidPassword => Self::InvalidPassword,
            ProtonPassImportRefusal::ExportTooLarge => Self::ExportTooLarge,
            ProtonPassImportRefusal::UnsupportedEncryption => Self::UnsupportedProtection,
            ProtonPassImportRefusal::MissingDataFile
            | ProtonPassImportRefusal::InvalidExport
            | ProtonPassImportRefusal::InvalidData => Self::InvalidExport,
        }
    }
}

impl From<&ProtonPassImportError> for ProtonPassImportRefusal {
    fn from(error: &ProtonPassImportError) -> Self {
        match error {
            ProtonPassImportError::ExportTooLarge => Self::ExportTooLarge,
            ProtonPassImportError::EncryptedExport => Self::EncryptedExport,
            ProtonPassImportError::InvalidPassword => Self::InvalidPassword,
            ProtonPassImportError::UnsupportedEncryption => Self::UnsupportedEncryption,
            ProtonPassImportError::MissingDataFile => Self::MissingDataFile,
            ProtonPassImportError::InvalidExport(_) => Self::InvalidExport,
            ProtonPassImportError::InvalidData => Self::InvalidData,
        }
    }
}

impl From<&ProtonPassImportError> for PasswordImportKey {
    /// Discard archive paths, JSON fragments and underlying parser errors.
    fn from(reason: &ProtonPassImportError) -> Self {
        Self::from(ProtonPassImportRefusal::from(reason))
    }
}

impl From<&ProtonPassImportError> for NookFailure {
    fn from(error: &ProtonPassImportError) -> Self {
        Self::Refusal(Refusal::ProtonPassImport(ProtonPassImportRefusal::from(
            error,
        )))
    }
}

/// Why a passkey ceremony, or the vault's passkey authenticator, refused.
#[cfg_attr(test, derive(strum::EnumIter))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum PasskeyRefusal {
    /// The browser ended the ceremony with `NotAllowedError`: cancelled,
    /// timed out, refused by policy, or no credential was available.
    CeremonyNotAllowed,
    /// The browser blocked the ceremony with `SecurityError`.
    CeremonyBlocked,
    /// The `WebAuthn` request is malformed.
    InvalidRequest,
    /// The relying party does not match the request origin.
    RpOriginMismatch,
    /// The relying party does not offer ES256.
    UnsupportedAlgorithm,
    /// No matching passkey is available.
    CredentialNotFound,
    /// More than one discoverable passkey matches.
    AmbiguousCredential,
    /// The stored passkey key material is invalid.
    InvalidKeyMaterial,
    /// The passkey signature counter is exhausted.
    SignatureCounterExhausted,
    /// No randomness was available.
    RandomnessUnavailable,
    /// The passkey could not be serialized.
    Serialization,
    /// This browser or profile offers no passkeys, or the page is not a
    /// secure context.
    Unavailable,
    /// The passkey did not return the PRF output the vault needs.
    PrfUnavailable,
    /// The ceremony was aborted (`AbortError`), or ended without a credential.
    CeremonyAborted,
    /// The authenticator already holds an excluded credential
    /// (`InvalidStateError`).
    CredentialExcluded,
    /// The authenticator supports none of the requested options
    /// (`NotSupportedError`).
    CeremonyUnsupported,
    /// The authenticator cannot meet a required option (`ConstraintError`).
    CeremonyConstraint,
    /// The authenticator failed for a reason it does not report
    /// (`UnknownError`).
    AuthenticatorFailed,
}

impl From<&PasskeyAuthenticatorError> for PasskeyRefusal {
    fn from(error: &PasskeyAuthenticatorError) -> Self {
        match error {
            PasskeyAuthenticatorError::InvalidRequest(_)
            | PasskeyAuthenticatorError::RequestEncoding { .. }
            | PasskeyAuthenticatorError::Origin(_)
            | PasskeyAuthenticatorError::CredentialLength(_) => Self::InvalidRequest,
            PasskeyAuthenticatorError::RpOriginMismatch => Self::RpOriginMismatch,
            PasskeyAuthenticatorError::UnsupportedAlgorithm => Self::UnsupportedAlgorithm,
            PasskeyAuthenticatorError::CredentialNotFound => Self::CredentialNotFound,
            PasskeyAuthenticatorError::AmbiguousCredential => Self::AmbiguousCredential,
            PasskeyAuthenticatorError::InvalidKeyMaterial(_)
            | PasskeyAuthenticatorError::Credential(_) => Self::InvalidKeyMaterial,
            PasskeyAuthenticatorError::SignatureCounterExhausted => Self::SignatureCounterExhausted,
            PasskeyAuthenticatorError::RandomnessUnavailable(_) => Self::RandomnessUnavailable,
            PasskeyAuthenticatorError::Serialization(_) => Self::Serialization,
        }
    }
}

impl From<&PasskeyAuthenticatorError> for NookFailure {
    fn from(error: &PasskeyAuthenticatorError) -> Self {
        Self::Refusal(Refusal::Passkey(PasskeyRefusal::from(error)))
    }
}

#[cfg(test)]
mod tests {
    use strum::IntoEnumIterator;

    use super::*;
    use crate::proton_pass_import::ProtonPassExportError;

    #[test]
    fn import_refusals_show_their_safe_message() {
        use PasswordManagerImportError as Database;
        use ProtonPassImportError as Proton;

        let operation = MessageKey::from(keys::AuthStorageKey::SyncFailed);
        for (failure, expected) in [
            (
                NookFailure::from(&Database::PasswordRequired),
                keys::PasswordImportKey::PasswordRequired,
            ),
            (
                NookFailure::from(&Database::UnlockFailed),
                keys::PasswordImportKey::InvalidPassword,
            ),
            (
                NookFailure::from(&Database::TooLarge),
                keys::PasswordImportKey::KdbxTooLarge,
            ),
            (
                NookFailure::from(&Database::CsvTooLarge),
                keys::PasswordImportKey::ExportTooLarge,
            ),
            (
                NookFailure::from(&Database::CostTooHigh),
                keys::PasswordImportKey::CostTooHigh,
            ),
            (
                NookFailure::from(&Database::Unsupported),
                keys::PasswordImportKey::UnsupportedProtection,
            ),
            (
                NookFailure::from(&Database::Invalid),
                keys::PasswordImportKey::InvalidExport,
            ),
            (
                NookFailure::from(&Proton::EncryptedExport),
                keys::PasswordImportKey::PasswordRequired,
            ),
            (
                NookFailure::from(&Proton::InvalidPassword),
                keys::PasswordImportKey::InvalidPassword,
            ),
            (
                NookFailure::from(&Proton::ExportTooLarge),
                keys::PasswordImportKey::ExportTooLarge,
            ),
            (
                NookFailure::from(&Proton::UnsupportedEncryption),
                keys::PasswordImportKey::UnsupportedProtection,
            ),
            (
                NookFailure::from(&Proton::MissingDataFile),
                keys::PasswordImportKey::InvalidExport,
            ),
            (
                NookFailure::from(&Proton::InvalidExport(
                    ProtonPassExportError::AmbiguousDataFiles,
                )),
                keys::PasswordImportKey::InvalidExport,
            ),
            (
                NookFailure::from(&Proton::InvalidData),
                keys::PasswordImportKey::InvalidExport,
            ),
        ] {
            let report = failure.report(operation.clone());
            assert_eq!(report.message_key, MessageKey::from(expected));
        }
    }

    #[test]
    fn a_proton_export_refusal_omits_the_internal_reason() -> anyhow::Result<()> {
        let failure = NookFailure::from(&ProtonPassImportError::InvalidExport(
            ProtonPassExportError::InvalidContents,
        ));
        assert_eq!(
            serde_json::to_value(&failure)?,
            serde_json::json!({
                "kind": "refusal",
                "detail": {"kind": "protonPassImport", "detail": "invalidExport"},
            })
        );
        Ok(())
    }

    #[test]
    fn every_authenticator_error_keeps_its_passkey_refusal() {
        use crate::secrets::passkey_authenticator::{PasskeyKeyError, PasskeySerializationError};
        use crate::{SecretPayloadError, VaultYamlError};
        use PasskeyAuthenticatorError as Authenticator;
        use PasskeyRefusal as Refused;
        use coset::CoseError;
        use getrandom::Error as RandomError;
        use nook_event_log::Base64EncodingError;
        use url::ParseError;
        let Err(overflow) = u16::try_from(usize::MAX) else {
            panic!("expected a credential length overflow");
        };
        for (error, refusal) in [
            (
                Authenticator::InvalidRequest(crate::PasskeyRequestField::RelyingPartyPublicSuffix),
                Refused::InvalidRequest,
            ),
            (
                Authenticator::RequestEncoding {
                    field: crate::PasskeyRequestField::Challenge,
                    source: Base64EncodingError::InvalidCharacter,
                },
                Refused::InvalidRequest,
            ),
            (
                Authenticator::Origin(ParseError::EmptyHost),
                Refused::InvalidRequest,
            ),
            (
                Authenticator::CredentialLength(overflow),
                Refused::InvalidRequest,
            ),
            (Authenticator::RpOriginMismatch, Refused::RpOriginMismatch),
            (
                Authenticator::UnsupportedAlgorithm,
                Refused::UnsupportedAlgorithm,
            ),
            (
                Authenticator::CredentialNotFound,
                Refused::CredentialNotFound,
            ),
            (
                Authenticator::AmbiguousCredential,
                Refused::AmbiguousCredential,
            ),
            (
                Authenticator::InvalidKeyMaterial(PasskeyKeyError::Mismatch),
                Refused::InvalidKeyMaterial,
            ),
            (
                Authenticator::Credential(SecretPayloadError::InvalidPasskeyYaml(
                    VaultYamlError::Malformed,
                )),
                Refused::InvalidKeyMaterial,
            ),
            (
                Authenticator::SignatureCounterExhausted,
                Refused::SignatureCounterExhausted,
            ),
            (
                Authenticator::RandomnessUnavailable(RandomError::UNSUPPORTED),
                Refused::RandomnessUnavailable,
            ),
            (
                Authenticator::Serialization(PasskeySerializationError::PublicKey(
                    CoseError::EncodeFailed,
                )),
                Refused::Serialization,
            ),
        ] {
            assert_eq!(
                NookFailure::from(&error),
                NookFailure::Refusal(Refusal::Passkey(refusal))
            );
        }
    }

    #[test]
    fn passkey_and_sentinel_ceremonies_keep_their_operation_message() {
        let operation = MessageKey::from(keys::DeviceProtectionKey::PasskeyUnlockNotAllowed);
        for refusal in PasskeyRefusal::iter() {
            let failure = NookFailure::Refusal(Refusal::Passkey(refusal));
            assert_eq!(failure.report(operation.clone()).message_key, operation);
        }
        assert_eq!(
            NookFailure::Refusal(Refusal::SentinelCeremonyRequired)
                .report(operation.clone())
                .message_key,
            operation
        );
    }

    #[test]
    fn every_invite_refusal_has_its_own_translated_guidance() {
        let operation = MessageKey::from(keys::AuthStorageKey::SyncFailed);
        for refusal in InviteRefusal::iter() {
            let failure = NookFailure::Refusal(Refusal::Invite(refusal));
            let report = failure.report(operation.clone());
            assert_ne!(report.message_key, operation, "{refusal:?}");
            report.message_key.assert_translated();
        }
    }
}
