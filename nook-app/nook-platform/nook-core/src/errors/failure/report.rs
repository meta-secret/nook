//! The message a failure shows and the record a host logs for it.
//!
//! A failure that names what to fix shows its own message: a refusal, a
//! rejected input, a sign-in or browser step, a provider draft gap, or a
//! provider answer whose status means a credential to renew. Any other
//! failure shows the message of the operation it stopped, and a flow shows
//! the message of the step that failed.

use std::borrow::Cow;
use std::fmt;

use nook_i18n::{CatalogApplication, SupportedAppLocale, TranslationKey, TranslationLookup};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tsify::Tsify;

use super::{InviteRefusal, NookFailure, Refusal};

/// A key the bundled catalog holds a message at.
#[derive(Clone, Debug, PartialEq, Eq, Tsify)]
#[tsify(type = "string")]
pub struct MessageKey(Cow<'static, str>);

impl MessageKey {
    /// The key of a built-in message.
    #[must_use]
    pub fn of(key: impl TranslationKey) -> Self {
        Self(Cow::Borrowed(key.as_str()))
    }

    /// Admit a key a host names, such as its operation's failure message.
    pub fn parse(key: &str) -> Result<Self, UnknownMessageKey> {
        match CatalogApplication::Full.lookup(SupportedAppLocale::English, key) {
            TranslationLookup::Found(_) => Ok(Self(Cow::Owned(key.to_owned()))),
            TranslationLookup::Missing | TranslationLookup::InvalidCatalog => {
                Err(UnknownMessageKey)
            }
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        let Self(key) = self;
        key
    }
}

impl Serialize for MessageKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for MessageKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        Self::parse(&key).map_err(D::Error::custom)
    }
}

/// The catalog holds no message at a key a host named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the translation catalog holds no message at this key")]
pub struct UnknownMessageKey;

/// Which message a failure shows.
pub(super) enum FailureMessage {
    /// Its own message names what to fix.
    Own(MessageKey),
    /// The message of the operation it stopped.
    Operation,
}

/// A failure, the message it shows, and the record a host logs: enum
/// variants, statuses, and catalog keys only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[tsify(into_wasm_abi)]
pub struct FailureReport {
    pub message_key: MessageKey,
    pub failure: NookFailure,
}

/// A host's request for the report of one failure of its operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[tsify(from_wasm_abi)]
pub struct FailureReportRequest {
    pub failure: NookFailure,
    /// The message of the operation the failure stopped.
    pub operation: MessageKey,
}

impl FailureReportRequest {
    #[must_use]
    pub fn report(self) -> FailureReport {
        self.failure.report(self.operation)
    }
}

/// Whether an invite can still be redeemed after a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum InviteContinuation {
    /// The invite expired or was used: only a new link helps.
    Ends,
    /// The same invite may be tried again.
    Retryable,
}

impl NookFailure {
    /// The message this failure shows, given the message of the operation
    /// it stopped, and the record a host logs.
    #[must_use]
    pub fn report(self, operation: MessageKey) -> FailureReport {
        let message_key = match self.message() {
            FailureMessage::Own(key) => key,
            FailureMessage::Operation => operation,
        };
        FailureReport {
            message_key,
            failure: self,
        }
    }

    fn message(&self) -> FailureMessage {
        match self {
            Self::Provider(failure) => failure.message(),
            Self::Refusal(refusal) => refusal.message(),
            Self::Validation(kind) => FailureMessage::Own(MessageKey::of(kind.translation_key())),
            Self::Engine(failure) => failure.message(),
            Self::Draft(gap) => FailureMessage::Own(MessageKey::of(gap.translation_key())),
            Self::Browser(failure) => failure.message(),
            Self::SignIn(failure) => failure.message(),
            Self::Flow(flow) => flow.source().message(),
            Self::LocalStore(_)
            | Self::Crypto(_)
            | Self::Format(_)
            | Self::Vault(_)
            | Self::Foreign(_) => FailureMessage::Operation,
        }
    }

    /// Whether the invite a failed join redeemed can be tried again.
    #[must_use]
    pub fn invite_continuation(&self) -> InviteContinuation {
        match self {
            Self::Refusal(Refusal::Invite(refusal)) => refusal.continuation(),
            Self::Flow(flow) => flow.source().invite_continuation(),
            Self::Refusal(
                Refusal::VaultFolderHoldsAnotherVault
                | Refusal::SentinelCeremonyRequired
                | Refusal::DeviceProtectionAuthorizationRequired
                | Refusal::PasswordImport(_)
                | Refusal::ProtonPassImport(_)
                | Refusal::Passkey(_),
            )
            | Self::Provider(_)
            | Self::Validation(_)
            | Self::LocalStore(_)
            | Self::Crypto(_)
            | Self::Format(_)
            | Self::Vault(_)
            | Self::Engine(_)
            | Self::Draft(_)
            | Self::Browser(_)
            | Self::SignIn(_)
            | Self::Foreign(_) => InviteContinuation::Retryable,
        }
    }
}

impl InviteRefusal {
    const fn continuation(self) -> InviteContinuation {
        match self {
            Self::Expired | Self::AlreadyUsed => InviteContinuation::Ends,
            Self::KeyringNotVisible
            | Self::NotPublished
            | Self::NotAccepted
            | Self::InstallationRemoved
            | Self::KeyInUse => InviteContinuation::Retryable,
        }
    }
}

impl fmt::Display for MessageKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}
