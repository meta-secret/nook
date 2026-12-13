#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Stable browser-companion vocabulary for authentication workflows.

use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AuthenticationWorkflowTagError {
    #[error("invalid authentication workflow kind")]
    Kind,
    #[error("invalid authentication workflow stage")]
    Stage,
    #[error("invalid authentication workflow action")]
    Action,
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "u32", into = "u32")]
pub enum AuthenticationWorkflowKind {
    Login,
    Signup,
    PasswordChange,
    TotpChallenge,
    TotpEnrollment,
    Manual,
}

impl AuthenticationWorkflowKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::Signup => "signup",
            Self::PasswordChange => "password-change",
            Self::TotpChallenge => "totp-challenge",
            Self::TotpEnrollment => "totp-enrollment",
            Self::Manual => "manual",
        }
    }
}

impl From<AuthenticationWorkflowKind> for u32 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the numeric workflow kind used by the browser"
        )
    )]
    fn from(value: AuthenticationWorkflowKind) -> Self {
        value as u32
    }
}

impl TryFrom<u32> for AuthenticationWorkflowKind {
    type Error = AuthenticationWorkflowTagError;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Login),
            1 => Ok(Self::Signup),
            2 => Ok(Self::PasswordChange),
            3 => Ok(Self::TotpChallenge),
            4 => Ok(Self::TotpEnrollment),
            5 => Ok(Self::Manual),
            _ => Err(AuthenticationWorkflowTagError::Kind),
        }
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "u32", into = "u32")]
pub enum AuthenticationWorkflowStage {
    Credentials,
    SecondFactor,
    Verification,
    Setup,
    Recovery,
    Manual,
}

impl AuthenticationWorkflowStage {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Credentials => "credentials",
            Self::SecondFactor => "second-factor",
            Self::Verification => "verification",
            Self::Setup => "setup",
            Self::Recovery => "recovery",
            Self::Manual => "manual",
        }
    }
}

impl From<AuthenticationWorkflowStage> for u32 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the numeric workflow stage used by the browser"
        )
    )]
    fn from(value: AuthenticationWorkflowStage) -> Self {
        value as u32
    }
}

impl TryFrom<u32> for AuthenticationWorkflowStage {
    type Error = AuthenticationWorkflowTagError;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Credentials),
            1 => Ok(Self::SecondFactor),
            2 => Ok(Self::Verification),
            3 => Ok(Self::Setup),
            4 => Ok(Self::Recovery),
            5 => Ok(Self::Manual),
            _ => Err(AuthenticationWorkflowTagError::Stage),
        }
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "u32", into = "u32")]
pub enum AuthenticationWorkflowAction {
    ContinueWithNook,
    GeneratePassword,
    FillTotp,
    EnrollAuthenticator,
    UsePasskey,
    CreatePasskey,
    TakeOver,
    SaveBackupCodes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum AuthenticationSavedLoginCapability {
    Unavailable,
    FillSavedLogin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum AuthenticationPilotPresentationCapability {
    Hidden,
    ProposeAction,
}

impl AuthenticationWorkflowAction {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ContinueWithNook => "continue-with-nook",
            Self::GeneratePassword => "generate-password",
            Self::FillTotp => "fill-totp",
            Self::EnrollAuthenticator => "enroll-authenticator",
            Self::UsePasskey => "use-passkey",
            Self::CreatePasskey => "create-passkey",
            Self::TakeOver => "take-over",
            Self::SaveBackupCodes => "save-backup-codes",
        }
    }
}

impl From<AuthenticationWorkflowAction> for u32 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the authentication action tag for the browser workflow"
        )
    )]
    fn from(value: AuthenticationWorkflowAction) -> Self {
        value as u32
    }
}

impl TryFrom<u32> for AuthenticationWorkflowAction {
    type Error = AuthenticationWorkflowTagError;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::ContinueWithNook),
            1 => Ok(Self::GeneratePassword),
            2 => Ok(Self::FillTotp),
            3 => Ok(Self::EnrollAuthenticator),
            4 => Ok(Self::UsePasskey),
            5 => Ok(Self::CreatePasskey),
            6 => Ok(Self::TakeOver),
            7 => Ok(Self::SaveBackupCodes),
            _ => Err(AuthenticationWorkflowTagError::Action),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fmt;

    use super::*;

    fn assert_numeric_roundtrip<T>(values: &[T]) -> anyhow::Result<()>
    where
        T: Copy + PartialEq + fmt::Debug + Serialize + for<'de> Deserialize<'de>,
    {
        for (expected, value) in values.iter().copied().enumerate() {
            let serialized = serde_json::to_string(&value)?;
            assert_eq!(serialized, expected.to_string());
            assert_eq!(serde_json::from_str::<T>(&serialized)?, value);
        }
        Ok(())
    }

    #[test]
    fn workflow_vocabulary_roundtrips_generated_numeric_values() -> anyhow::Result<()> {
        assert_numeric_roundtrip(&[
            AuthenticationWorkflowKind::Login,
            AuthenticationWorkflowKind::Signup,
            AuthenticationWorkflowKind::PasswordChange,
            AuthenticationWorkflowKind::TotpChallenge,
            AuthenticationWorkflowKind::TotpEnrollment,
            AuthenticationWorkflowKind::Manual,
        ])?;
        assert_numeric_roundtrip(&[
            AuthenticationWorkflowStage::Credentials,
            AuthenticationWorkflowStage::SecondFactor,
            AuthenticationWorkflowStage::Verification,
            AuthenticationWorkflowStage::Setup,
            AuthenticationWorkflowStage::Recovery,
            AuthenticationWorkflowStage::Manual,
        ])?;
        assert_numeric_roundtrip(&[
            AuthenticationWorkflowAction::ContinueWithNook,
            AuthenticationWorkflowAction::GeneratePassword,
            AuthenticationWorkflowAction::FillTotp,
            AuthenticationWorkflowAction::EnrollAuthenticator,
            AuthenticationWorkflowAction::UsePasskey,
            AuthenticationWorkflowAction::CreatePasskey,
            AuthenticationWorkflowAction::TakeOver,
            AuthenticationWorkflowAction::SaveBackupCodes,
        ])
    }

    #[test]
    fn saved_login_capability_roundtrips_semantic_values() -> anyhow::Result<()> {
        for (value, serialized) in [
            (
                AuthenticationSavedLoginCapability::Unavailable,
                "\"unavailable\"",
            ),
            (
                AuthenticationSavedLoginCapability::FillSavedLogin,
                "\"fill-saved-login\"",
            ),
        ] {
            assert_eq!(serde_json::to_string(&value)?, serialized);
            assert_eq!(
                serde_json::from_str::<AuthenticationSavedLoginCapability>(serialized)?,
                value
            );
        }
        Ok(())
    }

    #[test]
    fn pilot_presentation_capability_roundtrips_semantic_values() -> anyhow::Result<()> {
        for (value, serialized) in [
            (
                AuthenticationPilotPresentationCapability::Hidden,
                "\"hidden\"",
            ),
            (
                AuthenticationPilotPresentationCapability::ProposeAction,
                "\"propose-action\"",
            ),
        ] {
            assert_eq!(serde_json::to_string(&value)?, serialized);
            assert_eq!(
                serde_json::from_str::<AuthenticationPilotPresentationCapability>(serialized)?,
                value
            );
        }
        Ok(())
    }
}
