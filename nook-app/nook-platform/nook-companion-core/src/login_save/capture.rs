//! First-message capture metadata; credential values remain in the session ingress.
use super::submission::LoginFieldMetadata;
use super::{
    LoginAuthFieldPresence, LoginCapturedFieldIndex, LoginCapturedValueMatches, LoginControlLabel,
    LoginObservationError, LoginPasswordFieldHistory, LoginSaveCaptureBaseline,
    LoginSaveCaptureSource, LoginSubmissionDecision, LoginSubmissionField, LoginSubmissionIntent,
    LoginSubmissionObservation, LoginSubmissionPageUrl,
};
use crate::{
    CompanionEpochMilliseconds, MAX_AUTHENTICATION_CONTROL_TEXT_BYTES,
    MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT, OneTimeCodeEntryEvidence, PageInputFieldObservation,
    PageInputType,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum LoginExplicitCandidatePresence {
    Present,
    Absent,
}

/// Raw browser-owned input attributes converted immediately to existing core facts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct LoginSubmissionFieldMetadata {
    pub input_type: String,
    pub disabled: bool,
    pub read_only: bool,
    pub autocomplete_tokens: Vec<String>,
    pub identity_text: String,
    pub login_context: bool,
    pub password_history: LoginPasswordFieldHistory,
}

impl LoginSubmissionFieldMetadata {
    fn validate_input_type(&self) -> Result<(), LoginObservationError> {
        match self.input_type.len() {
            length if length > MAX_AUTHENTICATION_CONTROL_TEXT_BYTES => {
                Err(LoginObservationError::FieldMetadataTooLong)
            }
            _ => Ok(()),
        }
    }
}

impl TryFrom<LoginSubmissionFieldMetadata> for LoginSubmissionField {
    type Error = LoginObservationError;

    fn try_from(metadata: LoginSubmissionFieldMetadata) -> Result<Self, Self::Error> {
        metadata.validate_input_type()?;
        Ok(Self::from(PageInputFieldObservation {
            input_type: PageInputType::parse(&metadata.input_type),
            disabled: metadata.disabled,
            read_only: metadata.read_only,
            autocomplete_tokens: metadata.autocomplete_tokens,
            identity_text: metadata.identity_text,
            login_context: metadata.login_context.into(),
            // Capture metadata carries no entry signals; login save admits only
            // username/current-password submissions, so word evidence alone decides here.
            one_time_code_entry: OneTimeCodeEntryEvidence::Unobserved,
        })
        .with_password_history(metadata.password_history))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct LoginSubmissionCapture {
    pub intent: LoginSubmissionIntent,
    pub fields: Vec<LoginSubmissionFieldMetadata>,
    pub submitted_at: CompanionEpochMilliseconds,
    pub submitted_url: LoginSubmissionPageUrl,
    pub controls: Vec<LoginControlLabel>,
    pub explicit_candidate: LoginExplicitCandidatePresence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum LoginSaveCaptureDecision {
    SubmittedLogin {
        username_field_index: LoginCapturedFieldIndex,
        password_field_index: LoginCapturedFieldIndex,
        baseline: LoginSaveCaptureBaseline,
    },
    ExplicitAuthentication {
        baseline: LoginSaveCaptureBaseline,
    },
    Ignored,
}

/// Authoritative, nonsecret field selection retained with an offered capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum LoginSaveCaptureSelection {
    SubmittedLogin {
        username_field_index: LoginCapturedFieldIndex,
        password_field_index: LoginCapturedFieldIndex,
    },
    ExplicitAuthentication,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum LoginSaveSelectionError {
    #[error("login selection source differs from capture")]
    SourceMismatch,
    #[error("login selection indices are invalid")]
    InvalidIndices,
    #[error("login selection indices are invalid")]
    OutOfScope(#[from] LoginObservationError),
}

impl LoginSaveCaptureSelection {
    #[must_use = "consume selection validation"]
    pub(crate) fn validate_baseline(
        self,
        baseline: &LoginSaveCaptureBaseline,
    ) -> Result<(), LoginSaveSelectionError> {
        match (self, baseline.source) {
            (
                Self::SubmittedLogin {
                    username_field_index,
                    password_field_index,
                },
                LoginSaveCaptureSource::SubmittedLogin,
            ) => {
                (username_field_index != password_field_index)
                    .then_some(())
                    .ok_or(LoginSaveSelectionError::InvalidIndices)?;
                [username_field_index, password_field_index]
                    .into_iter()
                    .try_for_each(LoginCapturedFieldIndex::require_in_scope)
                    .map_err(Into::into)
            }
            (Self::ExplicitAuthentication, LoginSaveCaptureSource::ExplicitAuthentication) => {
                Ok(())
            }
            (Self::SubmittedLogin { .. }, LoginSaveCaptureSource::ExplicitAuthentication)
            | (Self::ExplicitAuthentication, LoginSaveCaptureSource::SubmittedLogin) => {
                Err(LoginSaveSelectionError::SourceMismatch)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoginCaptureError {
    #[error("invalid login capture timestamp")]
    InvalidTimestamp(#[from] crate::InvalidCompanionEpochMilliseconds),
    #[error("invalid login capture context")]
    InvalidContext,
    #[error("login capture values do not match its fields")]
    MismatchedValues,
    #[error("{0}")]
    InvalidMetadata(#[from] LoginObservationError),
}

impl LoginSubmissionCapture {
    fn validate_context(&self) -> Result<(), LoginCaptureError> {
        self.submitted_at.validate()?;
        if let 65.. = self.controls.len() {
            return Err(LoginObservationError::TooManyControls.into());
        }
        match self.fields.len() {
            count if count > MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT as usize => {
                return Err(LoginObservationError::TooManyFields.into());
            }
            _ => {}
        }
        let true = self
            .intent
            .context
            .authentication_page_observation_facts_is_admissible()
        else {
            return Err(LoginCaptureError::InvalidContext);
        };
        Ok(())
    }

    pub fn validate(&self) -> Result<(), LoginCaptureError> {
        self.validate_context()?;
        for metadata in &self.fields {
            metadata.validate_input_type()?;
            LoginFieldMetadata::from(metadata).validate()?;
        }
        Ok(())
    }

    /// Classify the capture; `values` are compared only to pair a password with
    /// its confirmation and are not retained.
    pub fn classify(
        self,
        values: &LoginCapturedValueMatches,
    ) -> Result<LoginSaveCaptureDecision, LoginCaptureError> {
        let true = values.len() == self.fields.len() else {
            return Err(LoginCaptureError::MismatchedValues);
        };
        self.validate_context()?;
        let mut observation = LoginSubmissionObservation::try_from(self.intent)?;
        for metadata in self.fields {
            observation = observation.add_field(metadata.try_into()?)?;
        }
        let decision = observation.classify(values);
        match decision {
            LoginSubmissionDecision::Captured {
                username_field_index,
                password_field_index,
                workflow_kind,
            } => Ok(LoginSaveCaptureDecision::SubmittedLogin {
                username_field_index,
                password_field_index,
                baseline: LoginSaveCaptureBaseline {
                    source: LoginSaveCaptureSource::SubmittedLogin,
                    submitted_at: self.submitted_at,
                    submitted_url: self.submitted_url,
                    captured_workflow: workflow_kind,
                    initial_auth_fields: LoginAuthFieldPresence::Present,
                    controls: self.controls,
                },
            }),
            LoginSubmissionDecision::ExplicitAuthentication { workflow_kind } => {
                match self.explicit_candidate {
                    LoginExplicitCandidatePresence::Present => {
                        Ok(LoginSaveCaptureDecision::ExplicitAuthentication {
                            baseline: LoginSaveCaptureBaseline {
                                source: LoginSaveCaptureSource::ExplicitAuthentication,
                                submitted_at: self.submitted_at,
                                submitted_url: self.submitted_url,
                                captured_workflow: workflow_kind,
                                initial_auth_fields: LoginAuthFieldPresence::Present,
                                controls: self.controls,
                            },
                        })
                    }
                    LoginExplicitCandidatePresence::Absent => Ok(LoginSaveCaptureDecision::Ignored),
                }
            }
            LoginSubmissionDecision::Ignored => Ok(LoginSaveCaptureDecision::Ignored),
        }
    }
}
