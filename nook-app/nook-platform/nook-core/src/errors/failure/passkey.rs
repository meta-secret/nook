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
    OfferPin,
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
    /// same capability checks and PIN eligibility with the vault apps.
    #[must_use]
    pub fn extension_report(self) -> PasskeyFailureReport {
        use nook_i18n::keys::ExtensionKey;
        let action = self.action;
        let mut report = self.report();
        if let PasskeyDisposition::NotAllowed = report.disposition {
            report.message_key = MessageKey::of(match action {
                PasskeyAction::Create => ExtensionKey::DeviceSetupPasskeyCreateNotAllowed,
                PasskeyAction::Recover => ExtensionKey::DeviceSetupPasskeyUseNotAllowed,
                PasskeyAction::Unlock => ExtensionKey::DeviceSetupPasskeyUnlockNotAllowed,
            });
        }
        report
    }

    #[must_use]
    pub fn report(self) -> PasskeyFailureReport {
        let NookFailure::Refusal(Refusal::Passkey(refusal)) = self.failure.primary_cause() else {
            let message_key = self
                .failure
                .report(MessageKey::of(self.action.failed()))
                .message_key;
            return PasskeyFailureReport {
                message_key,
                disposition: PasskeyDisposition::Unchanged,
            };
        };
        let key = match refusal {
            PasskeyRefusal::CeremonyBlocked => match self.hostname {
                CeremonyHost::LoopbackAddress => Key::PasskeyBlockedLoopback,
                CeremonyHost::Other => Key::PasskeyBlocked,
            },
            PasskeyRefusal::CeremonyNotAllowed => match self.action {
                PasskeyAction::Create => Key::PasskeyCreateNotAllowed,
                PasskeyAction::Recover => Key::PasskeyRecoveryNotAllowed,
                PasskeyAction::Unlock => Key::PasskeyUnlockNotAllowed,
            },
            PasskeyRefusal::Unavailable => match self.action {
                PasskeyAction::Create => Key::PasskeyUnavailablePinFallbackReady,
                PasskeyAction::Recover => Key::RecoveryPasskeyUnavailablePinFallbackReady,
                PasskeyAction::Unlock => Key::PasskeyUnlockUnavailable,
            },
            PasskeyRefusal::PrfUnavailable => match self.action {
                PasskeyAction::Create => Key::PinFallbackReady,
                PasskeyAction::Recover => Key::RecoveryPinFallbackReady,
                PasskeyAction::Unlock => Key::PasskeyUnlockUnavailable,
            },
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
            | PasskeyRefusal::AuthenticatorFailed => self.action.failed(),
        };
        let disposition = if let PasskeyRefusal::CeremonyNotAllowed = refusal {
            PasskeyDisposition::NotAllowed
        } else if let PasskeyRefusal::Unavailable | PasskeyRefusal::PrfUnavailable = refusal {
            match self.action {
                PasskeyAction::Create | PasskeyAction::Recover => PasskeyDisposition::OfferPin,
                PasskeyAction::Unlock => PasskeyDisposition::Unchanged,
            }
        } else {
            PasskeyDisposition::Unchanged
        };
        PasskeyFailureReport {
            message_key: MessageKey::of(key),
            disposition,
        }
    }
}

impl PasskeyAction {
    const fn failed(self) -> Key {
        match self {
            Self::Create => Key::PasskeyCreateFailed,
            Self::Recover => Key::PasskeyUseFailed,
            Self::Unlock => Key::PasskeyUnlockFailed,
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
            assert_eq!(report.message_key, MessageKey::of(key));
        }
    }

    #[test]
    fn only_setup_and_recovery_can_offer_a_pin_for_missing_browser_support() {
        for action in [
            PasskeyAction::Create,
            PasskeyAction::Recover,
            PasskeyAction::Unlock,
        ] {
            for refusal in PasskeyRefusal::iter() {
                let report = PasskeyFailureRequest {
                    action,
                    hostname: CeremonyHost::Other,
                    failure: NookFailure::Refusal(Refusal::Passkey(refusal)),
                }
                .report();
                assert_eq!(
                    report.disposition == PasskeyDisposition::NotAllowed,
                    refusal == PasskeyRefusal::CeremonyNotAllowed
                );
                assert_eq!(
                    report.disposition == PasskeyDisposition::OfferPin,
                    action != PasskeyAction::Unlock
                        && matches!(
                            refusal,
                            PasskeyRefusal::Unavailable | PasskeyRefusal::PrfUnavailable
                        )
                );
            }
        }
    }

    #[test]
    fn missing_support_has_action_specific_guidance() {
        for (action, refusal, key) in [
            (
                PasskeyAction::Create,
                PasskeyRefusal::Unavailable,
                Key::PasskeyUnavailablePinFallbackReady,
            ),
            (
                PasskeyAction::Recover,
                PasskeyRefusal::Unavailable,
                Key::RecoveryPasskeyUnavailablePinFallbackReady,
            ),
            (
                PasskeyAction::Unlock,
                PasskeyRefusal::Unavailable,
                Key::PasskeyUnlockUnavailable,
            ),
            (
                PasskeyAction::Create,
                PasskeyRefusal::PrfUnavailable,
                Key::PinFallbackReady,
            ),
            (
                PasskeyAction::Recover,
                PasskeyRefusal::PrfUnavailable,
                Key::RecoveryPinFallbackReady,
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
            let report = PasskeyFailureRequest {
                action,
                hostname: CeremonyHost::Other,
                failure: NookFailure::Refusal(Refusal::Passkey(refusal)),
            }
            .report();
            assert_eq!(report.message_key, MessageKey::of(key));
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
            let report = PasskeyFailureRequest {
                action: PasskeyAction::Unlock,
                hostname: CeremonyHost::from(hostname.to_owned()),
                failure: NookFailure::Refusal(Refusal::Passkey(PasskeyRefusal::CeremonyBlocked)),
            }
            .report();
            assert_eq!(report.message_key, MessageKey::of(key));
            assert_eq!(report.disposition, PasskeyDisposition::Unchanged);
            assert!(!serde_json::to_string(&report)?.contains(hostname));
        }
        Ok(())
    }
}
