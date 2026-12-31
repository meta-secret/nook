//! Validation for bounded authentication observation envelopes.

use super::AuthenticationPageObservation;

pub const MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT: u32 = 100;
pub const MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS: usize = 20;

/// The reduced browser contract has no detailed control evidence. It can
/// participate in ranking, never in binding or revalidation.
pub(super) struct ReducedCandidates<'a> {
    observations: &'a [AuthenticationPageObservation],
}

impl<'a> TryFrom<&'a [AuthenticationPageObservation]> for ReducedCandidates<'a> {
    type Error = super::AuthenticationWorkflowSnapshotError;

    fn try_from(observations: &'a [AuthenticationPageObservation]) -> Result<Self, Self::Error> {
        use super::AuthenticationWorkflowSnapshotError::Rejected;
        match observations.len() {
            1..=MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS => {}
            _ => return Err(Rejected),
        }
        for observation in observations {
            match observation {
                page if page.username_field_count.is_within_observation_limit()
                    && page.one_time_code_field_count.is_within_observation_limit()
                    && page.matching_passkey_account_count.is_within_observation_limit()
                    // A bounded saturating total also bounds each nonnegative component.
                    && page.password_field_count().is_within_observation_limit() => {}
                _ => return Err(Rejected),
            }
        }
        Ok(Self { observations })
    }
}

impl ReducedCandidates<'_> {
    pub(super) fn select(self) -> super::AuthenticationWorkflowMatch {
        use super::candidate_selection::{CandidateSelection, IndexedObservation};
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AuthenticationWorkflowMatch, AuthenticationWorkflowSnapshotError};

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
            rejected.snapshot(),
            Err(AuthenticationWorkflowSnapshotError::Rejected)
        );
    }
}
