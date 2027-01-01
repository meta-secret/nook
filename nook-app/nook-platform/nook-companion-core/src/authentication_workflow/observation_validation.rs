//! Validation for bounded authentication observation envelopes.

use super::AuthenticationPageObservation;

pub const MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT: u32 = 100;
pub const MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS: usize = 20;

impl AuthenticationPageObservation {
    // A bounded saturating total bounds each nonnegative password count as well.
    pub(super) fn validate_classifier_counts(
        &self,
    ) -> Result<(), super::AuthenticationWorkflowSnapshotError> {
        (self.username_field_count.is_within_observation_limit()
            && self.one_time_code_field_count.is_within_observation_limit()
            && self
                .matching_passkey_account_count
                .is_within_observation_limit()
            && self.password_field_count().is_within_observation_limit())
        .then_some(())
        .ok_or(super::AuthenticationWorkflowSnapshotError::Rejected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AuthenticationWorkflowMatch, AuthenticationWorkflowSnapshot,
        AuthenticationWorkflowSnapshotError,
    };

    #[test]
    fn validates_bounded_authentication_observation_envelopes() {
        let valid = [AuthenticationPageObservation {
            username_field_count: MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT.into(),
            ..Default::default()
        }];
        assert!(AuthenticationPageObservation::authentication_page_observations_are_valid(&valid));
        assert!(!AuthenticationPageObservation::authentication_page_observations_are_valid(&[]));

        let excessive_count = [AuthenticationPageObservation {
            current_password_field_count: (MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT + 1).into(),
            ..Default::default()
        }];
        assert!(
            !AuthenticationPageObservation::authentication_page_observations_are_valid(
                &excessive_count
            )
        );

        assert_eq!(
            AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(
                &excessive_count
            ),
            AuthenticationWorkflowMatch::Rejected
        );

        let combined_password_overflow = [AuthenticationPageObservation {
            current_password_field_count: (MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT / 2).into(),
            generic_password_field_count: (MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT / 2 + 1).into(),
            ..Default::default()
        }];
        assert!(
            !AuthenticationPageObservation::authentication_page_observations_are_valid(
                &combined_password_overflow
            )
        );

        let excessive_pages = vec![
            AuthenticationPageObservation::default();
            MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS + 1
        ];
        let rejected = AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(
            &excessive_pages,
        );
        assert_eq!(rejected, AuthenticationWorkflowMatch::Rejected);
        assert_eq!(
            AuthenticationWorkflowSnapshot::try_from(rejected),
            Err(AuthenticationWorkflowSnapshotError::Rejected)
        );
    }
}
