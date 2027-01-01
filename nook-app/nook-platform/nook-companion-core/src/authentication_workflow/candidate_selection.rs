//! Selection policy for bounded browser authentication observations.

use super::{
    AuthenticationPageObservation, AuthenticationWorkflowAction, AuthenticationWorkflowKind,
    AuthenticationWorkflowMatch, AuthenticationWorkflowObservationIndex,
    AuthenticationWorkflowSnapshot,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Tsify, Deserialize,
)]
#[serde(try_from = "u8", into = "u8")]
#[tsify(type = "number")]
#[repr(u8)]
pub enum AuthenticationFormObservationPriority {
    #[default]
    UsernameOrPasskeyOnly = 1,
    PasswordForm = 2,
    GenericPassword = 3,
    CurrentPassword = 4,
    OneTimeCode = 5,
}

impl From<AuthenticationFormObservationPriority> for u8 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the browser form observation priority as its numeric rank"
        )
    )]
    fn from(value: AuthenticationFormObservationPriority) -> Self {
        value as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid authentication form observation priority")]
pub struct InvalidAuthenticationFormPriority;

impl TryFrom<u8> for AuthenticationFormObservationPriority {
    type Error = InvalidAuthenticationFormPriority;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::UsernameOrPasskeyOnly),
            2 => Ok(Self::PasswordForm),
            3 => Ok(Self::GenericPassword),
            4 => Ok(Self::CurrentPassword),
            5 => Ok(Self::OneTimeCode),
            _ => Err(InvalidAuthenticationFormPriority),
        }
    }
}

/// Rank one browser form observation before the host applies its bounded scan.
impl From<AuthenticationPageObservation> for AuthenticationFormObservationPriority {
    fn from(observation: AuthenticationPageObservation) -> Self {
        if observation.one_time_code_field_count.is_nonzero() {
            Self::OneTimeCode
        } else if observation.current_password_field_count.is_nonzero() {
            Self::CurrentPassword
        } else if observation.generic_password_field_count.is_single() {
            Self::GenericPassword
        } else if observation.password_field_count().is_nonzero() {
            Self::PasswordForm
        } else {
            Self::UsernameOrPasskeyOnly
        }
    }
}

impl From<AuthenticationWorkflowSnapshot> for AuthenticationWorkflowCandidatePriority {
    fn from(snapshot: AuthenticationWorkflowSnapshot) -> Self {
        match (snapshot.kind, snapshot.action) {
            (
                AuthenticationWorkflowKind::TotpEnrollment,
                AuthenticationWorkflowAction::SaveBackupCodes,
            ) => Self::RecoveryEnrollment,
            (
                AuthenticationWorkflowKind::TotpEnrollment,
                AuthenticationWorkflowAction::EnrollAuthenticator,
            ) => Self::Enrollment,
            (AuthenticationWorkflowKind::TotpEnrollment, _) => Self::VerificationOrChallenge,
            (AuthenticationWorkflowKind::TotpChallenge, _)
            | (AuthenticationWorkflowKind::Login, AuthenticationWorkflowAction::UsePasskey) => {
                Self::SecondFactorOrPasskeyUse
            }
            (AuthenticationWorkflowKind::Login, AuthenticationWorkflowAction::ContinueWithNook) => {
                Self::SavedLogin
            }
            (AuthenticationWorkflowKind::Login, AuthenticationWorkflowAction::CreatePasskey)
            | (AuthenticationWorkflowKind::PasswordChange, _)
            | (AuthenticationWorkflowKind::Signup, AuthenticationWorkflowAction::UsePasskey) => {
                Self::CredentialChangeOrPasskeySetup
            }
            (AuthenticationWorkflowKind::Signup, _) => Self::Signup,
            (AuthenticationWorkflowKind::Login, _) => Self::Login,
            (AuthenticationWorkflowKind::Manual, _) => Self::Manual,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum AuthenticationWorkflowCandidatePriority {
    Manual,
    Login,
    Signup,
    CredentialChangeOrPasskeySetup,
    SavedLogin,
    RecoveryEnrollment,
    SecondFactorOrPasskeyUse,
    Enrollment,
    VerificationOrChallenge,
}

/// The reduced browser contract has no detailed control evidence. It can
/// participate in ranking, never in binding or revalidation.
struct ReducedCandidates<'a> {
    observations: &'a [AuthenticationPageObservation],
}

impl<'a> TryFrom<&'a [AuthenticationPageObservation]> for ReducedCandidates<'a> {
    type Error = super::AuthenticationWorkflowSnapshotError;

    fn try_from(observations: &'a [AuthenticationPageObservation]) -> Result<Self, Self::Error> {
        use super::AuthenticationWorkflowSnapshotError::Rejected;
        match observations.len() {
            1..=super::MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS => {}
            _ => return Err(Rejected),
        }
        observations
            .iter()
            .try_for_each(AuthenticationPageObservation::validate_classifier_counts)?;
        Ok(Self { observations })
    }
}

impl ReducedCandidates<'_> {
    fn select(self) -> AuthenticationWorkflowMatch {
        self.observations
            .iter()
            .copied()
            .zip(0_u32..)
            .fold(
                CandidateSelection::Undetected,
                |selection, (page, position)| {
                    selection.consider(&IndexedObservation {
                        page,
                        index: position.into(),
                    })
                },
            )
            .into()
    }
}

impl AuthenticationPageObservation {
    /// The existing vault WASM validation export requires a boolean.
    #[must_use]
    pub fn authentication_page_observations_are_valid(
        observations: &[AuthenticationPageObservation],
    ) -> bool {
        ReducedCandidates::try_from(observations).is_ok()
    }
}

/// Only admitted observations enter ranking. A rejected batch is never a candidate.
struct IndexedObservation {
    page: AuthenticationPageObservation,
    index: AuthenticationWorkflowObservationIndex,
}

enum CandidateSelection {
    Undetected,
    Selected(AuthenticationWorkflowSnapshot),
}

impl CandidateSelection {
    #[must_use]
    fn consider(self, source: &IndexedObservation) -> Self {
        let AuthenticationWorkflowMatch::Matched(mut candidate) =
            AuthenticationWorkflowMatch::from(source.page)
        else {
            return self;
        };
        candidate.observation_index = source.index;
        match self {
            Self::Selected(current)
                if AuthenticationWorkflowCandidatePriority::from(current)
                    >= AuthenticationWorkflowCandidatePriority::from(candidate) =>
            {
                self
            }
            Self::Undetected | Self::Selected(_) => Self::Selected(candidate),
        }
    }
}

impl From<CandidateSelection> for AuthenticationWorkflowMatch {
    fn from(selection: CandidateSelection) -> Self {
        match selection {
            CandidateSelection::Undetected => Self::NoMatch,
            CandidateSelection::Selected(snapshot) => Self::Matched(snapshot),
        }
    }
}

impl AuthenticationWorkflowMatch {
    #[must_use]
    pub fn classify_authentication_workflow_candidates(
        observations: &[AuthenticationPageObservation],
    ) -> Self {
        match ReducedCandidates::try_from(observations) {
            Ok(batch) => batch.select(),
            Err(_) => Self::Rejected,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_default_and_deserialization_stay_within_the_closed_ranking() -> anyhow::Result<()> {
        assert_eq!(
            u8::from(AuthenticationFormObservationPriority::default()),
            1
        );

        for value in 1..=5 {
            let priority =
                serde_json::from_str::<AuthenticationFormObservationPriority>(&value.to_string())?;
            assert_eq!(u8::from(priority), value);
        }
        for unsupported in [0, 6, u8::MAX] {
            assert!(
                serde_json::from_str::<AuthenticationFormObservationPriority>(
                    &unsupported.to_string()
                )
                .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn signup_help_outranks_manual_passkey_login_takeover() -> anyhow::Result<()> {
        let signup = AuthenticationPageObservation {
            new_password_field_count: 1.into(),
            ..Default::default()
        };
        let manual_login = AuthenticationPageObservation {
            passkey_control_present: true,
            manual_checkpoint_present: true,
            ..Default::default()
        };

        for (observations, expected_index) in
            [([signup, manual_login], 0), ([manual_login, signup], 1)]
        {
            let snapshot = AuthenticationWorkflowSnapshot::try_from(
                AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(
                    &observations,
                ),
            )?;
            assert_eq!(snapshot.kind, AuthenticationWorkflowKind::Signup);
            assert_eq!(
                snapshot.action,
                AuthenticationWorkflowAction::GeneratePassword
            );
            assert_eq!(snapshot.observation_index, expected_index.into());
        }
        Ok(())
    }

    #[test]
    fn active_otp_verification_outranks_page_wide_enrollment_copy() -> anyhow::Result<()> {
        let otp = AuthenticationPageObservation {
            one_time_code_field_count: 1.into(),
            authenticator_setup_hint: true,
            backup_codes_hint: true,
            ..Default::default()
        };
        let recovery = AuthenticationPageObservation {
            username_field_count: 1.into(),
            authenticator_setup_hint: true,
            backup_codes_hint: true,
            ..Default::default()
        };
        let snapshot = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(&[
                recovery, otp,
            ]),
        )?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::TotpEnrollment);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::FillTotp);
        assert_eq!(snapshot.observation_index, 1.into());
        Ok(())
    }
}
