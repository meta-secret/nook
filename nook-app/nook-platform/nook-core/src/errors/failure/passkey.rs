//! Public guidance for the passkey ceremony a person just attempted.
//! The browser address selects blocked-ceremony guidance only. It never
//! alters the relying-party identifier or enters the failure record.

use std::net::Ipv4Addr;

use nook_i18n::keys::DeviceProtectionKey as Key;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::{MessageKey, NookFailure, PasskeyRefusal, Refusal};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum PasskeyAction {
    Create,
    Recover,
    Unlock,
}

#[derive(Deserialize)]
#[serde(from = "String")]
enum CeremonyHost {
    LoopbackAddress,
    Other,
}

impl From<String> for CeremonyHost {
    fn from(hostname: String) -> Self {
        match hostname.as_str() {
            "[::1]" => Self::LoopbackAddress,
            host => match host.parse::<Ipv4Addr>() {
                Ok(address) if address.is_loopback() => Self::LoopbackAddress,
                Ok(_) | Err(_) => Self::Other,
            },
        }
    }
}

#[derive(Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeyFailureRequest {
    action: PasskeyAction,
    #[tsify(type = "string")]
    hostname: CeremonyHost,
    failure: NookFailure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum PasskeyDisposition {
    NotAllowed,
    Unchanged,
}

#[derive(Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyFailureReport {
    pub message_key: MessageKey,
    pub disposition: PasskeyDisposition,
}

impl PasskeyFailureRequest {
    /// Extension setup has its own cancellation guidance. It shares the
    /// same capability checks with the vault apps.
    #[must_use]
    pub fn extension_report(self) -> PasskeyFailureReport {
        use nook_i18n::keys::ExtensionKey;
        let action = self.action;
        let mut report = PasskeyFailureReport::from(self);
        if let PasskeyDisposition::NotAllowed = report.disposition {
            report.message_key = MessageKey::from(match action {
                PasskeyAction::Create => ExtensionKey::DeviceSetupPasskeyCreateNotAllowed,
                PasskeyAction::Recover => ExtensionKey::DeviceSetupPasskeyUseNotAllowed,
                PasskeyAction::Unlock => ExtensionKey::DeviceSetupPasskeyUnlockNotAllowed,
            });
        }
        report
    }
}

impl From<PasskeyFailureRequest> for PasskeyFailureReport {
    fn from(request: PasskeyFailureRequest) -> Self {
        let NookFailure::Refusal(Refusal::Passkey(refusal)) = request.failure.primary_cause()
        else {
            let message_key = request
                .failure
                .report(MessageKey::from(Key::from(request.action)))
                .message_key;
            return Self {
                message_key,
                disposition: PasskeyDisposition::Unchanged,
            };
        };
        let key = match refusal {
            PasskeyRefusal::CeremonyBlocked => match request.hostname {
                CeremonyHost::LoopbackAddress => Key::PasskeyBlockedLoopback,
                CeremonyHost::Other => Key::PasskeyBlocked,
            },
            PasskeyRefusal::CeremonyNotAllowed => match request.action {
                PasskeyAction::Create => Key::PasskeyCreateNotAllowed,
                PasskeyAction::Recover => Key::PasskeyRecoveryNotAllowed,
                PasskeyAction::Unlock => Key::PasskeyUnlockNotAllowed,
            },
            PasskeyRefusal::Unavailable | PasskeyRefusal::PrfUnavailable => {
                Key::PasskeyUnlockUnavailable
            }
            PasskeyRefusal::InvalidRequest
            | PasskeyRefusal::RpOriginMismatch
            | PasskeyRefusal::UnsupportedAlgorithm
            | PasskeyRefusal::CredentialNotFound
            | PasskeyRefusal::AmbiguousCredential
            | PasskeyRefusal::InvalidKeyMaterial
            | PasskeyRefusal::SignatureCounterExhausted
            | PasskeyRefusal::RandomnessUnavailable
            | PasskeyRefusal::Serialization
            | PasskeyRefusal::CeremonyAborted
            | PasskeyRefusal::CredentialExcluded
            | PasskeyRefusal::CeremonyUnsupported
            | PasskeyRefusal::CeremonyConstraint
            | PasskeyRefusal::AuthenticatorFailed => Key::from(request.action),
        };
        let disposition = if let PasskeyRefusal::CeremonyNotAllowed = refusal {
            PasskeyDisposition::NotAllowed
        } else {
            PasskeyDisposition::Unchanged
        };
        Self {
            message_key: MessageKey::from(key),
            disposition,
        }
    }
}

impl From<PasskeyAction> for Key {
    fn from(action: PasskeyAction) -> Self {
        match action {
            PasskeyAction::Create => Self::PasskeyCreateFailed,
            PasskeyAction::Recover => Self::PasskeyUseFailed,
            PasskeyAction::Unlock => Self::PasskeyUnlockFailed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strum::IntoEnumIterator;

    #[test]
    fn extension_setup_selects_its_own_cancellation_guidance() {
        use nook_i18n::keys::ExtensionKey;
        for (action, key) in [
            (
                PasskeyAction::Create,
                ExtensionKey::DeviceSetupPasskeyCreateNotAllowed,
            ),
            (
                PasskeyAction::Recover,
                ExtensionKey::DeviceSetupPasskeyUseNotAllowed,
            ),
            (
                PasskeyAction::Unlock,
                ExtensionKey::DeviceSetupPasskeyUnlockNotAllowed,
            ),
        ] {
            let report = PasskeyFailureRequest {
                action,
                hostname: CeremonyHost::Other,
                failure: NookFailure::Refusal(Refusal::Passkey(PasskeyRefusal::CeremonyNotAllowed)),
            }
            .extension_report();
            assert_eq!(report.disposition, PasskeyDisposition::NotAllowed);
            assert_eq!(report.message_key, MessageKey::from(key));
        }
    }

    #[test]
    fn a_failed_passkey_ceremony_never_changes_the_protection_method() {
        for action in [
            PasskeyAction::Create,
            PasskeyAction::Recover,
            PasskeyAction::Unlock,
        ] {
            for refusal in PasskeyRefusal::iter() {
                let report = PasskeyFailureReport::from(PasskeyFailureRequest {
                    action,
                    hostname: CeremonyHost::Other,
                    failure: NookFailure::Refusal(Refusal::Passkey(refusal)),
                });
                assert_eq!(
                    report.disposition == PasskeyDisposition::NotAllowed,
                    refusal == PasskeyRefusal::CeremonyNotAllowed
                );
                if matches!(
                    refusal,
                    PasskeyRefusal::Unavailable | PasskeyRefusal::PrfUnavailable
                ) {
                    assert_eq!(report.disposition, PasskeyDisposition::Unchanged);
                    assert_eq!(
                        report.message_key,
                        MessageKey::from(Key::PasskeyUnlockUnavailable)
                    );
                }
            }
        }
    }

    #[test]
    fn missing_support_and_cancellation_report_the_relevant_guidance() {
        for (action, refusal, key) in [
            (
                PasskeyAction::Create,
                PasskeyRefusal::Unavailable,
                Key::PasskeyUnlockUnavailable,
            ),
            (
                PasskeyAction::Recover,
                PasskeyRefusal::Unavailable,
                Key::PasskeyUnlockUnavailable,
            ),
            (
                PasskeyAction::Unlock,
                PasskeyRefusal::Unavailable,
                Key::PasskeyUnlockUnavailable,
            ),
            (
                PasskeyAction::Create,
                PasskeyRefusal::PrfUnavailable,
                Key::PasskeyUnlockUnavailable,
            ),
            (
                PasskeyAction::Recover,
                PasskeyRefusal::PrfUnavailable,
                Key::PasskeyUnlockUnavailable,
            ),
            (
                PasskeyAction::Unlock,
                PasskeyRefusal::PrfUnavailable,
                Key::PasskeyUnlockUnavailable,
            ),
            (
                PasskeyAction::Create,
                PasskeyRefusal::CeremonyNotAllowed,
                Key::PasskeyCreateNotAllowed,
            ),
            (
                PasskeyAction::Recover,
                PasskeyRefusal::CeremonyNotAllowed,
                Key::PasskeyRecoveryNotAllowed,
            ),
            (
                PasskeyAction::Unlock,
                PasskeyRefusal::CeremonyNotAllowed,
                Key::PasskeyUnlockNotAllowed,
            ),
        ] {
            let report = PasskeyFailureReport::from(PasskeyFailureRequest {
                action,
                hostname: CeremonyHost::Other,
                failure: NookFailure::Refusal(Refusal::Passkey(refusal)),
            });
            assert_eq!(report.message_key, MessageKey::from(key));
        }
    }

    #[test]
    fn blocked_ceremony_guidance_recognizes_only_loopback_addresses() -> serde_json::Result<()> {
        for (hostname, key) in [
            ("127.0.0.1", Key::PasskeyBlockedLoopback),
            ("127.1.2.3", Key::PasskeyBlockedLoopback),
            ("[::1]", Key::PasskeyBlockedLoopback),
            ("localhost", Key::PasskeyBlocked),
            ("127.0.0.1.example", Key::PasskeyBlocked),
            ("nook.example", Key::PasskeyBlocked),
        ] {
            let report = PasskeyFailureReport::from(PasskeyFailureRequest {
                action: PasskeyAction::Unlock,
                hostname: CeremonyHost::from(hostname.to_owned()),
                failure: NookFailure::Refusal(Refusal::Passkey(PasskeyRefusal::CeremonyBlocked)),
            });
            assert_eq!(report.message_key, MessageKey::from(key));
            assert_eq!(report.disposition, PasskeyDisposition::Unchanged);
            assert!(!serde_json::to_string(&report)?.contains(hostname));
        }
        Ok(())
    }
}
