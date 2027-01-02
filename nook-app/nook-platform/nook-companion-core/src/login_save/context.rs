//! Non-secret browser scope and capture-time baseline for an ephemeral save offer.
use super::outcome::{LoginAuthFieldPresence, LoginControlLabel};
use crate::LoginSubmissionOrigin;
use crate::browser_tab_target::WebScheme;
use crate::{AuthenticationWorkflowKind, CompanionEpochMilliseconds};
use serde::{Deserialize, Serialize, de};
use tsify::Tsify;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LoginSaveContextError {
    #[error("login save sender context is invalid")]
    InvalidSender,
    #[error("login capture URL is invalid")]
    InvalidUrl,
    #[error("login capture URL is invalid")]
    Parse(#[from] url::ParseError),
    #[error("login capture URL is invalid")]
    Scheme(#[from] strum::ParseError),
    #[error("login capture baseline is invalid")]
    Timestamp(#[from] crate::InvalidCompanionEpochMilliseconds),
    #[error("login capture baseline is invalid")]
    InvalidBaseline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(try_from = "i32")]
#[tsify(type = "number")]
pub struct LoginSaveTabId(i32);

impl TryFrom<i32> for LoginSaveTabId {
    type Error = LoginSaveContextError;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0.. => Ok(Self(value)),
            _ => Err(LoginSaveContextError::InvalidSender),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(try_from = "i32")]
#[tsify(type = "number")]
pub struct LoginSaveFrameId(i32);

impl TryFrom<i32> for LoginSaveFrameId {
    type Error = LoginSaveContextError;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0.. => Ok(Self(value)),
            _ => Err(LoginSaveContextError::InvalidSender),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct LoginSaveSenderContext {
    pub tab_id: LoginSaveTabId,
    pub frame_id: LoginSaveFrameId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum LoginSaveScopeMatch {
    SameScope,
    DifferentScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum LoginSaveCaptureSource {
    SubmittedLogin,
    ExplicitAuthentication,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum LoginSaveCommitEvidence {
    SubmittedLogin {
        observation: crate::LoginSaveOutcomeObservation,
    },
    ExplicitAuthentication {
        observation: crate::AuthenticationOutcomeObservation,
    },
}

impl LoginSaveSenderContext {
    #[must_use]
    pub fn compare_scope(self, other: Self) -> LoginSaveScopeMatch {
        let true = self == other else {
            return LoginSaveScopeMatch::DifferentScope;
        };
        LoginSaveScopeMatch::SameScope
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(try_from = "String")]
#[tsify(type = "string")]
pub struct LoginSubmissionPageUrl(Url);

impl Serialize for LoginSubmissionPageUrl {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(url) = self;
        serializer.serialize_str(url.as_str())
    }
}

impl TryFrom<String> for LoginSubmissionPageUrl {
    type Error = LoginSaveContextError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse_input(&value).map(Self)
    }
}

impl LoginSubmissionPageUrl {
    /// Both capture and the final browser message admit the same external URL.
    /// The manager receives the parsed URL as part of untrusted input only.
    pub(crate) fn deserialize_origin<'de, D: serde::Deserializer<'de>>(
        decoder: D,
    ) -> Result<Url, D::Error> {
        Self::parse_input(&String::deserialize(decoder)?).map_err(de::Error::custom)
    }

    fn parse_input(value: &str) -> Result<Url, LoginSaveContextError> {
        if value.len() > crate::MAX_AUTHENTICATION_DESTINATION_TEXT_BYTES {
            return Err(LoginSaveContextError::InvalidUrl);
        }
        let parsed = Url::parse(value)?;
        parsed.scheme().parse::<WebScheme>()?;
        if !parsed.has_host() || !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(LoginSaveContextError::InvalidUrl);
        }
        Ok(parsed)
    }
}

impl LoginSubmissionPageUrl {
    #[must_use]
    pub fn compare_origin(&self, other: &Self) -> crate::LoginSubmissionOrigin {
        let true = self.0.origin() == other.0.origin() else {
            return LoginSubmissionOrigin::ChangedOrigin;
        };
        LoginSubmissionOrigin::SameOrigin
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(try_from = "LoginSaveCaptureBaselineWire")]
pub struct LoginSaveCaptureBaseline {
    pub source: LoginSaveCaptureSource,
    pub submitted_at: CompanionEpochMilliseconds,
    pub submitted_url: LoginSubmissionPageUrl,
    pub captured_workflow: AuthenticationWorkflowKind,
    pub initial_auth_fields: LoginAuthFieldPresence,
    pub controls: Vec<LoginControlLabel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginSaveCaptureBaselineWire {
    source: LoginSaveCaptureSource,
    submitted_at: CompanionEpochMilliseconds,
    submitted_url: LoginSubmissionPageUrl,
    captured_workflow: AuthenticationWorkflowKind,
    initial_auth_fields: LoginAuthFieldPresence,
    controls: Vec<LoginControlLabel>,
}

impl TryFrom<LoginSaveCaptureBaselineWire> for LoginSaveCaptureBaseline {
    type Error = LoginSaveContextError;
    fn try_from(wire: LoginSaveCaptureBaselineWire) -> Result<Self, Self::Error> {
        wire.submitted_at.validate()?;
        match wire.source {
            LoginSaveCaptureSource::SubmittedLogin => match wire.captured_workflow {
                AuthenticationWorkflowKind::Login | AuthenticationWorkflowKind::Signup => {}
                AuthenticationWorkflowKind::PasswordChange
                | AuthenticationWorkflowKind::TotpChallenge
                | AuthenticationWorkflowKind::TotpEnrollment
                | AuthenticationWorkflowKind::Manual => {
                    return Err(LoginSaveContextError::InvalidBaseline);
                }
            },
            LoginSaveCaptureSource::ExplicitAuthentication => match wire.captured_workflow {
                AuthenticationWorkflowKind::Login | AuthenticationWorkflowKind::PasswordChange => {}
                AuthenticationWorkflowKind::Signup
                | AuthenticationWorkflowKind::TotpChallenge
                | AuthenticationWorkflowKind::TotpEnrollment
                | AuthenticationWorkflowKind::Manual => {
                    return Err(LoginSaveContextError::InvalidBaseline);
                }
            },
        }
        match wire.initial_auth_fields {
            LoginAuthFieldPresence::Present => {}
            LoginAuthFieldPresence::Absent => return Err(LoginSaveContextError::InvalidBaseline),
        }
        match wire.controls.len() {
            0..=64 => Ok(Self {
                source: wire.source,
                submitted_at: wire.submitted_at,
                submitted_url: wire.submitted_url,
                captured_workflow: wire.captured_workflow,
                initial_auth_fields: wire.initial_auth_fields,
                controls: wire.controls,
            }),
            65.. => Err(LoginSaveContextError::InvalidBaseline),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sender_scope_is_exact_and_negative_browser_ids_are_rejected() -> anyhow::Result<()> {
        let sender = LoginSaveSenderContext {
            tab_id: LoginSaveTabId::try_from(1)?,
            frame_id: LoginSaveFrameId::try_from(0)?,
        };
        assert_eq!(sender.compare_scope(sender), LoginSaveScopeMatch::SameScope);
        assert_eq!(
            sender.compare_scope(LoginSaveSenderContext {
                tab_id: LoginSaveTabId::try_from(2)?,
                ..sender
            }),
            LoginSaveScopeMatch::DifferentScope
        );
        assert_eq!(
            LoginSaveFrameId::try_from(-1),
            Err(LoginSaveContextError::InvalidSender)
        );
        assert_eq!(
            LoginSaveTabId::try_from(-1),
            Err(LoginSaveContextError::InvalidSender)
        );
        Ok(())
    }
    #[test]
    fn submitted_url_rejects_credentials_foreign_schemes_and_oversized_input() {
        use strum::ParseError as SchemeError;
        use url::ParseError;
        assert_eq!(
            LoginSubmissionPageUrl::try_from("https://user:password@example.test".to_owned()),
            Err(LoginSaveContextError::InvalidUrl)
        );
        for url in ["javascript:alert(1)", "file:///tmp/login"] {
            assert!(matches!(
                LoginSubmissionPageUrl::try_from(url.to_owned()),
                Err(LoginSaveContextError::Scheme(SchemeError::VariantNotFound))
            ));
        }
        assert_eq!(
            LoginSubmissionPageUrl::try_from("not a URL".to_owned()),
            Err(LoginSaveContextError::Parse(
                ParseError::RelativeUrlWithoutBase
            ))
        );
        assert_eq!(
            LoginSubmissionPageUrl::try_from(
                "x".repeat(crate::MAX_AUTHENTICATION_DESTINATION_TEXT_BYTES + 1)
            ),
            Err(LoginSaveContextError::InvalidUrl)
        );
    }
}
