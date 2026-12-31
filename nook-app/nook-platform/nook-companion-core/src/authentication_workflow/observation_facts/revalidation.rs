use super::{
    AuthenticationPageObservationFacts, AuthenticationPageObservationFactsBatch, BoundedFacts,
};
use crate::{
    AuthenticationObservationBindingError, AuthenticationObservationBindingToken,
    AuthenticationPasskeyControlObservation, AuthenticationWorkflowMatch,
    AuthenticationWorkflowObservationIndex,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedAuthenticationWorkflowRevalidation {
    pub approved: AuthenticationPageObservationFacts,
    pub live: AuthenticationPageObservationFactsBatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ApprovedAuthenticationWorkflowDecision {
    Rejected,
    Matched {
        #[serde(rename = "observationIndex")]
        observation_index: AuthenticationWorkflowObservationIndex,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ApprovedObservationCompatibility {
    Unchanged,
    Changed,
}

/// The original browser batch must pass admission before account availability
/// from the approved observation can replace any reported values.
struct AdmittedRevalidation {
    approved: AuthenticationPageObservationFacts,
    binding: AuthenticationObservationBindingToken,
    live: AuthenticationPageObservationFactsBatch,
}

impl TryFrom<ApprovedAuthenticationWorkflowRevalidation> for AdmittedRevalidation {
    type Error = AuthenticationObservationBindingError;

    fn try_from(request: ApprovedAuthenticationWorkflowRevalidation) -> Result<Self, Self::Error> {
        let ApprovedAuthenticationWorkflowRevalidation { approved, live } = request;
        BoundedFacts::try_from(&live)?;
        let binding = BoundedFacts::try_from(&approved)?.try_into()?;
        Ok(Self {
            approved,
            binding,
            live,
        })
    }
}

impl AdmittedRevalidation {
    fn confirmed_index(
        mut self,
    ) -> Result<AuthenticationWorkflowObservationIndex, AuthenticationObservationBindingError> {
        use ApprovedObservationCompatibility::Unchanged;
        use AuthenticationPasskeyControlObservation::{Absent, Present};
        let accounts = &self.approved.authenticator;
        let approved_passkey = AuthenticationPasskeyControlObservation::from(
            accounts
                .detailed_passkey_control
                .authentication_passkey_control_evidence_is_safe(),
        );
        for facts in &mut self.live.observations {
            let authenticator = &mut facts.authenticator;
            let live_passkey = AuthenticationPasskeyControlObservation::from(
                authenticator
                    .detailed_passkey_control
                    .authentication_passkey_control_evidence_is_safe(),
            );
            authenticator.matching_passkey_account_count = match (approved_passkey, live_passkey) {
                (Absent, Present) => return Err(AuthenticationObservationBindingError),
                (Present, Present) => accounts.matching_passkey_account_count,
                (Absent | Present, Absent) => 0_u32.into(),
            };
            authenticator.passkey_account_availability = accounts.passkey_account_availability;
        }

        let selection = BoundedFacts::try_from(&self.live)?.select()?;
        let selected = selection.selected;
        let live = BoundedFacts::try_from(selected)?;
        let approved = BoundedFacts::try_from(&self.approved)?;
        let semantics = live
            .classify()
            .approved_semantics_compatibility(approved.classify());
        let scope = selected
            .ceremony
            .authentication_context
            .approved_scope_compatibility(&self.approved.ceremony.authentication_context);
        let roles = selected
            .fields
            .approved_role_compatibility(self.approved.fields);
        let binding = AuthenticationObservationBindingToken::try_from(live)?;
        let (Unchanged, Unchanged, Unchanged) = (scope, roles, semantics) else {
            return Err(AuthenticationObservationBindingError);
        };
        (binding == self.binding)
            .then_some(selection.index)
            .ok_or(AuthenticationObservationBindingError)
    }
}

impl ApprovedAuthenticationWorkflowRevalidation {
    /// Reclassify in the original observation order. Browser scope identity remains
    /// a host check on the selected index. This grants no execution authority.
    #[must_use]
    pub fn revalidate(self) -> ApprovedAuthenticationWorkflowDecision {
        match AdmittedRevalidation::try_from(self).and_then(AdmittedRevalidation::confirmed_index) {
            Ok(observation_index) => {
                ApprovedAuthenticationWorkflowDecision::Matched { observation_index }
            }
            Err(AuthenticationObservationBindingError) => {
                ApprovedAuthenticationWorkflowDecision::Rejected
            }
        }
    }
}

impl AuthenticationWorkflowMatch {
    fn approved_semantics_compatibility(self, approved: Self) -> ApprovedObservationCompatibility {
        use ApprovedObservationCompatibility::{Changed, Unchanged};
        match (self, approved) {
            (Self::NoMatch, Self::NoMatch) | (Self::Rejected, Self::Rejected) => Unchanged,
            (Self::Matched(live), Self::Matched(approved))
                if live.kind == approved.kind && live.action == approved.action =>
            {
                Unchanged
            }
            (Self::Matched(_), Self::Matched(_) | Self::Rejected | Self::NoMatch)
            | (Self::NoMatch, Self::Matched(_) | Self::Rejected)
            | (Self::Rejected, Self::Matched(_) | Self::NoMatch) => Changed,
        }
    }
}
