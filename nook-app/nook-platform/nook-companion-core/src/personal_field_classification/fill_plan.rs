//! Scope-wide personal fill planning anchored on the focused field.
//!
//! The host adds every input of the focused field's form scope in document
//! order; the position of each addition is its [`field::Index`]. Rust
//! classifies every field, selects the focused field's record group, and
//! returns the fields of that group. A kind recognized only from identity
//! words joins a plan at most once; explicitly tokenized fields always join.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::{
    ClassifiedPersonalField, PersonalFieldClassification, PersonalFieldEvidence,
    PersonalFieldGroup, PersonalFieldKind,
};
use crate::PageInputFieldObservation;
use crate::credential_fill::field::{self, CredentialFieldPosition};

/// One planned field and the personal value it receives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct PersonalFillField {
    #[tsify(type = "{ value: number }")]
    pub index: field::Index,
    #[tsify(type = "keyof typeof PersonalFieldKind")]
    pub kind: PersonalFieldKind,
}

/// Host-executable personal fill plan for one record group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct PersonalFillPlan {
    #[tsify(type = "keyof typeof PersonalFieldGroup")]
    pub group: PersonalFieldGroup,
    pub fields: Vec<PersonalFillField>,
}

/// Why the focused field offers no personal fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum PersonalFillUnavailability {
    /// The host marked no field of the scope as focused.
    FocusedFieldMissing,
    /// The host marked more than one field of the scope as focused.
    MultipleFocusedFields,
    /// The scope exceeds the portable observed-field limit.
    TooManyObservedFields,
    /// The focused field accepts no personal value.
    FocusedFieldUnclassified,
}

/// Whether the focused field offers a personal fill, and its plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum PersonalFillOpportunity {
    Unavailable(PersonalFillUnavailability),
    Available(PersonalFillPlan),
}

impl From<PersonalFillPlan> for PersonalFillOpportunity {
    fn from(plan: PersonalFillPlan) -> Self {
        Self::Available(plan)
    }
}

/// The host can mark any input, including an unclassified one, as focused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScopeField {
    Focused(PersonalFieldClassification),
    Other(PersonalFieldClassification),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ScopeObservations {
    Collecting(Vec<ScopeField>),
    Oversized,
}

/// Only the classification and document position survive the browser observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalFillScope {
    observations: ScopeObservations,
}

impl Default for PersonalFillScope {
    fn default() -> Self {
        Self::new()
    }
}

impl PersonalFillScope {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            observations: ScopeObservations::Collecting(Vec::new()),
        }
    }

    /// Add the next unfocused scope field.
    #[must_use]
    pub fn with_field(self, observation: &PageInputFieldObservation) -> Self {
        self.observe(ScopeField::Other(observation.into()))
    }

    /// Add the next scope field and mark it as the focused field.
    #[must_use]
    pub fn with_focused_field(self, observation: &PageInputFieldObservation) -> Self {
        self.observe(ScopeField::Focused(observation.into()))
    }

    fn observe(self, field: ScopeField) -> Self {
        let observations = match self.observations {
            ScopeObservations::Collecting(mut fields)
                if fields.len() < crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT as usize =>
            {
                fields.push(field);
                ScopeObservations::Collecting(fields)
            }
            ScopeObservations::Collecting(_) | ScopeObservations::Oversized => {
                ScopeObservations::Oversized
            }
        };
        Self { observations }
    }

    /// Plan the focused field's record group across the scope.
    #[must_use]
    pub fn plan(&self) -> PersonalFillOpportunity {
        match FocusedGroup::try_from(self) {
            Ok(group) => PersonalFillOpportunity::from(PersonalFillPlan::from(group)),
            Err(reason) => PersonalFillOpportunity::Unavailable(reason),
        }
    }
}

/// One classified focus bound to the same bounded slice that will be planned.
struct FocusedGroup<'a> {
    fields: &'a [ScopeField],
    anchor: ClassifiedPersonalField,
    index: field::Index,
}

impl<'a> TryFrom<&'a PersonalFillScope> for FocusedGroup<'a> {
    type Error = PersonalFillUnavailability;

    fn try_from(scope: &'a PersonalFillScope) -> Result<Self, Self::Error> {
        let ScopeObservations::Collecting(fields) = &scope.observations else {
            return Err(Self::Error::TooManyObservedFields);
        };
        let mut focus = Err(Self::Error::FocusedFieldMissing);
        for (entry, position) in fields
            .iter()
            .zip((0_u32..).map(CredentialFieldPosition::from))
        {
            let ScopeField::Focused(classification) = entry else {
                continue;
            };
            let Err(Self::Error::FocusedFieldMissing) = focus else {
                return Err(Self::Error::MultipleFocusedFields);
            };
            focus = match classification {
                PersonalFieldClassification::Unclassified => {
                    Err(Self::Error::FocusedFieldUnclassified)
                }
                PersonalFieldClassification::Classified(anchor) => Ok(Self {
                    fields,
                    anchor: *anchor,
                    index: position.into(),
                }),
            };
        }
        focus
    }
}

impl From<FocusedGroup<'_>> for PersonalFillPlan {
    fn from(scope: FocusedGroup<'_>) -> Self {
        let group = scope.anchor.group;
        let mut claimed = HashSet::from([scope.anchor.kind]);
        for entry in scope.fields {
            match entry {
                ScopeField::Other(PersonalFieldClassification::Classified(field))
                    if field.group == group
                        && field.evidence == PersonalFieldEvidence::Autocomplete =>
                {
                    claimed.insert(field.kind);
                }
                ScopeField::Focused(_) | ScopeField::Other(_) => {}
            }
        }
        let mut fields = Vec::new();
        for (entry, position) in scope
            .fields
            .iter()
            .zip((0_u32..).map(CredentialFieldPosition::from))
        {
            match entry {
                ScopeField::Focused(_) => fields.push(PersonalFillField {
                    index: scope.index,
                    kind: scope.anchor.kind,
                }),
                ScopeField::Other(PersonalFieldClassification::Classified(field))
                    if field.group == group
                        && (field.evidence == PersonalFieldEvidence::Autocomplete
                            || claimed.insert(field.kind)) =>
                {
                    fields.push(PersonalFillField {
                        index: position.into(),
                        kind: field.kind,
                    });
                }
                ScopeField::Other(_) => {}
            }
        }
        Self { group, fields }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OneTimeCodeEntryEvidence, PageInputType, PageLoginContext};

    struct InputFixture;

    impl InputFixture {
        fn text(identity_text: &str) -> PageInputFieldObservation {
            PageInputFieldObservation {
                input_type: PageInputType::Text,
                disabled: false,
                read_only: false,
                autocomplete_tokens: Vec::new(),
                identity_text: identity_text.to_owned(),
                login_context: PageLoginContext::Unrelated,
                one_time_code_entry: OneTimeCodeEntryEvidence::Unobserved,
            }
        }

        fn tokens(tokens: &[&str]) -> PageInputFieldObservation {
            PageInputFieldObservation {
                autocomplete_tokens: tokens.iter().map(|token| (*token).to_owned()).collect(),
                ..Self::text("field")
            }
        }

        fn password() -> PageInputFieldObservation {
            PageInputFieldObservation {
                input_type: PageInputType::Password,
                ..Self::tokens(&["new-password"])
            }
        }
    }

    fn planned(index: u32, kind: PersonalFieldKind) -> PersonalFillField {
        PersonalFillField {
            index: CredentialFieldPosition::from(index).into(),
            kind,
        }
    }

    #[test]
    fn sign_up_form_plans_person_fields_and_skips_credentials() {
        let scope = PersonalFillScope::new()
            .with_focused_field(&InputFixture::text("First name"))
            .with_field(&InputFixture::text("Last name"))
            .with_field(&PageInputFieldObservation {
                input_type: PageInputType::Email,
                ..InputFixture::tokens(&["email"])
            })
            .with_field(&InputFixture::tokens(&["username"]))
            .with_field(&InputFixture::password())
            .with_field(&InputFixture::tokens(&["tel"]))
            .with_field(&InputFixture::tokens(&["postal-code"]))
            .with_field(&InputFixture::tokens(&["bday"]));
        assert_eq!(
            scope.plan(),
            PersonalFillOpportunity::from(PersonalFillPlan {
                group: PersonalFieldGroup::Person,
                fields: vec![
                    planned(0, PersonalFieldKind::GivenName),
                    planned(1, PersonalFieldKind::FamilyName),
                    planned(2, PersonalFieldKind::Email),
                    planned(5, PersonalFieldKind::Phone),
                    planned(7, PersonalFieldKind::BirthDate),
                ],
            })
        );
    }

    #[test]
    fn address_form_plans_only_the_focused_group() {
        let scope = PersonalFillScope::new()
            .with_field(&InputFixture::tokens(&["name"]))
            .with_field(&InputFixture::tokens(&["shipping", "address-line1"]))
            .with_focused_field(&InputFixture::tokens(&["shipping", "address-line2"]))
            .with_field(&InputFixture::text("City"))
            .with_field(&InputFixture::text("State / Province"))
            .with_field(&InputFixture::text("ZIP code"))
            .with_field(&InputFixture::tokens(&["country"]))
            .with_field(&InputFixture::tokens(&["cc-number"]));
        assert_eq!(
            scope.plan(),
            PersonalFillOpportunity::from(PersonalFillPlan {
                group: PersonalFieldGroup::Address,
                fields: vec![
                    planned(1, PersonalFieldKind::AddressLine1),
                    planned(2, PersonalFieldKind::AddressLine2),
                    planned(3, PersonalFieldKind::AddressLevel2),
                    planned(4, PersonalFieldKind::AddressLevel1),
                    planned(5, PersonalFieldKind::PostalCode),
                    planned(6, PersonalFieldKind::CountryCode),
                ],
            })
        );
    }

    #[test]
    fn card_form_plans_card_fields() {
        let scope = PersonalFillScope::new()
            .with_field(&InputFixture::tokens(&["cc-name"]))
            .with_focused_field(&InputFixture::tokens(&["cc-number"]))
            .with_field(&InputFixture::tokens(&["cc-exp-month"]))
            .with_field(&InputFixture::tokens(&["cc-exp-year"]))
            .with_field(&InputFixture::text("CVC"))
            .with_field(&InputFixture::tokens(&["billing", "postal-code"]));
        assert_eq!(
            scope.plan(),
            PersonalFillOpportunity::from(PersonalFillPlan {
                group: PersonalFieldGroup::Card,
                fields: vec![
                    planned(0, PersonalFieldKind::CardholderName),
                    planned(1, PersonalFieldKind::CardNumber),
                    planned(2, PersonalFieldKind::CardExpirationMonth),
                    planned(3, PersonalFieldKind::CardExpirationYear),
                    planned(4, PersonalFieldKind::CardSecurityCode),
                ],
            })
        );
    }

    #[test]
    fn identity_word_kinds_join_at_most_once_but_explicit_tokens_repeat() {
        let scope = PersonalFillScope::new()
            .with_field(&InputFixture::text("Phone"))
            .with_field(&InputFixture::text("Phone"))
            .with_focused_field(&InputFixture::text("Email"))
            .with_field(&InputFixture::text("Confirm email"))
            .with_field(&InputFixture::tokens(&["home", "tel"]))
            .with_field(&InputFixture::tokens(&["work", "tel"]));
        assert_eq!(
            scope.plan(),
            PersonalFillOpportunity::from(PersonalFillPlan {
                group: PersonalFieldGroup::Person,
                fields: vec![
                    planned(2, PersonalFieldKind::Email),
                    planned(4, PersonalFieldKind::Phone),
                    planned(5, PersonalFieldKind::Phone),
                ],
            })
        );
    }

    #[test]
    fn focused_identity_word_field_claims_its_kind_first() {
        let scope = PersonalFillScope::new()
            .with_field(&InputFixture::text("City"))
            .with_focused_field(&InputFixture::text("Town"));
        assert_eq!(
            scope.plan(),
            PersonalFillOpportunity::from(PersonalFillPlan {
                group: PersonalFieldGroup::Address,
                fields: vec![planned(1, PersonalFieldKind::AddressLevel2)],
            })
        );
    }

    #[test]
    fn unclassified_focus_yields_an_explicit_unavailable_result() {
        for focused in [
            InputFixture::text("Message"),
            InputFixture::password(),
            InputFixture::tokens(&["username"]),
            PageInputFieldObservation {
                disabled: true,
                ..InputFixture::tokens(&["given-name"])
            },
            PageInputFieldObservation {
                read_only: true,
                ..InputFixture::tokens(&["cc-number"])
            },
            PageInputFieldObservation {
                login_context: PageLoginContext::Authentication,
                ..InputFixture::tokens(&["email"])
            },
        ] {
            let scope = PersonalFillScope::new()
                .with_field(&InputFixture::tokens(&["given-name"]))
                .with_focused_field(&focused);
            assert_eq!(
                scope.plan(),
                PersonalFillOpportunity::Unavailable(
                    PersonalFillUnavailability::FocusedFieldUnclassified
                )
            );
        }
    }

    #[test]
    fn malformed_scopes_fail_closed() {
        assert_eq!(
            PersonalFillScope::new()
                .with_field(&InputFixture::tokens(&["given-name"]))
                .plan(),
            PersonalFillOpportunity::Unavailable(PersonalFillUnavailability::FocusedFieldMissing)
        );
        assert_eq!(
            PersonalFillScope::default()
                .with_focused_field(&InputFixture::tokens(&["given-name"]))
                .with_focused_field(&InputFixture::tokens(&["family-name"]))
                .plan(),
            PersonalFillOpportunity::Unavailable(PersonalFillUnavailability::MultipleFocusedFields)
        );
        let oversized = (0..crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT).fold(
            PersonalFillScope::new().with_focused_field(&InputFixture::tokens(&["given-name"])),
            |scope, _| scope.with_field(&InputFixture::tokens(&["family-name"])),
        );
        assert_eq!(
            oversized.plan(),
            PersonalFillOpportunity::Unavailable(PersonalFillUnavailability::TooManyObservedFields)
        );
    }

    #[test]
    fn maximum_scope_still_plans() {
        let scope = (1..crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT).fold(
            PersonalFillScope::new().with_focused_field(&InputFixture::tokens(&["given-name"])),
            |scope, _| scope.with_field(&InputFixture::text("Message")),
        );
        assert_eq!(
            scope.plan(),
            PersonalFillOpportunity::from(PersonalFillPlan {
                group: PersonalFieldGroup::Person,
                fields: vec![planned(0, PersonalFieldKind::GivenName)],
            })
        );
    }

    #[test]
    fn serialization_preserves_source_names() -> anyhow::Result<()> {
        let plan = PersonalFillOpportunity::from(PersonalFillPlan {
            group: PersonalFieldGroup::Card,
            fields: vec![planned(3, PersonalFieldKind::CardNumber)],
        });
        assert_eq!(
            serde_json::to_string(&plan)?,
            r#"{"Available":{"group":"Card","fields":[{"index":{"value":3},"kind":"CardNumber"}]}}"#
        );
        assert_eq!(
            serde_json::to_string(&PersonalFillOpportunity::Unavailable(
                PersonalFillUnavailability::FocusedFieldUnclassified
            ))?,
            r#"{"Unavailable":"FocusedFieldUnclassified"}"#
        );
        Ok(())
    }
}
