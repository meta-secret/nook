#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use crate::IsoTimestamp;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PasskeyObservedBrowser {
    #[default]
    Unknown,
    Edge,
    Firefox,
    Chrome,
    Safari,
    Other,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PasskeyObservedPlatform {
    #[default]
    Unknown,
    Android,
    AppleMobile,
    MacOs,
    Windows,
    Linux,
    Other,
}

#[wasm_bindgen]
#[derive(
    Clone, Copy, Debug, Deserialize, Ord, PartialEq, PartialOrd, Eq, Serialize, strum::EnumString,
)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum PasskeyTransport {
    Ble,
    Hybrid,
    Internal,
    Nfc,
    Usb,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize, strum::EnumString)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum PasskeyAuthenticatorAttachment {
    #[default]
    Unknown,
    Platform,
    CrossPlatform,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PasskeyBackupState {
    #[default]
    Unknown,
    NotEligible,
    Eligible,
    BackedUp,
}

/// Browser-reported authenticator identity evidence, never an authorization proof.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum AuthenticatorGuidEvidence {
    #[default]
    NotReported,
    Reported(String),
}
impl AuthenticatorGuidEvidence {
    #[must_use]
    pub fn is_unreported(&self) -> bool {
        matches!(self, Self::NotReported)
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeyBrowserObservation {
    pub attachment: PasskeyAuthenticatorAttachment,
    pub transports: Vec<PasskeyTransport>,
    pub backup_state: PasskeyBackupState,
    #[serde(
        default,
        skip_serializing_if = "AuthenticatorGuidEvidence::is_unreported"
    )]
    pub aaguid: AuthenticatorGuidEvidence,
    pub browser: PasskeyObservedBrowser,
    pub platform: PasskeyObservedPlatform,
}

impl PasskeyBrowserObservation {
    #[must_use]
    pub fn merge_usage(mut self, usage: Self) -> Self {
        if self.attachment == PasskeyAuthenticatorAttachment::Unknown {
            self.attachment = usage.attachment;
        }
        if self.transports.is_empty() {
            self.transports = usage.transports;
        }
        if usage.backup_state != PasskeyBackupState::Unknown {
            self.backup_state = usage.backup_state;
        }
        if matches!(self.aaguid, AuthenticatorGuidEvidence::NotReported) {
            self.aaguid = usage.aaguid;
        }
        if usage.browser != PasskeyObservedBrowser::Unknown {
            self.browser = usage.browser;
        }
        if usage.platform != PasskeyObservedPlatform::Unknown {
            self.platform = usage.platform;
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasskeyCreationCeremony {
    RegistrationOnly,
    RegistrationAndAssertion,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PasskeyCreatedAtEvidence {
    #[default]
    Unavailable,
    Known {
        timestamp: IsoTimestamp,
    },
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PasskeyLastUsedAtEvidence {
    NotYetObserved,
    #[default]
    Unavailable,
    Known {
        timestamp: IsoTimestamp,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_typed_timestamps_are_accepted() {
        for old in [r#""2026-06-21T00:00:00Z""#, "null"] {
            assert!(serde_json::from_str::<PasskeyCreatedAtEvidence>(old).is_err());
            assert!(serde_json::from_str::<PasskeyLastUsedAtEvidence>(old).is_err());
        }
    }
    #[test]
    fn conflicting_legacy_environment_aliases_are_rejected() {
        let ambiguous = r#"{
            "attachment": "platform",
            "transports": [],
            "backupState": "eligible",
            "browser": "unknown", "platform": "unknown",
            "clientEnvironment": "Safari on macOS",
            "legacyClientEnvironment": null
        }"#;
        assert!(serde_json::from_str::<PasskeyBrowserObservation>(ambiguous).is_err());
    }

    #[test]
    fn merge_usage_preserves_creation_evidence_and_applies_observed_usage() {
        let mut creation = PasskeyBrowserObservation {
            attachment: PasskeyAuthenticatorAttachment::Platform,
            transports: vec![PasskeyTransport::Internal],
            backup_state: PasskeyBackupState::Eligible,
            aaguid: AuthenticatorGuidEvidence::Reported("aaguid-one".to_owned()),
            browser: PasskeyObservedBrowser::Safari,
            platform: PasskeyObservedPlatform::MacOs,
        };

        creation = creation.merge_usage(PasskeyBrowserObservation {
            backup_state: PasskeyBackupState::BackedUp,
            browser: PasskeyObservedBrowser::Firefox,
            platform: PasskeyObservedPlatform::Linux,
            ..PasskeyBrowserObservation::default()
        });

        assert_eq!(
            creation.attachment,
            PasskeyAuthenticatorAttachment::Platform
        );
        assert_eq!(creation.transports, [PasskeyTransport::Internal]);
        assert_eq!(creation.backup_state, PasskeyBackupState::BackedUp);
        assert_eq!(
            creation.aaguid,
            AuthenticatorGuidEvidence::Reported("aaguid-one".to_owned())
        );
        assert_eq!(creation.browser, PasskeyObservedBrowser::Firefox);
        assert_eq!(creation.platform, PasskeyObservedPlatform::Linux);
    }
}
