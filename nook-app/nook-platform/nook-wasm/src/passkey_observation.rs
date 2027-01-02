//! Best-effort, non-authoritative metadata reported by a `WebAuthn` ceremony.

use js_sys::{Array, ArrayBuffer, Function, Uint8Array};
use nook_core::AuthenticatorGuidEvidence;
use nook_core::{
    PasskeyAuthenticatorAttachment, PasskeyBackupState, PasskeyObservedBrowser,
    PasskeyObservedPlatform, PasskeyTransport,
};
use std::num::NonZeroU128;
use wasm_bindgen::{JsCast, prelude::wasm_bindgen};
use web_sys::{
    AuthenticatorAssertionResponse, AuthenticatorAttestationResponse, PublicKeyCredential,
};

use crate::storage::device_access::PasskeyBrowserObservation;

use super::{AssertionCredential, RegistrationCredential};

pub(crate) struct BrowserPasskeyObservation<'a> {
    credential: &'a PublicKeyCredential,
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(extends = PublicKeyCredential, typescript_type = "PublicKeyCredential")]
    type ObservedPublicKeyCredential;

    // Native nullable browser getter: wasm-bindgen owns this ABI; attachment() classifies immediately.
    #[wasm_bindgen(method, getter, structural, js_name = authenticatorAttachment)]
    fn authenticator_attachment(credential: &ObservedPublicKeyCredential) -> Option<String>;

    #[wasm_bindgen(
        extends = AuthenticatorAttestationResponse,
        typescript_type = "AuthenticatorAttestationResponse"
    )]
    type ObservedAuthenticatorAttestationResponse;

    // Native optional browser method: wasm-bindgen owns this ABI; registration_transports() admits immediately.
    #[wasm_bindgen(method, getter, structural, js_name = getTransports)]
    fn get_transports_method(
        response: &ObservedAuthenticatorAttestationResponse,
    ) -> Option<Function>;
}

#[derive(Debug, PartialEq, Eq)]
enum AuthenticatorDataObservation {
    Unavailable,
    FlagsOnly(PasskeyBackupState),
    Attested {
        backup: PasskeyBackupState,
        guid: NonZeroU128,
    },
}

impl From<&ArrayBuffer> for AuthenticatorDataObservation {
    fn from(buffer: &ArrayBuffer) -> Self {
        Self::from(Uint8Array::new(buffer).to_vec().as_slice())
    }
}

impl From<&[u8]> for AuthenticatorDataObservation {
    fn from(data: &[u8]) -> Self {
        const FLAGS_INDEX: usize = 32;
        const BACKUP_FLAGS: u8 = 0x18;
        const BACKUP_ELIGIBLE: u8 = 0x08;
        const ATTESTED_DATA: u8 = 0x40;
        const AAGUID_START: usize = 37;

        let Some(flags) = data.get(FLAGS_INDEX) else {
            return Self::Unavailable;
        };
        let backup = match flags & BACKUP_FLAGS {
            0 => PasskeyBackupState::NotEligible,
            BACKUP_ELIGIBLE => PasskeyBackupState::Eligible,
            _ => PasskeyBackupState::BackedUp,
        };
        let Some(bytes) = data
            .get(AAGUID_START..AAGUID_START + 16)
            .filter(|_| flags & ATTESTED_DATA != 0)
        else {
            return Self::FlagsOnly(backup);
        };
        let Ok(bytes) = <[u8; 16]>::try_from(bytes) else {
            return Self::FlagsOnly(backup);
        };
        match NonZeroU128::new(u128::from_be_bytes(bytes)) {
            Some(guid) => Self::Attested { backup, guid },
            None => Self::FlagsOnly(backup),
        }
    }
}

impl From<&AuthenticatorDataObservation> for PasskeyBackupState {
    fn from(observation: &AuthenticatorDataObservation) -> Self {
        match observation {
            AuthenticatorDataObservation::Unavailable => Self::Unknown,
            AuthenticatorDataObservation::FlagsOnly(backup)
            | AuthenticatorDataObservation::Attested { backup, .. } => *backup,
        }
    }
}

impl From<AuthenticatorDataObservation> for AuthenticatorGuidEvidence {
    fn from(observation: AuthenticatorDataObservation) -> Self {
        let AuthenticatorDataObservation::Attested { guid, .. } = observation else {
            return Self::NotReported;
        };
        let mut formatted = String::with_capacity(36);
        for (index, character) in hex::encode(guid.get().to_be_bytes()).chars().enumerate() {
            if let 8 | 12 | 16 | 20 = index {
                formatted.push('-');
            }
            formatted.push(character);
        }
        Self::Reported(formatted)
    }
}

enum RegistrationTransportMethod {
    Unsupported,
    Callable(Function),
}

impl From<&RegistrationCredential> for PasskeyBrowserObservation {
    fn from(RegistrationCredential(credential): &RegistrationCredential) -> Self {
        let response: AuthenticatorAttestationResponse = credential.response().unchecked_into();
        let authenticator_data = match response.get_authenticator_data() {
            Ok(buffer) => AuthenticatorDataObservation::from(&buffer),
            Err(_) => AuthenticatorDataObservation::Unavailable,
        };
        PasskeyBrowserObservation {
            attachment: BrowserPasskeyObservation { credential }.attachment(),
            transports: BrowserPasskeyObservation::registration_transports(&response),
            backup_state: PasskeyBackupState::from(&authenticator_data),
            aaguid: authenticator_data.into(),
            ..BrowserPasskeyObservation::client_environment()
        }
    }
}

impl BrowserPasskeyObservation<'_> {
    fn registration_transports(
        response: &AuthenticatorAttestationResponse,
    ) -> Vec<nook_core::PasskeyTransport> {
        let observed_response: &ObservedAuthenticatorAttestationResponse = response.unchecked_ref();
        let transport_method = match observed_response.get_transports_method() {
            Some(method) => RegistrationTransportMethod::Callable(method),
            None => RegistrationTransportMethod::Unsupported,
        };
        let RegistrationTransportMethod::Callable(method) = transport_method else {
            return Vec::new();
        };
        let Ok(value) = method.call0(response.as_ref()) else {
            return Vec::new();
        };
        let Ok(values) = value.dyn_into::<Array>() else {
            return Vec::new();
        };
        BrowserPasskeyObservation::transports(&values)
    }
}

impl From<&AssertionCredential> for PasskeyBrowserObservation {
    fn from(AssertionCredential(credential): &AssertionCredential) -> Self {
        let response: AuthenticatorAssertionResponse = credential.response().unchecked_into();
        let authenticator_data = AuthenticatorDataObservation::from(&response.authenticator_data());
        PasskeyBrowserObservation {
            attachment: BrowserPasskeyObservation { credential }.attachment(),
            transports: Vec::new(),
            backup_state: PasskeyBackupState::from(&authenticator_data),
            aaguid: AuthenticatorGuidEvidence::NotReported,
            ..BrowserPasskeyObservation::client_environment()
        }
    }
}

impl BrowserPasskeyObservation<'_> {
    fn attachment(&self) -> nook_core::PasskeyAuthenticatorAttachment {
        let credential = self.credential;
        let credential: &ObservedPublicKeyCredential = credential.unchecked_ref();
        let Some(name) = credential.authenticator_attachment() else {
            return PasskeyAuthenticatorAttachment::Unknown;
        };
        match name.parse() {
            Ok(attachment) => attachment,
            Err(_) => PasskeyAuthenticatorAttachment::Unknown,
        }
    }
}

impl BrowserPasskeyObservation<'_> {
    fn transports(array: &Array) -> Vec<nook_core::PasskeyTransport> {
        let mut values = Vec::new();
        for value in array.iter() {
            let Some(value) = value.as_string() else {
                continue;
            };
            let Ok(transport) = value.parse::<PasskeyTransport>() else {
                continue;
            };
            values.push(transport);
        }
        values.sort_unstable();
        values.dedup();
        values
    }
}

impl BrowserPasskeyObservation<'_> {
    pub(crate) fn client_environment() -> PasskeyBrowserObservation {
        let navigator = gloo_utils::window().navigator();
        let Ok(user_agent) = navigator.user_agent() else {
            return PasskeyBrowserObservation::default();
        };
        let browser = BrowserPasskeyObservation::observed_browser(&user_agent);
        let platform =
            BrowserPasskeyObservation::observed_platform(&user_agent, navigator.max_touch_points());
        PasskeyBrowserObservation {
            browser,
            platform,
            ..PasskeyBrowserObservation::default()
        }
    }
}

impl BrowserPasskeyObservation<'_> {
    fn observed_platform(
        user_agent: &str,
        max_touch_points: i32,
    ) -> nook_core::PasskeyObservedPlatform {
        if user_agent.contains("Android") {
            PasskeyObservedPlatform::Android
        } else if user_agent.contains("iPhone") || user_agent.contains("iPad") {
            PasskeyObservedPlatform::AppleMobile
        } else if user_agent.contains("Macintosh") && max_touch_points > 1 {
            // iPadOS desktop mode deliberately uses a Macintosh user agent. Touch
            // capability is the browser-supported discriminator recommended for
            // this otherwise indistinguishable case.
            PasskeyObservedPlatform::AppleMobile
        } else if user_agent.contains("Mac OS X") {
            PasskeyObservedPlatform::MacOs
        } else if user_agent.contains("Windows") {
            PasskeyObservedPlatform::Windows
        } else if user_agent.contains("Linux") {
            PasskeyObservedPlatform::Linux
        } else {
            PasskeyObservedPlatform::Other
        }
    }
}

impl BrowserPasskeyObservation<'_> {
    fn observed_browser(user_agent: &str) -> nook_core::PasskeyObservedBrowser {
        if user_agent.contains("OPR/") || user_agent.contains("SamsungBrowser/") {
            PasskeyObservedBrowser::Other
        } else if user_agent.contains("Edg/")
            || user_agent.contains("EdgA/")
            || user_agent.contains("EdgiOS/")
        {
            PasskeyObservedBrowser::Edge
        } else if user_agent.contains("Firefox/") || user_agent.contains("FxiOS/") {
            PasskeyObservedBrowser::Firefox
        } else if user_agent.contains("CriOS/") || user_agent.contains("Chrome/") {
            PasskeyObservedBrowser::Chrome
        } else if user_agent.contains("Safari/") {
            PasskeyObservedBrowser::Safari
        } else {
            PasskeyObservedBrowser::Other
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn decodes_backup_flags_without_claiming_provider_identity() -> anyhow::Result<()> {
        let mut data = [0; 53];
        *data
            .get_mut(32)
            .ok_or_else(|| anyhow::anyhow!("backup flag byte must be present"))? = 0x08;
        assert_eq!(
            PasskeyBackupState::from(&AuthenticatorDataObservation::from(data.as_slice())),
            PasskeyBackupState::Eligible
        );
        *data
            .get_mut(32)
            .ok_or_else(|| anyhow::anyhow!("backup flag byte must be present"))? = 0x18;
        assert_eq!(
            PasskeyBackupState::from(&AuthenticatorDataObservation::from(data.as_slice())),
            PasskeyBackupState::BackedUp
        );
        *data
            .get_mut(32)
            .ok_or_else(|| anyhow::anyhow!("backup flag byte must be present"))? = 0;
        assert_eq!(
            PasskeyBackupState::from(&AuthenticatorDataObservation::from(data.as_slice())),
            PasskeyBackupState::NotEligible
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn formats_only_nonzero_attested_aaguid() -> anyhow::Result<()> {
        let mut data = [0; 53];
        *data
            .get_mut(32)
            .ok_or_else(|| anyhow::anyhow!("attested-data flag byte must be present"))? = 0x40;
        assert_eq!(
            AuthenticatorGuidEvidence::from(AuthenticatorDataObservation::from(data.as_slice())),
            AuthenticatorGuidEvidence::NotReported
        );
        data.get_mut(37..53)
            .ok_or_else(|| anyhow::anyhow!("AAGUID fixture bytes must be present"))?
            .copy_from_slice(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 255]);
        assert_eq!(
            AuthenticatorGuidEvidence::from(AuthenticatorDataObservation::from(data.as_slice())),
            AuthenticatorGuidEvidence::Reported("00010203-0405-0607-0809-0a0b0c0d0eff".to_owned())
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn recognizes_ios_browser_tokens_before_safari_fallback() {
        assert_eq!(
            BrowserPasskeyObservation::observed_browser(
                "Mozilla/5.0 FxiOS/140.0 Mobile/15E148 Safari/605.1.15"
            ),
            PasskeyObservedBrowser::Firefox
        );
        assert_eq!(
            BrowserPasskeyObservation::observed_browser(
                "Mozilla/5.0 EdgiOS/140.0 Mobile/15E148 Safari/605.1.15"
            ),
            PasskeyObservedBrowser::Edge
        );
    }

    #[wasm_bindgen_test]
    fn recognizes_edge_on_android_before_the_generic_chrome_token() {
        assert_eq!(
            BrowserPasskeyObservation::observed_browser(
                "Mozilla/5.0 (Linux; Android 15) Chrome/151.0.0.0 Mobile Safari/537.36 EdgA/151.0"
            ),
            PasskeyObservedBrowser::Edge
        );
    }

    #[wasm_bindgen_test]
    fn distinguishes_touch_capable_ipad_desktop_mode_from_macos() {
        let desktop_safari =
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15) AppleWebKit/605.1.15 Safari/605.1.15";
        assert_eq!(
            BrowserPasskeyObservation::observed_platform(desktop_safari, 5),
            PasskeyObservedPlatform::AppleMobile
        );
        assert_eq!(
            BrowserPasskeyObservation::observed_platform(desktop_safari, 0),
            PasskeyObservedPlatform::MacOs
        );
    }

    #[wasm_bindgen_test]
    fn recognizes_opera_before_the_generic_chrome_token() {
        assert_eq!(
            BrowserPasskeyObservation::observed_browser(
                "Mozilla/5.0 Chrome/151.0.0.0 Safari/537.36 OPR/117.0.0.0"
            ),
            PasskeyObservedBrowser::Other
        );
    }

    #[wasm_bindgen_test]
    fn recognizes_samsung_internet_before_the_generic_chrome_token() {
        assert_eq!(
            BrowserPasskeyObservation::observed_browser(
                "Mozilla/5.0 (Linux; Android 15) Chrome/151.0 Mobile Safari/537.36 SamsungBrowser/29.0"
            ),
            PasskeyObservedBrowser::Other
        );
    }

    #[wasm_bindgen_test]
    fn transport_projection_deduplicates_sorts_and_ignores_unknown_values() {
        let values = Array::new();
        for value in ["usb", "ble", "usb", "internal", "nfc", "hybrid", "unknown"] {
            values.push(&value.into());
        }
        values.push(&42.into());
        assert_eq!(
            BrowserPasskeyObservation::transports(&values),
            vec![
                PasskeyTransport::Ble,
                PasskeyTransport::Hybrid,
                PasskeyTransport::Internal,
                PasskeyTransport::Nfc,
                PasskeyTransport::Usb,
            ]
        );
    }

    #[wasm_bindgen_test]
    fn authenticator_data_and_aaguid_fail_closed_for_short_or_unattested_data() -> anyhow::Result<()>
    {
        assert_eq!(
            AuthenticatorDataObservation::from(&ArrayBuffer::new(0)),
            AuthenticatorDataObservation::Unavailable
        );
        let truncated = AuthenticatorDataObservation::from(&ArrayBuffer::new(2));
        assert_eq!(
            PasskeyBackupState::from(&truncated),
            PasskeyBackupState::Unknown
        );
        assert_eq!(
            AuthenticatorGuidEvidence::from(truncated),
            AuthenticatorGuidEvidence::NotReported
        );

        let mut data = [1; 53];
        *data
            .get_mut(32)
            .ok_or_else(|| anyhow::anyhow!("missing flags"))? = 0x08;
        let unattested = AuthenticatorDataObservation::from(data.as_slice());
        assert_eq!(
            AuthenticatorGuidEvidence::from(unattested),
            AuthenticatorGuidEvidence::NotReported
        );

        *data
            .get_mut(32)
            .ok_or_else(|| anyhow::anyhow!("missing flags"))? = 0x48;
        let partial = AuthenticatorDataObservation::from(
            data.first_chunk::<52>()
                .ok_or_else(|| anyhow::anyhow!("missing data"))?
                .as_slice(),
        );
        assert_eq!(
            PasskeyBackupState::from(&partial),
            PasskeyBackupState::Eligible
        );
        assert_eq!(
            AuthenticatorGuidEvidence::from(partial),
            AuthenticatorGuidEvidence::NotReported
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn browser_and_platform_projection_covers_all_supported_tokens() {
        assert_eq!(
            BrowserPasskeyObservation::observed_browser("Mozilla/5.0 Safari/605.1.15"),
            PasskeyObservedBrowser::Safari
        );
        assert_eq!(
            BrowserPasskeyObservation::observed_browser("Mozilla/5.0 Firefox/140.0"),
            PasskeyObservedBrowser::Firefox
        );
        assert_eq!(
            BrowserPasskeyObservation::observed_browser("Mozilla/5.0 Chrome/140.0"),
            PasskeyObservedBrowser::Chrome
        );
        assert_eq!(
            BrowserPasskeyObservation::observed_browser("Mozilla/5.0 Edg/140.0"),
            PasskeyObservedBrowser::Edge
        );
        assert_eq!(
            BrowserPasskeyObservation::observed_browser("Mozilla/5.0 unknown"),
            PasskeyObservedBrowser::Other
        );

        assert_eq!(
            BrowserPasskeyObservation::observed_platform("Mozilla/5.0 (Linux; Android 15)", 0),
            PasskeyObservedPlatform::Android
        );
        assert_eq!(
            BrowserPasskeyObservation::observed_platform(
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0)",
                0
            ),
            PasskeyObservedPlatform::AppleMobile
        );
        assert_eq!(
            BrowserPasskeyObservation::observed_platform(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
                0
            ),
            PasskeyObservedPlatform::Windows
        );
        assert_eq!(
            BrowserPasskeyObservation::observed_platform("Mozilla/5.0 (X11; Linux x86_64)", 0),
            PasskeyObservedPlatform::Linux
        );
        assert_eq!(
            BrowserPasskeyObservation::observed_platform("Mozilla/5.0 (X11; Plan9)", 0),
            PasskeyObservedPlatform::Other
        );
    }
}
