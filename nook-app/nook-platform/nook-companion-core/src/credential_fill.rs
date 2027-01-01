#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Portable credential-fill planning from validated field observations.
//!
//! The browser adapter reports only structural, non-secret field facts and
//! receives a typed fill plan in return. DOM lookup, value assignment, focus,
//! and submission stay in the host adapter; this module owns which field
//! receives which credential kind and which plans are safe to execute.
//!
//! No credential values enter this module. Serialized and generated contract
//! names remain identical to their Rust
//! source names.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::collections::HashSet;
use std::slice;

use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::wasm_bindgen;

mod focused_field;
mod google_two_step;
pub use focused_field::{
    FocusedCredentialOpportunity, FocusedCredentialSelection, FocusedCredentialSelectionUnavailable,
};
pub use google_two_step::{
    GoogleLoginAuthorizationGeneration, GoogleLoginContinuationDecision,
    GoogleLoginContinuationError, GoogleLoginElapsedMilliseconds, GoogleLoginIdentifierIntegrity,
    GoogleLoginPageObservation, GoogleLoginPageUrl, GoogleLoginPasswordOccupancy,
    GoogleLoginSelectionAuthority, GoogleLoginStartRequest, GoogleLoginUserIntent,
    GoogleTwoStepLoginContinuation,
};

/// Credential kind assigned to one field in a fill plan.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CredentialKind {
    Username,
    CurrentPassword,
}

/// Whether one page input was ignored or classified for credential filling.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CredentialFillFieldClassificationOutcome {
    Ignored,
    Observed,
}

/// Structural facts about fields in one observed authentication scope.
pub mod field {
    use serde::{Deserialize, Serialize};

    /// Zero-based document position sent through scalar browser getters and captures.
    #[derive(
        Debug,
        Clone,
        Copy,
        PartialEq,
        Eq,
        PartialOrd,
        Ord,
        Hash,
        Serialize,
        Deserialize,
        derive_more::From,
        tsify::Tsify,
    )]
    #[serde(transparent)]
    #[tsify(type = "number")]
    pub struct CredentialFieldPosition(u32);

    impl CredentialFieldPosition {
        pub(crate) const SCOPE_LIMIT: Self = Self(crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT);
    }

    /// Host-assigned identity for one field inside the observed scope.
    #[derive(
        Debug,
        Clone,
        Copy,
        PartialEq,
        Eq,
        PartialOrd,
        Ord,
        Hash,
        Serialize,
        Deserialize,
        derive_more::From,
    )]
    pub struct Index {
        value: CredentialFieldPosition,
    }

    impl Index {
        pub const ZERO: Self = Self {
            value: CredentialFieldPosition(0),
        };
        pub const ONE: Self = Self {
            value: CredentialFieldPosition(1),
        };
        pub const TWO: Self = Self {
            value: CredentialFieldPosition(2),
        };
        pub const THREE: Self = Self {
            value: CredentialFieldPosition(3),
        };
    }

    impl From<Index> for CredentialFieldPosition {
        fn from(index: Index) -> Self {
            index.value
        }
    }

    /// Scalar browser representation of the observation count.
    #[derive(
        Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, derive_more::From, tsify::Tsify,
    )]
    #[serde(transparent)]
    #[tsify(type = "number")]
    pub struct CredentialFieldCount(u32);

    /// Number of fields in an observed authentication scope.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, derive_more::From)]
    pub struct Count {
        value: CredentialFieldCount,
    }

    impl Count {
        /// Canonical maximum number of fields accepted in one observed scope.
        pub const MAXIMUM: Self = Self {
            value: CredentialFieldCount(crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT),
        };
    }

    impl From<Count> for CredentialFieldCount {
        fn from(count: Count) -> Self {
            count.value
        }
    }

    /// Credential role observed for a field that can receive a saved login value.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum CredentialRole {
        Username,
        Password(Password),
    }

    /// Password semantics observed for a credential field.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Password {
        Current,
        Generic,
    }

    /// Whether the host observed a credential field as writable.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Editability {
        Writable,
        Readonly,
    }

    /// Facts carried only by a field that can receive a saved login value.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Credential {
        pub field_index: Index,
        pub role: CredentialRole,
        pub editability: Editability,
    }

    /// Facts carried only by a new-password field.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct NewPassword {
        pub field_index: Index,
    }

    impl From<Index> for NewPassword {
        fn from(field_index: Index) -> Self {
            Self { field_index }
        }
    }

    /// Facts carried only by a one-time-code field.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OneTimeCode {
        pub field_index: Index,
    }

    impl From<Index> for OneTimeCode {
        fn from(field_index: Index) -> Self {
            Self { field_index }
        }
    }

    /// Host-observed field with variant-specific authentication semantics.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Observation {
        Credential(Credential),
        NewPassword(NewPassword),
        OneTimeCode(OneTimeCode),
    }

    impl From<Credential> for Observation {
        fn from(field: Credential) -> Self {
            Self::Credential(field)
        }
    }

    impl From<NewPassword> for Observation {
        fn from(field: NewPassword) -> Self {
            Self::NewPassword(field)
        }
    }

    impl From<OneTimeCode> for Observation {
        fn from(field: OneTimeCode) -> Self {
            Self::OneTimeCode(field)
        }
    }

    impl From<Observation> for Index {
        fn from(observation: Observation) -> Self {
            match observation {
                Observation::Credential(field) => field.field_index,
                Observation::NewPassword(field) => field.field_index,
                Observation::OneTimeCode(field) => field.field_index,
            }
        }
    }

    mod classification;
    pub use classification::{Classification, Ignored, Observed};

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn variant_payloads_preserve_their_field_index() {
            for observation in [
                Observation::from(Credential {
                    field_index: Index::ONE,
                    role: CredentialRole::Username,
                    editability: Editability::Writable,
                }),
                Observation::from(NewPassword::from(Index::ONE)),
                Observation::from(OneTimeCode::from(Index::ONE)),
            ] {
                assert_eq!(Index::from(observation), Index::ONE);
            }
        }

        #[test]
        fn serialization_preserves_source_names_and_payload_boundaries() -> anyhow::Result<()> {
            let count = Count::from(CredentialFieldCount::from(64));
            assert_eq!(serde_json::to_string(&count)?, r#"{"value":64}"#);
            let credential = Observation::from(Credential {
                field_index: Index::ZERO,
                role: CredentialRole::Username,
                editability: Editability::Writable,
            });
            assert_eq!(
                serde_json::to_string(&credential)?,
                r#"{"Credential":{"field_index":{"value":0},"role":"Username","editability":"Writable"}}"#
            );
            assert_eq!(
                serde_json::to_string(&Observation::from(NewPassword::from(Index::ONE)))?,
                r#"{"NewPassword":{"field_index":{"value":1}}}"#
            );
            assert_eq!(
                serde_json::to_string(&Observation::from(OneTimeCode::from(Index::TWO)))?,
                r#"{"OneTimeCode":{"field_index":{"value":2}}}"#
            );
            Ok(())
        }
    }
}

/// Why a fill plan cannot be produced for the observed fields.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum CredentialFillRejection {
    /// The host supplied more field observations than the portable boundary permits.
    #[error("the observed scope exceeds the field-count limit")]
    TooManyObservedFields,
    /// Two observations claim the same host field identity.
    #[error("the observed scope contains a duplicate field index")]
    DuplicateFieldIndex,
    /// Password reset and signup fields are outside login credential fill.
    #[error("the observed scope contains a new-password field")]
    NewPasswordFieldPresent,
    /// One-time-code fields require a separate second-factor operation.
    #[error("the observed scope contains a one-time-code field")]
    OneTimeCodeFieldPresent,
    /// No field in the observed scope can receive credentials.
    #[error("no field in the observed scope can receive credentials")]
    NoCredentialField,
    /// Every password field is read-only, so credential disclosure is blocked.
    #[error("every password field is read-only, so credential disclosure is blocked")]
    PasswordFieldsReadonly,
    /// The scope contains multiple password fields that cannot be resolved
    /// into one current-password target.
    #[error("the observed scope has multiple login-password fields")]
    AmbiguousPasswordField,
    /// The scope contains multiple writable username targets.
    #[error("the observed scope has multiple writable username fields")]
    AmbiguousUsernameField,
}

/// Whether credential-fill planning produced a plan or a typed rejection.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CredentialFillPlanningOutcome {
    Planned,
    Rejected,
}

/// Rust-owned decision for which field receives which credential kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub field_index: field::Index,
    pub credential: CredentialKind,
}

/// An ordered login fill. Unlike the wire projection this cannot be
/// constructed by deserializing an arbitrary list of assignments.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Plan {
    assignments: OrderedAssignments,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
enum OrderedAssignments {
    Username([WritableUsername; 1]),
    Password([WritablePassword; 1]),
    Login(WritableUsername, WritablePassword),
}

impl Plan {
    /// Build typed host assignments in document-independent username-first order.
    pub fn project_assignments(&self) -> impl Iterator<Item = Assignment> {
        let (usernames, passwords): (&[WritableUsername], &[WritablePassword]) =
            match &self.assignments {
                OrderedAssignments::Username(username) => (username, &[]),
                OrderedAssignments::Password(password) => (&[], password),
                OrderedAssignments::Login(username, password) => {
                    (slice::from_ref(username), slice::from_ref(password))
                }
            };
        usernames
            .iter()
            .cloned()
            .map(Assignment::from)
            .chain(passwords.iter().cloned().map(Assignment::from))
    }
}

pub(crate) enum SubmittedLoginTargets {
    Partial,
    Pair {
        username: field::Index,
        password: field::Index,
    },
}

impl From<Plan> for SubmittedLoginTargets {
    fn from(plan: Plan) -> Self {
        match plan.assignments {
            OrderedAssignments::Username(_) | OrderedAssignments::Password(_) => Self::Partial,
            OrderedAssignments::Login(WritableUsername(username), WritablePassword(password)) => {
                Self::Pair { username, password }
            }
        }
    }
}

/// Host collection stops retaining inputs when the portable limit is crossed.
#[derive(Default)]
pub struct Observations {
    fields: Vec<field::Observation>,
}

impl Observations {
    pub fn observe(mut self, field: field::Observation) -> Result<Self, CredentialFillRejection> {
        match self.fields.len() {
            n if n < crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT as usize => {
                self.fields.push(field);
                Ok(self)
            }
            _ => Err(CredentialFillRejection::TooManyObservedFields),
        }
    }
}

/// Borrowing freezes the exact checked slice while target selection runs.
pub struct LoginScope<'a> {
    fields: &'a [field::Observation],
}

impl<'a> TryFrom<&'a Observations> for LoginScope<'a> {
    type Error = CredentialFillRejection;

    fn try_from(observations: &'a Observations) -> Result<Self, Self::Error> {
        Self::try_from(observations.fields.as_slice())
    }
}

impl<'a> TryFrom<&'a [field::Observation]> for LoginScope<'a> {
    type Error = CredentialFillRejection;

    fn try_from(fields: &'a [field::Observation]) -> Result<Self, Self::Error> {
        match fields.len() {
            n if n > crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT as usize => {
                return Err(CredentialFillRejection::TooManyObservedFields);
            }
            _ => {}
        }
        let mut indices = HashSet::with_capacity(fields.len());
        for field in fields {
            indices
                .insert(field::Index::from(*field))
                .then_some(())
                .ok_or(CredentialFillRejection::DuplicateFieldIndex)?;
        }
        Ok(Self { fields })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(into = "Assignment")]
struct WritableUsername(field::Index);
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(into = "Assignment")]
struct WritablePassword(field::Index);

enum LoginField {
    Username(WritableUsername),
    Password(WritablePassword),
    ReadonlyUsername,
    ReadonlyPassword,
    NewPassword,
    OneTimeCode,
}

impl From<field::Observation> for LoginField {
    fn from(observation: field::Observation) -> Self {
        use field::{CredentialRole, Editability, Observation};
        let credential = match observation {
            Observation::NewPassword(_) => return Self::NewPassword,
            Observation::OneTimeCode(_) => return Self::OneTimeCode,
            Observation::Credential(credential) => credential,
        };
        match (credential.role, credential.editability) {
            (CredentialRole::Username, Editability::Writable) => {
                Self::Username(WritableUsername(credential.field_index))
            }
            (CredentialRole::Password(_), Editability::Writable) => {
                Self::Password(WritablePassword(credential.field_index))
            }
            (CredentialRole::Username, Editability::Readonly) => Self::ReadonlyUsername,
            (CredentialRole::Password(_), Editability::Readonly) => Self::ReadonlyPassword,
        }
    }
}

impl From<WritableUsername> for Assignment {
    fn from(WritableUsername(field_index): WritableUsername) -> Self {
        Self {
            field_index,
            credential: CredentialKind::Username,
        }
    }
}

impl From<WritablePassword> for Assignment {
    fn from(WritablePassword(field_index): WritablePassword) -> Self {
        Self {
            field_index,
            credential: CredentialKind::CurrentPassword,
        }
    }
}

enum UsernameTarget {
    Absent,
    Writable(WritableUsername),
    Ambiguous,
}

enum PasswordTarget {
    Absent,
    Writable(WritablePassword),
    Readonly,
    Ambiguous,
}

impl LoginScope<'_> {
    /// Resolve all blockers before disclosing either assignment. A new password
    /// outranks OTP, which in turn outranks ambiguous login targets.
    pub fn plan(self) -> Result<Plan, CredentialFillRejection> {
        let mut username = UsernameTarget::Absent;
        let mut password = PasswordTarget::Absent;
        let mut second_factor = Ok(());
        for field in self.fields.iter().copied().map(LoginField::from) {
            match field {
                LoginField::NewPassword => {
                    return Err(CredentialFillRejection::NewPasswordFieldPresent);
                }
                LoginField::OneTimeCode => {
                    second_factor = Err(CredentialFillRejection::OneTimeCodeFieldPresent);
                }
                LoginField::ReadonlyUsername => {}
                LoginField::Username(target) => username = username.include(target),
                LoginField::Password(target) => {
                    password = password.include(PasswordTarget::Writable(target));
                }
                LoginField::ReadonlyPassword => {
                    password = password.include(PasswordTarget::Readonly);
                }
            }
        }
        second_factor?;
        let assignments = match (username, password) {
            (UsernameTarget::Ambiguous, _) => {
                return Err(CredentialFillRejection::AmbiguousUsernameField);
            }
            (_, PasswordTarget::Ambiguous) => {
                return Err(CredentialFillRejection::AmbiguousPasswordField);
            }
            (_, PasswordTarget::Readonly) => {
                return Err(CredentialFillRejection::PasswordFieldsReadonly);
            }
            (UsernameTarget::Absent, PasswordTarget::Absent) => {
                return Err(CredentialFillRejection::NoCredentialField);
            }
            (UsernameTarget::Writable(user), PasswordTarget::Absent) => {
                OrderedAssignments::Username([user])
            }
            (UsernameTarget::Absent, PasswordTarget::Writable(password)) => {
                OrderedAssignments::Password([password])
            }
            (UsernameTarget::Writable(user), PasswordTarget::Writable(password)) => {
                OrderedAssignments::Login(user, password)
            }
        };
        Ok(Plan { assignments })
    }
}

impl UsernameTarget {
    #[must_use]
    fn include(self, target: WritableUsername) -> Self {
        match self {
            Self::Absent => Self::Writable(target),
            Self::Writable(_) | Self::Ambiguous => Self::Ambiguous,
        }
    }
}

impl PasswordTarget {
    #[must_use]
    fn include(self, target: Self) -> Self {
        match self {
            Self::Absent => target,
            Self::Writable(_) | Self::Readonly | Self::Ambiguous => Self::Ambiguous,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use field::CredentialFieldPosition;

    #[derive(Deserialize)]
    struct SerializedPlan {
        assignments: Vec<Assignment>,
    }

    struct Fixture;

    impl Fixture {
        fn plan(fields: &[field::Observation]) -> Result<Plan, CredentialFillRejection> {
            LoginScope::try_from(fields)?.plan()
        }

        fn field(field_index: field::Index, role: field::CredentialRole) -> field::Observation {
            field::Credential {
                field_index,
                role,
                editability: field::Editability::Writable,
            }
            .into()
        }

        fn readonly_field(
            field_index: field::Index,
            role: field::CredentialRole,
        ) -> field::Observation {
            field::Credential {
                field_index,
                role,
                editability: field::Editability::Readonly,
            }
            .into()
        }

        fn new_password_field(field_index: field::Index) -> field::Observation {
            field::NewPassword::from(field_index).into()
        }

        fn one_time_code_field(field_index: field::Index) -> field::Observation {
            field::OneTimeCode::from(field_index).into()
        }

        fn login_form() -> Vec<field::Observation> {
            vec![
                Self::field(field::Index::ZERO, field::CredentialRole::Username),
                Self::field(
                    field::Index::ONE,
                    field::CredentialRole::Password(field::Password::Current),
                ),
            ]
        }
    }

    #[test]
    fn plans_username_only_fill_for_identifier_step() -> anyhow::Result<()> {
        let username_only = vec![Fixture::field(
            field::Index::TWO,
            field::CredentialRole::Username,
        )];
        let plan = Fixture::plan(&username_only)?;
        assert_eq!(
            plan.project_assignments().collect::<Vec<_>>(),
            vec![Assignment {
                field_index: field::Index::TWO,
                credential: CredentialKind::Username,
            }]
        );
        Ok(())
    }

    #[test]
    fn plans_password_only_fill_for_password_step() -> anyhow::Result<()> {
        let password_only = vec![Fixture::field(
            field::Index::ZERO,
            field::CredentialRole::Password(field::Password::Current),
        )];
        let plan = Fixture::plan(&password_only)?;
        assert_eq!(
            plan.project_assignments().collect::<Vec<_>>(),
            vec![Assignment {
                field_index: field::Index::ZERO,
                credential: CredentialKind::CurrentPassword,
            }]
        );
        Ok(())
    }

    #[test]
    fn plans_a_single_generic_password_as_a_login_password() -> anyhow::Result<()> {
        let generic_login = vec![
            Fixture::field(field::Index::ZERO, field::CredentialRole::Username),
            Fixture::field(
                field::Index::ONE,
                field::CredentialRole::Password(field::Password::Generic),
            ),
        ];
        let plan = Fixture::plan(&generic_login)?;
        assert_eq!(
            plan.project_assignments().collect::<Vec<_>>(),
            vec![
                Assignment {
                    field_index: field::Index::ZERO,
                    credential: CredentialKind::Username,
                },
                Assignment {
                    field_index: field::Index::ONE,
                    credential: CredentialKind::CurrentPassword,
                },
            ]
        );
        Ok(())
    }

    #[test]
    fn fails_closed_without_credential_fields() {
        assert_eq!(
            Fixture::plan(&[]),
            Err(CredentialFillRejection::NoCredentialField)
        );
        let otp_only = vec![Fixture::one_time_code_field(field::Index::ZERO)];
        assert_eq!(
            Fixture::plan(&otp_only),
            Err(CredentialFillRejection::OneTimeCodeFieldPresent)
        );
        let new_password_only = vec![Fixture::new_password_field(field::Index::ZERO)];
        assert_eq!(
            Fixture::plan(&new_password_only),
            Err(CredentialFillRejection::NewPasswordFieldPresent)
        );
    }

    #[test]
    fn fails_closed_when_all_password_fields_are_readonly() {
        let readonly_password = vec![Fixture::readonly_field(
            field::Index::ZERO,
            field::CredentialRole::Password(field::Password::Current),
        )];
        assert_eq!(
            Fixture::plan(&readonly_password),
            Err(CredentialFillRejection::PasswordFieldsReadonly)
        );
    }

    #[test]
    fn fails_closed_on_mixed_or_multiple_login_password_fields() {
        for ambiguous in [
            vec![
                Fixture::field(
                    field::Index::ZERO,
                    field::CredentialRole::Password(field::Password::Current),
                ),
                Fixture::field(
                    field::Index::ONE,
                    field::CredentialRole::Password(field::Password::Generic),
                ),
            ],
            vec![
                Fixture::field(
                    field::Index::ZERO,
                    field::CredentialRole::Password(field::Password::Generic),
                ),
                Fixture::field(
                    field::Index::ONE,
                    field::CredentialRole::Password(field::Password::Generic),
                ),
            ],
        ] {
            assert_eq!(
                Fixture::plan(&ambiguous),
                Err(CredentialFillRejection::AmbiguousPasswordField)
            );
        }
    }

    #[test]
    fn fails_closed_on_duplicate_field_indices() {
        let index = field::Index::from(CredentialFieldPosition::from(4));
        let username = Fixture::field(index, field::CredentialRole::Username);
        for duplicate in [
            Fixture::field(
                index,
                field::CredentialRole::Password(field::Password::Current),
            ),
            Fixture::new_password_field(index),
            Fixture::one_time_code_field(index),
        ] {
            assert_eq!(
                Fixture::plan(&[username, duplicate]),
                Err(CredentialFillRejection::DuplicateFieldIndex)
            );
        }
    }

    #[test]
    fn accepts_the_maximum_observation_count() -> anyhow::Result<()> {
        let mut fields =
            Vec::with_capacity(crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT as usize);
        fields.push(Fixture::field(
            field::Index::ZERO,
            field::CredentialRole::Username,
        ));
        fields.extend(
            (1..crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT)
                .map(CredentialFieldPosition::from)
                .map(|position| {
                    Fixture::readonly_field(position.into(), field::CredentialRole::Username)
                }),
        );

        let plan = Fixture::plan(&fields)?;
        assert_eq!(
            plan.project_assignments().collect::<Vec<_>>(),
            vec![Assignment {
                field_index: field::Index::ZERO,
                credential: CredentialKind::Username,
            }]
        );
        Ok(())
    }

    #[test]
    fn rejects_overflow_before_scanning_duplicate_indices() {
        let unique = (0..=crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT)
            .map(CredentialFieldPosition::from)
            .map(|position| {
                Fixture::readonly_field(position.into(), field::CredentialRole::Username)
            })
            .collect::<Vec<_>>();
        assert!(matches!(
            LoginScope::try_from(unique.as_slice()),
            Err(CredentialFillRejection::TooManyObservedFields)
        ));
        let fields = vec![
            Fixture::field(field::Index::ZERO, field::CredentialRole::Username);
            crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT as usize + 1
        ];
        assert_eq!(
            Fixture::plan(&fields),
            Err(CredentialFillRejection::TooManyObservedFields)
        );
    }

    #[test]
    fn fails_closed_on_multiple_writable_username_fields() {
        let ambiguous = vec![
            Fixture::field(field::Index::ZERO, field::CredentialRole::Username),
            Fixture::field(field::Index::ONE, field::CredentialRole::Username),
        ];
        assert_eq!(
            Fixture::plan(&ambiguous),
            Err(CredentialFillRejection::AmbiguousUsernameField)
        );
    }

    #[test]
    fn rejects_unsafe_scope_before_planning_username_only_fill() {
        for (unsafe_field, expected) in [
            (
                Fixture::new_password_field(field::Index::ONE),
                CredentialFillRejection::NewPasswordFieldPresent,
            ),
            (
                Fixture::one_time_code_field(field::Index::ONE),
                CredentialFillRejection::OneTimeCodeFieldPresent,
            ),
        ] {
            let fields = vec![
                Fixture::field(field::Index::ZERO, field::CredentialRole::Username),
                unsafe_field,
            ];
            assert_eq!(Fixture::plan(&fields), Err(expected));
        }
    }

    #[test]
    fn skips_readonly_username_but_still_plans_password_fill() -> anyhow::Result<()> {
        let fields = vec![
            Fixture::readonly_field(field::Index::ZERO, field::CredentialRole::Username),
            Fixture::field(
                field::Index::ONE,
                field::CredentialRole::Password(field::Password::Current),
            ),
        ];
        let plan = Fixture::plan(&fields)?;
        assert_eq!(
            plan.project_assignments().collect::<Vec<_>>(),
            vec![Assignment {
                field_index: field::Index::ONE,
                credential: CredentialKind::CurrentPassword,
            }]
        );
        Ok(())
    }

    #[test]
    fn contract_serialization_preserves_rust_source_names() -> anyhow::Result<()> {
        for (value, expected) in [
            (CredentialKind::Username, r#""Username""#),
            (CredentialKind::CurrentPassword, r#""CurrentPassword""#),
        ] {
            assert_eq!(serde_json::to_string(&value)?, expected);
        }
        for (value, expected) in [
            (field::CredentialRole::Username, r#""Username""#),
            (
                field::CredentialRole::Password(field::Password::Current),
                r#"{"Password":"Current"}"#,
            ),
            (
                field::CredentialRole::Password(field::Password::Generic),
                r#"{"Password":"Generic"}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&value)?, expected);
        }
        for (value, expected) in [
            (field::Editability::Writable, r#""Writable""#),
            (field::Editability::Readonly, r#""Readonly""#),
        ] {
            assert_eq!(serde_json::to_string(&value)?, expected);
        }
        for (value, expected) in [
            (
                CredentialFillRejection::TooManyObservedFields,
                r#""TooManyObservedFields""#,
            ),
            (
                CredentialFillRejection::DuplicateFieldIndex,
                r#""DuplicateFieldIndex""#,
            ),
            (
                CredentialFillRejection::NewPasswordFieldPresent,
                r#""NewPasswordFieldPresent""#,
            ),
            (
                CredentialFillRejection::OneTimeCodeFieldPresent,
                r#""OneTimeCodeFieldPresent""#,
            ),
            (
                CredentialFillRejection::NoCredentialField,
                r#""NoCredentialField""#,
            ),
            (
                CredentialFillRejection::PasswordFieldsReadonly,
                r#""PasswordFieldsReadonly""#,
            ),
            (
                CredentialFillRejection::AmbiguousPasswordField,
                r#""AmbiguousPasswordField""#,
            ),
            (
                CredentialFillRejection::AmbiguousUsernameField,
                r#""AmbiguousUsernameField""#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&value)?, expected);
        }
        for (value, expected) in [
            (CredentialFillPlanningOutcome::Planned, r#""Planned""#),
            (CredentialFillPlanningOutcome::Rejected, r#""Rejected""#),
        ] {
            assert_eq!(serde_json::to_string(&value)?, expected);
        }

        assert_eq!(
            serde_json::to_string(&field::Index::ZERO)?,
            r#"{"value":0}"#
        );
        assert_eq!(
            serde_json::to_string(&field::CredentialFieldPosition::from(field::Index::TWO))?,
            "2"
        );
        assert_eq!(
            serde_json::to_string(&field::CredentialFieldCount::from(field::Count::MAXIMUM))?,
            crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT.to_string()
        );
        let plan = Fixture::plan(&Fixture::login_form())?;
        let serialized = serde_json::to_string(&plan)?;
        assert_eq!(
            serialized,
            r#"{"assignments":[{"field_index":{"value":0},"credential":"Username"},{"field_index":{"value":1},"credential":"CurrentPassword"}]}"#
        );
        let roundtrip: SerializedPlan = serde_json::from_str(&serialized)?;
        assert_eq!(
            roundtrip.assignments,
            plan.project_assignments().collect::<Vec<_>>()
        );
        Ok(())
    }
}
