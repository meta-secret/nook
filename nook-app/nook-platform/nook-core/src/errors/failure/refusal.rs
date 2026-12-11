//! Refusals: the operation stopped for a reason the person can act on.

use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::NookFailure;
use super::report::{FailureMessage, MessageKey};
use crate::{PasskeyAuthenticatorError, PasswordManagerImportError, ProtonPassImportError};

/// Why an operation was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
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

impl Refusal {
    /// A refusal names what to fix. A passkey or Sentinel ceremony refusal
    /// shows its operation's message: the host runs the ceremony that
    /// resolves it, and the right words depend on that ceremony.
    pub(super) fn message(self) -> FailureMessage {
        match self {
            Self::Invite(refusal) => FailureMessage::Own(refusal.message_key()),
            Self::VaultFolderHoldsAnotherVault => FailureMessage::Own(MessageKey::of(
                keys::AuthStorageKey::VaultFolderHoldsAnotherVault,
            )),
            Self::DeviceProtectionAuthorizationRequired => FailureMessage::Own(MessageKey::of(
                keys::ErrorsKey::DeviceProtectionAuthorizationRequired,
            )),
            Self::PasswordImport(refusal) => {
                FailureMessage::Own(MessageKey::of(refusal.translation_key()))
            }
            Self::ProtonPassImport(refusal) => {
                FailureMessage::Own(MessageKey::of(refusal.translation_key()))
            }
            Self::SentinelCeremonyRequired | Self::Passkey(_) => FailureMessage::Operation,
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
    /// The identity log at the provider does not hold the issued invite yet.
    NotPublished,
    /// The identity log rejected, or did not keep, this device's join.
    NotAccepted,
    /// The identity log revoked this installation.
    InstallationRemoved,
    /// This browser's app key already holds another keyring, and one passkey
    /// holds one keyring.
    KeyInUse,
}

impl InviteRefusal {
    fn message_key(self) -> MessageKey {
        match self {
            Self::Expired => MessageKey::of(keys::JoinKey::InviteExpired),
            Self::AlreadyUsed => MessageKey::of(keys::JoinKey::InviteAlreadyUsed),
            Self::KeyringNotVisible => MessageKey::of(keys::JoinKey::InviteKeyringNotVisible),
            Self::NotPublished => MessageKey::of(keys::JoinKey::InviteNotPublished),
            Self::NotAccepted => MessageKey::of(keys::JoinKey::InviteNotAccepted),
            Self::InstallationRemoved => MessageKey::of(keys::JoinKey::InstallationRemoved),
            Self::KeyInUse => MessageKey::of(keys::ErrorsKey::IdentityJoinPasskeyInUse),
        }
    }
}

impl PasswordManagerImportError {
    /// Safe, actionable rejection for a CSV or KDBX import.
    #[must_use]
    pub const fn translation_key(&self) -> keys::PasswordImportKey {
        match self {
            Self::PasswordRequired => keys::PasswordImportKey::PasswordRequired,
            Self::UnlockFailed => keys::PasswordImportKey::InvalidPassword,
            Self::TooLarge => keys::PasswordImportKey::KdbxTooLarge,
            Self::CsvTooLarge => keys::PasswordImportKey::ExportTooLarge,
            Self::CostTooHigh => keys::PasswordImportKey::CostTooHigh,
            Self::Unsupported => keys::PasswordImportKey::UnsupportedProtection,
            Self::Invalid => keys::PasswordImportKey::InvalidExport,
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

impl ProtonPassImportRefusal {
    #[must_use]
    pub const fn translation_key(self) -> keys::PasswordImportKey {
        match self {
            Self::EncryptedExport => keys::PasswordImportKey::PasswordRequired,
            Self::InvalidPassword => keys::PasswordImportKey::InvalidPassword,
            Self::ExportTooLarge => keys::PasswordImportKey::ExportTooLarge,
            Self::UnsupportedEncryption => keys::PasswordImportKey::UnsupportedProtection,
            Self::MissingDataFile | Self::InvalidExport | Self::InvalidData => {
                keys::PasswordImportKey::InvalidExport
            }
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
            ProtonPassImportError::InvalidData(_) => Self::InvalidData,
        }
    }
}

impl ProtonPassImportError {
    /// Discard archive paths, JSON fragments and underlying parser errors.
    #[must_use]
    pub fn translation_key(&self) -> keys::PasswordImportKey {
        ProtonPassImportRefusal::from(self).translation_key()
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
}

impl From<&PasskeyAuthenticatorError> for PasskeyRefusal {
    fn from(error: &PasskeyAuthenticatorError) -> Self {
        match error {
            PasskeyAuthenticatorError::InvalidRequest(_) => Self::InvalidRequest,
            PasskeyAuthenticatorError::RpOriginMismatch => Self::RpOriginMismatch,
            PasskeyAuthenticatorError::UnsupportedAlgorithm => Self::UnsupportedAlgorithm,
            PasskeyAuthenticatorError::CredentialNotFound => Self::CredentialNotFound,
            PasskeyAuthenticatorError::AmbiguousCredential => Self::AmbiguousCredential,
            PasskeyAuthenticatorError::InvalidKeyMaterial => Self::InvalidKeyMaterial,
            PasskeyAuthenticatorError::SignatureCounterExhausted => Self::SignatureCounterExhausted,
            PasskeyAuthenticatorError::RandomnessUnavailable => Self::RandomnessUnavailable,
            PasskeyAuthenticatorError::Serialization => Self::Serialization,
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
    use serde::de::Error as _;
    use strum::IntoEnumIterator;

    use super::*;

    #[test]
    fn import_refusals_show_their_safe_message() {
        use PasswordManagerImportError as Database;
        use ProtonPassImportError as Proton;

        let operation = MessageKey::of(keys::AuthStorageKey::SyncFailed);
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
                NookFailure::from(&Proton::InvalidExport("archive/path.json".to_owned())),
                keys::PasswordImportKey::InvalidExport,
            ),
            (
                NookFailure::from(&Proton::InvalidData(serde_json::Error::custom(
                    "parser detail",
                ))),
                keys::PasswordImportKey::InvalidExport,
            ),
        ] {
            let report = failure.report(operation.clone());
            assert_eq!(report.message_key.as_str(), expected.as_str());
        }
    }

    #[test]
    fn a_proton_parser_message_never_reaches_the_failure() -> anyhow::Result<()> {
        let failure = NookFailure::from(&ProtonPassImportError::InvalidExport(
            "secret/path/in/archive.json".to_owned(),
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

    /// Where a passkey refusal comes from: the browser's ceremony, or one
    /// vault passkey authenticator error.
    enum PasskeySource {
        Ceremony,
        Authenticator(PasskeyAuthenticatorError),
    }

    /// One arm per refusal, so a new refusal does not compile until its
    /// source is stated here.
    fn passkey_source(refusal: PasskeyRefusal) -> PasskeySource {
        use PasskeyAuthenticatorError as Authenticator;

        match refusal {
            PasskeyRefusal::CeremonyNotAllowed | PasskeyRefusal::CeremonyBlocked => {
                PasskeySource::Ceremony
            }
            PasskeyRefusal::InvalidRequest => {
                PasskeySource::Authenticator(Authenticator::InvalidRequest("rp id"))
            }
            PasskeyRefusal::RpOriginMismatch => {
                PasskeySource::Authenticator(Authenticator::RpOriginMismatch)
            }
            PasskeyRefusal::UnsupportedAlgorithm => {
                PasskeySource::Authenticator(Authenticator::UnsupportedAlgorithm)
            }
            PasskeyRefusal::CredentialNotFound => {
                PasskeySource::Authenticator(Authenticator::CredentialNotFound)
            }
            PasskeyRefusal::AmbiguousCredential => {
                PasskeySource::Authenticator(Authenticator::AmbiguousCredential)
            }
            PasskeyRefusal::InvalidKeyMaterial => {
                PasskeySource::Authenticator(Authenticator::InvalidKeyMaterial)
            }
            PasskeyRefusal::SignatureCounterExhausted => {
                PasskeySource::Authenticator(Authenticator::SignatureCounterExhausted)
            }
            PasskeyRefusal::RandomnessUnavailable => {
                PasskeySource::Authenticator(Authenticator::RandomnessUnavailable)
            }
            PasskeyRefusal::Serialization => {
                PasskeySource::Authenticator(Authenticator::Serialization)
            }
        }
    }

    #[test]
    fn every_authenticator_error_keeps_its_passkey_refusal() {
        let operation = MessageKey::of(keys::DeviceProtectionKey::PasskeyUnlockNotAllowed);
        for refusal in PasskeyRefusal::iter() {
            let failure = NookFailure::Refusal(Refusal::Passkey(refusal));
            match passkey_source(refusal) {
                PasskeySource::Ceremony => {}
                PasskeySource::Authenticator(error) => {
                    assert_eq!(PasskeyRefusal::from(&error), refusal, "{error:?}");
                    assert_eq!(NookFailure::from(&error), failure, "{error:?}");
                }
            }
            // The host runs the ceremony that resolves a passkey refusal,
            // so it shows the operation's message.
            assert_eq!(failure.report(operation.clone()).message_key, operation);
        }
        assert_eq!(
            NookFailure::Refusal(Refusal::SentinelCeremonyRequired)
                .report(operation.clone())
                .message_key,
            operation
        );
    }

    /// The message each invite refusal shows, one arm per variant.
    fn invite_message(refusal: InviteRefusal) -> MessageKey {
        match refusal {
            InviteRefusal::Expired => MessageKey::of(keys::JoinKey::InviteExpired),
            InviteRefusal::AlreadyUsed => MessageKey::of(keys::JoinKey::InviteAlreadyUsed),
            InviteRefusal::KeyringNotVisible => {
                MessageKey::of(keys::JoinKey::InviteKeyringNotVisible)
            }
            InviteRefusal::NotPublished => MessageKey::of(keys::JoinKey::InviteNotPublished),
            InviteRefusal::NotAccepted => MessageKey::of(keys::JoinKey::InviteNotAccepted),
            InviteRefusal::InstallationRemoved => {
                MessageKey::of(keys::JoinKey::InstallationRemoved)
            }
            InviteRefusal::KeyInUse => MessageKey::of(keys::ErrorsKey::IdentityJoinPasskeyInUse),
        }
    }

    #[test]
    fn every_invite_refusal_shows_its_own_message() {
        let operation = MessageKey::of(keys::AuthStorageKey::SyncFailed);
        for refusal in InviteRefusal::iter() {
            let failure = NookFailure::Refusal(Refusal::Invite(refusal));
            assert_eq!(
                failure.report(operation.clone()).message_key,
                invite_message(refusal),
                "{refusal:?}"
            );
        }
    }
}
