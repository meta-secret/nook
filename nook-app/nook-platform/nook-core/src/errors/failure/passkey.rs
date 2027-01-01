//! Public guidance for the passkey ceremony a person just attempted.
//! The browser address selects blocked-ceremony guidance only. It never
//! alters the relying-party identifier or enters the failure record.

use std::net::Ipv4Addr;

use nook_i18n::keys::{DeviceProtectionKey as Key, ExtensionKey};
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
    message_key: MessageKey,
    disposition: PasskeyDisposition,
}

impl From<PasskeyFailureReport> for PasskeyDisposition {
    fn from(report: PasskeyFailureReport) -> Self {
        report.disposition
    }
}

#[derive(Clone, Copy)]
enum CeremonySurface {
    Vault,
    Extension,
}

/// Only a cancelled ceremony may choose an action-specific cancellation
/// message. All other guidance keeps the existing protection disposition.
enum CeremonyGuidance {
    NotAllowed(PasskeyAction),
    Unchanged(MessageKey),
}

impl CeremonyGuidance {
    fn present(self, surface: CeremonySurface) -> PasskeyFailureReport {
        let action = match self {
            Self::NotAllowed(action) => action,
            Self::Unchanged(message_key) => {
                return PasskeyFailureReport {
                    message_key,
                    disposition: PasskeyDisposition::Unchanged,
                };
            }
        };
        let message_key = match surface {
            CeremonySurface::Vault => MessageKey::from(match action {
                PasskeyAction::Create => Key::PasskeyCreateNotAllowed,
                PasskeyAction::Recover => Key::PasskeyRecoveryNotAllowed,
                PasskeyAction::Unlock => Key::PasskeyUnlockNotAllowed,
            }),
            CeremonySurface::Extension => MessageKey::from(match action {
                PasskeyAction::Create => ExtensionKey::DeviceSetupPasskeyCreateNotAllowed,
                PasskeyAction::Recover => ExtensionKey::DeviceSetupPasskeyUseNotAllowed,
                PasskeyAction::Unlock => ExtensionKey::DeviceSetupPasskeyUnlockNotAllowed,
            }),
        };
        PasskeyFailureReport {
            message_key,
            disposition: PasskeyDisposition::NotAllowed,
        }
    }
}

impl PasskeyFailureRequest {
    #[must_use]
    pub fn extension_report(self) -> PasskeyFailureReport {
        CeremonyGuidance::from(self).present(CeremonySurface::Extension)
    }
}

impl From<PasskeyFailureRequest> for PasskeyFailureReport {
    fn from(request: PasskeyFailureRequest) -> Self {
        CeremonyGuidance::from(request).present(CeremonySurface::Vault)
    }
}

impl From<PasskeyFailureRequest> for CeremonyGuidance {
    fn from(request: PasskeyFailureRequest) -> Self {
        let NookFailure::Refusal(Refusal::Passkey(refusal)) = request.failure.primary_cause()
        else {
            let message_key = request
                .failure
                .report(MessageKey::from(Key::from(request.action)))
                .message_key;
            return CeremonyGuidance::Unchanged(message_key);
        };
        let key = match refusal {
            PasskeyRefusal::CeremonyBlocked => match request.hostname {
                CeremonyHost::LoopbackAddress => Key::PasskeyBlockedLoopback,
                CeremonyHost::Other => Key::PasskeyBlocked,
            },
            PasskeyRefusal::CeremonyNotAllowed => {
                return CeremonyGuidance::NotAllowed(request.action);
            }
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
        CeremonyGuidance::Unchanged(MessageKey::from(key))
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
    fn a_failed_passkey_ceremony_never_changes_the_protection_method() {
        for (action, vault_key, extension_key) in [
            (
                PasskeyAction::Create,
                Key::PasskeyCreateNotAllowed,
                ExtensionKey::DeviceSetupPasskeyCreateNotAllowed,
            ),
            (
                PasskeyAction::Recover,
                Key::PasskeyRecoveryNotAllowed,
                ExtensionKey::DeviceSetupPasskeyUseNotAllowed,
            ),
            (
                PasskeyAction::Unlock,
                Key::PasskeyUnlockNotAllowed,
                ExtensionKey::DeviceSetupPasskeyUnlockNotAllowed,
            ),
        ] {
            let failure = |refusal| PasskeyFailureRequest {
                action,
                hostname: CeremonyHost::Other,
                failure: NookFailure::Refusal(Refusal::Passkey(refusal)),
            };
            let cancelled = PasskeyFailureReport::from(failure(PasskeyRefusal::CeremonyNotAllowed));
            let extension = failure(PasskeyRefusal::CeremonyNotAllowed).extension_report();
            assert_eq!(cancelled.disposition, PasskeyDisposition::NotAllowed);
            assert_eq!(cancelled.message_key, MessageKey::from(vault_key));
            assert_eq!(extension.disposition, PasskeyDisposition::NotAllowed);
            assert_eq!(extension.message_key, MessageKey::from(extension_key));
            for refusal in
                PasskeyRefusal::iter().filter(|item| *item != PasskeyRefusal::CeremonyNotAllowed)
            {
                let report = PasskeyFailureReport::from(failure(refusal));
                assert_eq!(report.disposition, PasskeyDisposition::Unchanged);
                assert_eq!(
                    report.message_key,
                    failure(refusal).extension_report().message_key
                );
            }
            for unsupported in [PasskeyRefusal::Unavailable, PasskeyRefusal::PrfUnavailable] {
                assert_eq!(
                    PasskeyFailureReport::from(failure(unsupported)).message_key,
                    MessageKey::from(Key::PasskeyUnlockUnavailable)
                );
            }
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
