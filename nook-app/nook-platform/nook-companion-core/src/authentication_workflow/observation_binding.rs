use super::AuthenticationPageObservationFactsBatch;
use super::observation_facts::BoundedFacts;
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use zeroize::Zeroizing;

/// Opaque canonical Rust binding for one ordered, bounded browser observation batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct AuthenticationObservationBindingToken(Zeroizing<String>);

#[derive(Debug, thiserror::Error)]
#[error("authentication observation facts cannot be bound")]
pub enum AuthenticationObservationBindingError {
    Rejected,
    Destination(#[from] crate::InvalidControlDestination),
    /// Only serializing the bounded typed facts can create this error.
    #[non_exhaustive]
    Encode(#[source] serde_json::Error),
}

impl TryFrom<&AuthenticationPageObservationFactsBatch> for AuthenticationObservationBindingToken {
    type Error = AuthenticationObservationBindingError;

    fn try_from(batch: &AuthenticationPageObservationFactsBatch) -> Result<Self, Self::Error> {
        BoundedFacts::try_from(batch)?.try_into()
    }
}

impl TryFrom<BoundedFacts<'_>> for AuthenticationObservationBindingToken {
    type Error = AuthenticationObservationBindingError;

    fn try_from(facts: BoundedFacts<'_>) -> Result<Self, Self::Error> {
        const OBSERVATION_BINDING_VERSION: &str = "nook-auth-observation-v1:";
        let canonical = Zeroizing::new(
            serde_json::to_string(&facts).map_err(AuthenticationObservationBindingError::Encode)?,
        );
        let mut binding = Zeroizing::new(String::with_capacity(
            OBSERVATION_BINDING_VERSION.len() + canonical.len(),
        ));
        binding.push_str(OBSERVATION_BINDING_VERSION);
        binding.push_str(&canonical);
        Ok(Self(binding))
    }
}

/// Compare current browser facts with a prior Rust-issued canonical binding.
impl AuthenticationObservationBindingToken {
    #[must_use]
    pub fn authentication_page_observation_facts_match_binding(
        binding: &AuthenticationObservationBindingToken,
        facts: &AuthenticationPageObservationFactsBatch,
    ) -> bool {
        AuthenticationObservationBindingToken::try_from(facts)
            .is_ok_and(|current| current == *binding)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AuthenticationCredentialSubmissionFacts, AuthenticationCredentialSubmissionObservation,
        AuthenticationFieldObservationFacts, AuthenticationPageObservationFacts,
        PageControlActionability, PageControlSubmissionMethod,
    };

    fn bound_password_observation() -> AuthenticationPageObservationFactsBatch {
        AuthenticationPageObservationFactsBatch {
            observations: vec![AuthenticationPageObservationFacts {
                fields: AuthenticationFieldObservationFacts {
                    current_password_field_count: 1.into(),
                    actionable_password_field_count: 1.into(),
                    ..Default::default()
                },
                credential_submission: AuthenticationCredentialSubmissionObservation::Observed(
                    AuthenticationCredentialSubmissionFacts {
                        actionability: PageControlActionability::Actionable,
                        method: PageControlSubmissionMethod::Post,
                        source_origin: "https://example.test".to_owned(),
                        form_identity: "login".to_owned(),
                        destination_identity: "https://example.test/session".to_owned(),
                    },
                ),
                ..Default::default()
            }],
        }
    }

    #[test]
    fn binds_only_the_exact_ordered_submission_and_field_facts() -> anyhow::Result<()> {
        let approved = bound_password_observation();
        let binding = AuthenticationObservationBindingToken::try_from(&approved)?;
        assert!(AuthenticationObservationBindingToken::authentication_page_observation_facts_match_binding(
            &binding, &approved
        ));

        let mut get_route = approved.clone();
        let Some(get_route_observation) = get_route.observations.first_mut() else {
            anyhow::bail!("bound password fixture must contain one observation");
        };
        let AuthenticationCredentialSubmissionObservation::Observed(submission) =
            &mut get_route_observation.credential_submission
        else {
            unreachable!();
        };
        submission.method = PageControlSubmissionMethod::Get;
        assert!(!AuthenticationObservationBindingToken::authentication_page_observation_facts_match_binding(
            &binding, &get_route
        ));

        let mut inert_route = approved.clone();
        let Some(inert_route_observation) = inert_route.observations.first_mut() else {
            anyhow::bail!("bound password fixture must contain one observation");
        };
        let AuthenticationCredentialSubmissionObservation::Observed(submission) =
            &mut inert_route_observation.credential_submission
        else {
            unreachable!();
        };
        submission.actionability = PageControlActionability::Inert;
        assert!(!AuthenticationObservationBindingToken::authentication_page_observation_facts_match_binding(
            &binding,
            &inert_route
        ));

        let mut readonly = approved;
        let Some(readonly_observation) = readonly.observations.first_mut() else {
            anyhow::bail!("bound password fixture must contain one observation");
        };
        readonly_observation.fields.actionable_password_field_count = 0.into();
        readonly_observation.fields.readonly_password_field_count = 1.into();
        assert!(!AuthenticationObservationBindingToken::authentication_page_observation_facts_match_binding(
            &binding, &readonly
        ));
        Ok(())
    }

    #[test]
    fn recovery_copy_and_its_binding_are_redacted_without_changing_the_wire() -> anyhow::Result<()>
    {
        let mut facts = bound_password_observation();
        let observation = facts
            .observations
            .first_mut()
            .ok_or_else(|| anyhow::anyhow!("missing observation"))?;
        observation.authenticator.backup_codes_copy = "CANARY-8675309".to_owned().into();
        assert!(!format!("{facts:?}").contains("CANARY-8675309"));
        let binding = AuthenticationObservationBindingToken::try_from(&facts)?;
        assert!(!format!("{binding:?}").contains("CANARY-8675309"));
        let encoded = serde_json::to_string(&binding)?;
        let round_trip: AuthenticationObservationBindingToken = serde_json::from_str(&encoded)?;
        assert!(AuthenticationObservationBindingToken::authentication_page_observation_facts_match_binding(&round_trip, &facts));
        Ok(())
    }

    #[test]
    fn rejects_empty_unbounded_and_incomplete_password_bindings() {
        assert!(
            AuthenticationObservationBindingToken::try_from(
                &AuthenticationPageObservationFactsBatch {
                    observations: Vec::new(),
                }
            )
            .is_err()
        );

        let mut incomplete = bound_password_observation();
        let Some(incomplete_observation) = incomplete.observations.first_mut() else {
            panic!("bound password fixture must contain one observation");
        };
        incomplete_observation
            .fields
            .actionable_password_field_count = 0.into();
        assert!(AuthenticationObservationBindingToken::try_from(&incomplete).is_err());
    }
}
