use crate::ControlDestinationEvidence;
use crate::page_field_classification::MAX_AUTHENTICATION_CONTROL_TEXT_BYTES;
use crate::{AuthenticationObservationBindingError, CanonicalControlDestination};
use crate::{PageControlActionability, PageControlSubmissionMethod};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

/// Effective credential-submission route observed for an authentication scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationCredentialSubmissionFacts {
    pub actionability: PageControlActionability,
    pub method: PageControlSubmissionMethod,
    pub source_origin: String,
    pub form_identity: String,
    pub destination_identity: String,
}

impl AuthenticationCredentialSubmissionFacts {
    fn validate_bounds(&self) -> Result<(), AuthenticationObservationBindingError> {
        if matches!(self.method, PageControlSubmissionMethod::Absent)
            || self.form_identity.len() > MAX_AUTHENTICATION_CONTROL_TEXT_BYTES
        {
            return Err(AuthenticationObservationBindingError::Rejected);
        }
        CanonicalControlDestination::canonicalize_control_destination(
            ControlDestinationEvidence {
                source_origin: &self.source_origin,
                destination_identity: &self.destination_identity,
            },
        )?;
        Ok(())
    }
}

/// Whether a scope has an effective browser submission route to bind.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", content = "facts", rename_all = "kebab-case")]
pub enum AuthenticationCredentialSubmissionObservation {
    #[default]
    Absent,
    Observed(AuthenticationCredentialSubmissionFacts),
}

impl AuthenticationCredentialSubmissionObservation {
    pub(super) fn validate_bounds(&self) -> Result<(), AuthenticationObservationBindingError> {
        match self {
            Self::Absent => Ok(()),
            Self::Observed(facts) => facts.validate_bounds(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn submission() -> AuthenticationCredentialSubmissionFacts {
        AuthenticationCredentialSubmissionFacts {
            actionability: PageControlActionability::Actionable,
            method: PageControlSubmissionMethod::Post,
            source_origin: "https://example.test".to_owned(),
            form_identity: "login".to_owned(),
            destination_identity: "https://example.test/session".to_owned(),
        }
    }

    #[test]
    fn validates_complete_effective_submission_routes() -> anyhow::Result<()> {
        use std::error::Error;
        submission().validate_bounds()?;

        let mut absent_method = submission();
        absent_method.method = PageControlSubmissionMethod::Absent;
        assert!(matches!(
            absent_method.validate_bounds(),
            Err(AuthenticationObservationBindingError::Rejected)
        ));

        let mut malformed_destination = submission();
        malformed_destination.destination_identity = "not a destination".to_owned();
        let Err(error) = malformed_destination.validate_bounds() else {
            anyhow::bail!("invalid destination accepted");
        };
        assert!(
            error
                .source()
                .and_then(|source| source.source())
                .is_some_and(<dyn Error + 'static>::is::<url::ParseError>)
        );
        Ok(())
    }
}
