use super::{
    AuthenticationAuthenticatorSetupObservation, AuthenticationManualCheckpoint,
    AuthenticationWorkflowEvidence, AuthenticationWorkflowMatch, AuthenticatorEnrollmentProgress,
};
use crate::{
    AuthenticationBackupCodesEvidence, AuthenticationBackupCodesObservation,
    BackupCodeCandidatePresence,
};

pub(super) enum EnrollmentRecognition {
    Absent,
    Detected(AuthenticatorEnrollmentProgress),
}

impl From<&AuthenticationWorkflowEvidence> for EnrollmentRecognition {
    fn from(evidence: &AuthenticationWorkflowEvidence) -> Self {
        use AuthenticatorEnrollmentProgress::{Recovery, Setup, Verification};
        match evidence {
            page if matches!(
                page.backup_codes_hint,
                AuthenticationBackupCodesObservation::Present
            ) && page.one_time_code_field_count.is_zero() =>
            {
                Self::Detected(Recovery)
            }
            page if matches!(
                page.authenticator_setup_hint,
                AuthenticationAuthenticatorSetupObservation::Present
            ) && page.one_time_code_field_count.is_zero() =>
            {
                Self::Detected(Setup)
            }
            page if matches!(
                page.authenticator_setup_hint,
                AuthenticationAuthenticatorSetupObservation::Present
            ) || (matches!(
                page.manual_checkpoint_present,
                AuthenticationManualCheckpoint::Present
            ) && matches!(
                page.backup_codes_hint,
                AuthenticationBackupCodesObservation::Present
            )) =>
            {
                Self::Detected(Verification)
            }
            _ => Self::Absent,
        }
    }
}

/// Named values required by `AuthenticationWorkflowMatch::authentication_enrollment_workflow_match`.
#[derive(Clone, Copy)]
pub struct AuthenticationEnrollmentObservation<'a> {
    pub authenticator_setup_hint: AuthenticationAuthenticatorSetupObservation,
    pub backup_codes_copy: &'a str,
    pub manual_checkpoint_present: AuthenticationManualCheckpoint,
}

impl AuthenticationWorkflowMatch {
    #[must_use]
    pub fn authentication_enrollment_workflow_match(
        request: AuthenticationEnrollmentObservation<'_>,
    ) -> AuthenticationWorkflowMatch {
        let AuthenticationEnrollmentObservation {
            authenticator_setup_hint,
            backup_codes_copy,
            manual_checkpoint_present,
        } = request;
        if backup_codes_copy.len() > crate::MAX_AUTHENTICATION_CONTROL_TEXT_BYTES {
            return AuthenticationWorkflowMatch::Rejected;
        }
        let backup_codes_hint =
            AuthenticationBackupCodesObservation::classify_authentication_backup_codes_observation(
                AuthenticationBackupCodesEvidence {
                    text: backup_codes_copy,
                    candidate_presence: BackupCodeCandidatePresence::Absent,
                },
            );
        (AuthenticationWorkflowEvidence {
            manual_checkpoint_present,
            authenticator_setup_hint,
            backup_codes_hint,
            ..AuthenticationWorkflowEvidence::default()
        })
        .classify_authentication_workflow()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AuthenticationWorkflowAction;

    #[test]
    fn enrollment_fast_path_preserves_recovery_precedence() {
        let AuthenticationWorkflowMatch::Matched(snapshot) =
            AuthenticationWorkflowMatch::authentication_enrollment_workflow_match(
                AuthenticationEnrollmentObservation {
                    authenticator_setup_hint: true.into(),
                    backup_codes_copy: "Save your recovery codes",
                    manual_checkpoint_present: false.into(),
                },
            )
        else {
            panic!("expected a selected enrollment workflow");
        };
        assert_eq!(
            snapshot.action,
            AuthenticationWorkflowAction::SaveBackupCodes
        );
    }
}
