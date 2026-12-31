#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Passkey attachment and backup-state browser projections.
use super::{PasskeyAuthenticatorAttachment, PasskeyBackupState};
use wasm_bindgen::prelude::wasm_bindgen;
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookPasskeyAttachmentState {
    Unknown,
    Platform,
    CrossPlatform,
}
impl From<PasskeyAuthenticatorAttachment> for NookPasskeyAttachmentState {
    fn from(value: PasskeyAuthenticatorAttachment) -> Self {
        match value {
            PasskeyAuthenticatorAttachment::Unknown => NookPasskeyAttachmentState::Unknown,
            PasskeyAuthenticatorAttachment::Platform => NookPasskeyAttachmentState::Platform,
            PasskeyAuthenticatorAttachment::CrossPlatform => {
                NookPasskeyAttachmentState::CrossPlatform
            }
        }
    }
}
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookPasskeyBackupState {
    Unknown,
    NotEligible,
    Eligible,
    BackedUp,
}
impl From<PasskeyBackupState> for NookPasskeyBackupState {
    fn from(value: PasskeyBackupState) -> Self {
        match value {
            PasskeyBackupState::Unknown => NookPasskeyBackupState::Unknown,
            PasskeyBackupState::NotEligible => NookPasskeyBackupState::NotEligible,
            PasskeyBackupState::Eligible => NookPasskeyBackupState::Eligible,
            PasskeyBackupState::BackedUp => NookPasskeyBackupState::BackedUp,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;
    #[wasm_bindgen_test]
    fn attachment_and_backup_observations_cover_every_core_state() {
        assert_eq!(
            NookPasskeyAttachmentState::from(PasskeyAuthenticatorAttachment::Unknown),
            NookPasskeyAttachmentState::Unknown
        );
        assert_eq!(
            NookPasskeyAttachmentState::from(PasskeyAuthenticatorAttachment::Platform),
            NookPasskeyAttachmentState::Platform
        );
        assert_eq!(
            NookPasskeyAttachmentState::from(PasskeyAuthenticatorAttachment::CrossPlatform),
            NookPasskeyAttachmentState::CrossPlatform
        );
        assert_eq!(
            NookPasskeyBackupState::from(PasskeyBackupState::Unknown),
            NookPasskeyBackupState::Unknown
        );
        assert_eq!(
            NookPasskeyBackupState::from(PasskeyBackupState::NotEligible),
            NookPasskeyBackupState::NotEligible
        );
        assert_eq!(
            NookPasskeyBackupState::from(PasskeyBackupState::Eligible),
            NookPasskeyBackupState::Eligible
        );
        assert_eq!(
            NookPasskeyBackupState::from(PasskeyBackupState::BackedUp),
            NookPasskeyBackupState::BackedUp
        );
    }
}
