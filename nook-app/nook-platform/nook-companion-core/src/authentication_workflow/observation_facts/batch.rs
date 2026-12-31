use super::AuthenticationPageObservationFacts;
use crate::{
    AuthenticationObservationBindingError, AuthenticationPageObservation,
    AuthenticationWorkflowMatch, AuthenticationWorkflowObservationIndex,
    MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS,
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
            _ => Err(AuthenticationObservationBindingError),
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
            _ => Err(AuthenticationObservationBindingError),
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

pub(super) struct SelectedFacts<'a> {
    pub(super) index: AuthenticationWorkflowObservationIndex,
    pub(super) selected: &'a AuthenticationPageObservationFacts,
}

impl<'a> BoundedFacts<'a> {
    pub(super) fn classify(&self) -> AuthenticationWorkflowMatch {
        let reduced = self
            .observations
            .iter()
            .map(AuthenticationPageObservationFacts::workflow_observation)
            .collect::<Vec<AuthenticationPageObservation>>();
        AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(&reduced)
    }

    pub(super) fn select(self) -> Result<SelectedFacts<'a>, AuthenticationObservationBindingError> {
        let AuthenticationWorkflowMatch::Matched(snapshot) = self.classify() else {
            return Err(AuthenticationObservationBindingError);
        };
        snapshot.observation_index.select_facts(&self)
    }
}

impl AuthenticationWorkflowObservationIndex {
    fn select_facts<'a>(
        self,
        batch: &BoundedFacts<'a>,
    ) -> Result<SelectedFacts<'a>, AuthenticationObservationBindingError> {
        let Self(position) = self;
        let selected = batch
            .observations
            .get(position as usize)
            .ok_or(AuthenticationObservationBindingError)?;
        Ok(SelectedFacts {
            index: self,
            selected,
        })
    }
}
