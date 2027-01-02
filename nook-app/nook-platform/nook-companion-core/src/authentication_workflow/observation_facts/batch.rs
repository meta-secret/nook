use super::AuthenticationPageObservationFacts;
use super::revalidation::ApprovedObservationCompatibility;
use crate::{
    AuthenticationObservationBindingError, AuthenticationObservationBindingToken,
    AuthenticationPageObservation, AuthenticationWorkflowMatch,
    AuthenticationWorkflowObservationIndex, MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS,
};
use serde::{Deserialize, Serialize};
use std::slice;
use tsify::Tsify;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationPageObservationFactsBatch {
    pub observations: Vec<AuthenticationPageObservationFacts>,
}

/// Exact validated slice, borrowed until classification or canonical binding.
/// Its serialized layout is the published ordered facts batch.
#[derive(Serialize)]
pub(in crate::authentication_workflow) struct BoundedFacts<'a> {
    observations: &'a [AuthenticationPageObservationFacts],
}

impl<'a> TryFrom<&'a AuthenticationPageObservationFactsBatch> for BoundedFacts<'a> {
    type Error = AuthenticationObservationBindingError;

    fn try_from(batch: &'a AuthenticationPageObservationFactsBatch) -> Result<Self, Self::Error> {
        let observations = batch.observations.as_slice();
        match observations.len() {
            1..=MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS
                if observations
                    .iter()
                    .all(AuthenticationPageObservationFacts::is_bounded) =>
            {
                Ok(Self { observations })
            }
            _ => Err(AuthenticationObservationBindingError::Rejected),
        }
    }
}

impl<'a> TryFrom<&'a AuthenticationPageObservationFacts> for BoundedFacts<'a> {
    type Error = AuthenticationObservationBindingError;

    fn try_from(facts: &'a AuthenticationPageObservationFacts) -> Result<Self, Self::Error> {
        match facts {
            page if page.is_bounded() => Ok(Self {
                observations: slice::from_ref(page),
            }),
            _ => Err(AuthenticationObservationBindingError::Rejected),
        }
    }
}

impl AuthenticationPageObservationFactsBatch {
    #[must_use]
    pub fn classify(&self) -> AuthenticationWorkflowMatch {
        match BoundedFacts::try_from(self) {
            Ok(batch) => batch.classify(),
            Err(_) => AuthenticationWorkflowMatch::Rejected,
        }
    }
}

struct SelectedFacts<'a> {
    index: AuthenticationWorkflowObservationIndex,
    selected: &'a AuthenticationPageObservationFacts,
}

impl BoundedFacts<'_> {
    pub(super) fn classify(&self) -> AuthenticationWorkflowMatch {
        let reduced = self
            .observations
            .iter()
            .map(AuthenticationPageObservationFacts::workflow_observation)
            .collect::<Vec<AuthenticationPageObservation>>();
        AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(&reduced)
    }

    pub(super) fn confirm_selection(
        self,
        approved: &AuthenticationPageObservationFacts,
    ) -> Result<AuthenticationWorkflowObservationIndex, AuthenticationObservationBindingError> {
        SelectedFacts::try_from(self)?.confirm(approved)
    }
}

impl<'a> TryFrom<BoundedFacts<'a>> for SelectedFacts<'a> {
    type Error = AuthenticationObservationBindingError;

    fn try_from(batch: BoundedFacts<'a>) -> Result<Self, Self::Error> {
        let AuthenticationWorkflowMatch::Matched(snapshot) = batch.classify() else {
            return Err(AuthenticationObservationBindingError::Rejected);
        };
        let index = snapshot.observation_index;
        Ok(Self {
            index,
            selected: index.select_facts(batch.observations)?,
        })
    }
}

impl SelectedFacts<'_> {
    /// Only the selected source and its original index may finish this check.
    fn confirm(
        self,
        approved: &AuthenticationPageObservationFacts,
    ) -> Result<AuthenticationWorkflowObservationIndex, AuthenticationObservationBindingError> {
        use ApprovedObservationCompatibility::Unchanged;
        let live = BoundedFacts::try_from(self.selected)?;
        let expected = BoundedFacts::try_from(approved)?;
        let semantics = live
            .classify()
            .approved_semantics_compatibility(expected.classify());
        let scope = self
            .selected
            .ceremony
            .authentication_context
            .approved_scope_compatibility(&approved.ceremony.authentication_context);
        let roles = self
            .selected
            .fields
            .approved_role_compatibility(approved.fields);
        let (Unchanged, Unchanged, Unchanged) = (scope, roles, semantics) else {
            return Err(AuthenticationObservationBindingError::Rejected);
        };
        let binding = AuthenticationObservationBindingToken::try_from(live)?;
        (binding == AuthenticationObservationBindingToken::try_from(expected)?)
            .then_some(self.index)
            .ok_or(AuthenticationObservationBindingError::Rejected)
    }
}
