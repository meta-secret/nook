//! WASM-owned objects for portable credential-fill planning.

use crate::WasmValueError;
use crate::page_form_policy::NookPageInputFieldObservation;
use nook_companion_core::credential_fill::{self, field};
use wasm_bindgen::prelude::wasm_bindgen;

pub use credential_fill::FocusedCredentialOpportunity;
use credential_fill::FocusedCredentialSelection;

#[wasm_bindgen]
pub struct FocusedCredentialRecognition {
    opportunity: FocusedCredentialOpportunity,
}

#[wasm_bindgen]
impl FocusedCredentialRecognition {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn opportunity(&self) -> FocusedCredentialOpportunity {
        self.opportunity
    }

    pub fn credential_selection(
        &self,
    ) -> Result<tsify::Ts<FocusedCredentialSelection>, wasm_bindgen::JsError> {
        use tsify::Tsify;
        FocusedCredentialSelection::try_from(self.opportunity)?
            .into_ts()
            .map_err(WasmValueError::encode)
    }
}

#[wasm_bindgen]
pub struct FocusedCredentialRevalidation {
    opportunity: FocusedCredentialOpportunity,
    field: nook_companion_core::PageInputFieldObservation,
}

#[wasm_bindgen]
impl FocusedCredentialRevalidation {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(field: &NookPageInputFieldObservation) -> Self {
        Self {
            opportunity: FocusedCredentialOpportunity::Unavailable,
            field: <&nook_companion_core::PageInputFieldObservation>::from(field).clone(),
        }
    }

    #[must_use]
    pub fn with_opportunity(mut self, opportunity: FocusedCredentialOpportunity) -> Self {
        self.opportunity = opportunity;
        self
    }
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "FFI boundary: wasm-bindgen focused field classification export"
    )
)]
pub fn classify_companion_focused_credential_field(
    field: &NookPageInputFieldObservation,
) -> FocusedCredentialRecognition {
    FocusedCredentialRecognition {
        opportunity: FocusedCredentialOpportunity::from(
            <&nook_companion_core::PageInputFieldObservation>::from(field),
        ),
    }
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "FFI boundary: wasm-bindgen focused field revalidation export"
    )
)]
pub fn revalidate_companion_focused_credential_field(
    request: &FocusedCredentialRevalidation,
) -> FocusedCredentialRecognition {
    FocusedCredentialRecognition {
        opportunity: request.opportunity.revalidate(&request.field),
    }
}

#[wasm_bindgen]
#[derive(Clone, Debug)]
pub struct CredentialFillFieldRole {
    inner: field::CredentialRole,
}

#[wasm_bindgen]
impl CredentialFillFieldRole {
    #[must_use]
    pub fn username() -> Self {
        Self {
            inner: field::CredentialRole::Username,
        }
    }

    #[must_use]
    pub fn current_password() -> Self {
        Self {
            inner: field::CredentialRole::Password(field::Password::Current),
        }
    }

    #[must_use]
    pub fn generic_password() -> Self {
        Self {
            inner: field::CredentialRole::Password(field::Password::Generic),
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Debug)]
pub struct CredentialFillEditability {
    inner: field::Editability,
}

#[wasm_bindgen]
impl CredentialFillEditability {
    #[must_use]
    pub fn writable() -> Self {
        Self {
            inner: field::Editability::Writable,
        }
    }

    #[must_use]
    pub fn readonly() -> Self {
        Self {
            inner: field::Editability::Readonly,
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Debug, derive_more::From)]
pub struct CredentialFillFieldIndex {
    inner: field::Index,
}

impl From<&CredentialFillFieldIndex> for field::Index {
    fn from(index: &CredentialFillFieldIndex) -> Self {
        index.inner
    }
}

#[wasm_bindgen]
impl CredentialFillFieldIndex {
    #[must_use]
    pub fn zero() -> Self {
        Self::from(field::Index::ZERO)
    }

    #[must_use]
    pub fn one() -> Self {
        Self::from(field::Index::ONE)
    }

    #[must_use]
    pub fn two() -> Self {
        Self::from(field::Index::TWO)
    }

    #[must_use]
    pub fn three() -> Self {
        Self::from(field::Index::THREE)
    }

    #[wasm_bindgen(constructor)]
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: converts a JavaScript field index into its Rust domain type"
        )
    )]
    pub fn new(value: u32) -> Self {
        use field::CredentialFieldPosition;
        Self {
            inner: CredentialFieldPosition::from(value).into(),
        }
    }

    #[wasm_bindgen(getter)]
    pub fn value(
        &self,
    ) -> Result<tsify::Ts<field::CredentialFieldPosition>, wasm_bindgen::JsError> {
        use tsify::Tsify;
        field::CredentialFieldPosition::from(self.inner)
            .into_ts()
            .map_err(WasmValueError::encode)
    }
}

#[wasm_bindgen]
#[derive(Clone, Debug, derive_more::From)]
pub struct CredentialFillObservationCount {
    inner: field::Count,
}

#[wasm_bindgen]
impl CredentialFillObservationCount {
    #[wasm_bindgen(getter)]
    pub fn value(&self) -> Result<tsify::Ts<field::CredentialFieldCount>, wasm_bindgen::JsError> {
        use tsify::Tsify;
        field::CredentialFieldCount::from(self.inner)
            .into_ts()
            .map_err(WasmValueError::encode)
    }
}

#[wasm_bindgen]
#[derive(Clone, Debug)]
pub struct CredentialFillObservation {
    inner: field::Observation,
}

impl From<&CredentialFillObservation> for field::Observation {
    fn from(observation: &CredentialFillObservation) -> Self {
        observation.inner
    }
}

#[wasm_bindgen]
#[derive(derive_more::From)]
pub struct CredentialFillFieldClassification {
    inner: field::Classification,
}

#[wasm_bindgen]
impl CredentialFillFieldClassification {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn kind(&self) -> credential_fill::CredentialFillFieldClassificationOutcome {
        self.inner.into()
    }

    pub fn observation(&self) -> Result<CredentialFillObservation, wasm_bindgen::JsError> {
        let field::Classification::Observed(observed) = self.inner else {
            return Err(wasm_bindgen::JsError::new(
                "an ignored credential-fill field classification has no observation",
            ));
        };
        Ok(CredentialFillObservation {
            inner: observed.observation,
        })
    }
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn classify_companion_credential_fill_field(
    field_index: &CredentialFillFieldIndex,
    field: &NookPageInputFieldObservation,
) -> CredentialFillFieldClassification {
    CredentialFillFieldClassification::from(field::Index::from(field_index).classify(<&nook_companion_core::PageInputFieldObservation>::from(field)))
}

#[wasm_bindgen]
impl CredentialFillObservation {
    #[wasm_bindgen]
    #[must_use]
    pub fn credential(
        field_index: &CredentialFillFieldIndex,
        role: &CredentialFillFieldRole,
        editability: &CredentialFillEditability,
    ) -> Self {
        Self {
            inner: field::Credential {
                field_index: field::Index::from(field_index),
                role: role.inner,
                editability: editability.inner,
            }
            .into(),
        }
    }

    #[wasm_bindgen]
    #[must_use]
    pub fn new_password(field_index: &CredentialFillFieldIndex) -> Self {
        Self {
            inner: field::NewPassword::from(field::Index::from(field_index)).into(),
        }
    }

    #[wasm_bindgen]
    #[must_use]
    pub fn one_time_code(field_index: &CredentialFillFieldIndex) -> Self {
        Self {
            inner: field::OneTimeCode::from(field::Index::from(field_index)).into(),
        }
    }
}

#[wasm_bindgen]
pub struct CredentialFillObservations {
    inner: Result<credential_fill::Observations, credential_fill::CredentialFillRejection>,
}

#[wasm_bindgen]
impl CredentialFillObservations {
    #[must_use]
    pub fn max_count() -> CredentialFillObservationCount {
        CredentialFillObservationCount::from(field::Count::MAXIMUM)
    }

    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Ok(credential_fill::Observations::default()),
        }
    }

    #[must_use]
    #[expect(
        clippy::should_implement_trait,
        reason = "the established wasm-bindgen API exposes add to JavaScript"
    )]
    pub fn add(self, observation: &CredentialFillObservation) -> Self {
        Self {
            inner: self
                .inner
                .and_then(|fields| fields.observe(observation.inner)),
        }
    }
}

impl Default for CredentialFillObservations {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
#[derive(derive_more::From)]
pub struct CredentialFillAssignment {
    inner: credential_fill::Assignment,
}

#[wasm_bindgen]
impl CredentialFillAssignment {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn field_index(&self) -> CredentialFillFieldIndex {
        CredentialFillFieldIndex::from(self.inner.field_index)
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn credential(&self) -> credential_fill::CredentialKind {
        self.inner.credential
    }
}

#[wasm_bindgen]
pub struct CredentialFillPlan {
    assignments: Vec<credential_fill::Assignment>,
}

impl From<&credential_fill::Plan> for CredentialFillPlan {
    fn from(plan: &credential_fill::Plan) -> Self {
        Self {
            assignments: plan.project_assignments().collect(),
        }
    }
}

#[wasm_bindgen]
impl CredentialFillPlan {
    #[must_use]
    /// Taking assignments consumes their plan owner.
    /// ```compile_fail,E0382
    /// use nook_companion_wasm::CredentialFillPlan;
    /// fn consume_twice(plan: CredentialFillPlan) {
    ///     let _ = plan.take_assignments();
    ///     let _ = plan.take_assignments();
    /// }
    /// ```
    pub fn take_assignments(self) -> Vec<CredentialFillAssignment> {
        self.assignments
            .into_iter()
            .map(CredentialFillAssignment::from)
            .collect()
    }
}

enum CredentialFillResultState {
    Planned(credential_fill::Plan),
    Rejected(credential_fill::CredentialFillRejection),
}

#[wasm_bindgen]
pub struct CredentialFillResult {
    inner: CredentialFillResultState,
}

impl From<Result<credential_fill::Plan, credential_fill::CredentialFillRejection>>
    for CredentialFillResult
{
    fn from(
        value: Result<credential_fill::Plan, credential_fill::CredentialFillRejection>,
    ) -> Self {
        let inner = match value {
            Ok(plan) => CredentialFillResultState::Planned(plan),
            Err(rejection) => CredentialFillResultState::Rejected(rejection),
        };
        Self { inner }
    }
}

#[wasm_bindgen]
impl CredentialFillResult {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn kind(&self) -> credential_fill::CredentialFillPlanningOutcome {
        match &self.inner {
            CredentialFillResultState::Planned(_) => {
                credential_fill::CredentialFillPlanningOutcome::Planned
            }
            CredentialFillResultState::Rejected(_) => {
                credential_fill::CredentialFillPlanningOutcome::Rejected
            }
        }
    }

    pub fn plan(&self) -> Result<CredentialFillPlan, wasm_bindgen::JsError> {
        let CredentialFillResultState::Planned(plan) = &self.inner else {
            return Err(wasm_bindgen::JsError::new(
                "a rejected credential-fill result has no plan",
            ));
        };
        Ok(CredentialFillPlan::from(plan))
    }

    pub fn rejection(
        &self,
    ) -> Result<credential_fill::CredentialFillRejection, wasm_bindgen::JsError> {
        let CredentialFillResultState::Rejected(rejection) = &self.inner else {
            return Err(wasm_bindgen::JsError::new(
                "a planned credential-fill result has no rejection",
            ));
        };
        Ok(*rejection)
    }
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn plan_companion_credential_fill(fields: &CredentialFillObservations) -> CredentialFillResult {
    let plan = fields.inner.as_ref().map_err(|rejection| *rejection)
        .and_then(credential_fill::LoginScope::try_from)
        .and_then(credential_fill::LoginScope::plan);
    CredentialFillResult::from(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_companion_core::PageSecondFactorRoute;

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn focused_exports_borrow_fields_and_preserve_revalidation_role() {
        let field = NookPageInputFieldObservation::new(
            nook_companion_core::PageInputType::Password,
            false,
            false,
            vec!["current-password".to_owned()],
            "password".to_owned(),
            false,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );
        assert_eq!(
            classify_companion_focused_credential_field(&field).opportunity(),
            FocusedCredentialOpportunity::CurrentPassword
        );
        let request = FocusedCredentialRevalidation::new(&field)
            .with_opportunity(FocusedCredentialOpportunity::CurrentPassword);
        assert_eq!(
            revalidate_companion_focused_credential_field(&request).opportunity(),
            FocusedCredentialOpportunity::CurrentPassword
        );
        let wrong_role = FocusedCredentialRevalidation::new(&field)
            .with_opportunity(FocusedCredentialOpportunity::Username);
        assert_eq!(
            revalidate_companion_focused_credential_field(&wrong_role).opportunity(),
            FocusedCredentialOpportunity::Unavailable
        );
        assert_eq!(
            <&nook_companion_core::PageInputFieldObservation>::from(&field).input_type,
            nook_companion_core::PageInputType::Password
        );
    }

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn focused_selector_bridge_returns_only_the_canonical_kind() -> Result<(), wasm_bindgen::JsError>
    {
        let recognition = FocusedCredentialRecognition {
            opportunity: FocusedCredentialOpportunity::CurrentPassword,
        };
        let selection = recognition
            .credential_selection()?
            .to_rust()
            .map_err(WasmValueError::decode)?;
        assert_eq!(
            selection.credential,
            credential_fill::CredentialKind::CurrentPassword
        );
        let unavailable = FocusedCredentialRecognition {
            opportunity: FocusedCredentialOpportunity::Unavailable,
        };
        assert!(unavailable.credential_selection().is_err());
        Ok(())
    }

    struct CredentialObservationFixture<'a> {
        field_index: field::Index,
        role: &'a CredentialFillFieldRole,
    }
    impl From<CredentialObservationFixture<'_>> for CredentialFillObservation {
        fn from(fixture: CredentialObservationFixture<'_>) -> Self {
            Self::credential(
                &CredentialFillFieldIndex::from(fixture.field_index),
                fixture.role,
                &CredentialFillEditability::writable(),
            )
        }
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn field_index_factories_match_the_core_constants() {
        for (field_index, expected) in [
            (CredentialFillFieldIndex::zero(), field::Index::ZERO),
            (CredentialFillFieldIndex::one(), field::Index::ONE),
            (CredentialFillFieldIndex::two(), field::Index::TWO),
            (CredentialFillFieldIndex::three(), field::Index::THREE),
        ] {
            assert_eq!(field::Index::from(&field_index), expected);
        }
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn classifier_returns_an_owned_observation_from_borrowed_inputs()
    -> Result<(), wasm_bindgen::JsError> {
        let field_index = CredentialFillFieldIndex::two();
        let page_field = NookPageInputFieldObservation::new(
            nook_companion_core::PageInputType::Password,
            false,
            true,
            vec!["current-password".to_owned()],
            "password".to_owned(),
            true,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );

        let classification = classify_companion_credential_fill_field(&field_index, &page_field);
        assert_eq!(
            classification.kind(),
            credential_fill::CredentialFillFieldClassificationOutcome::Observed
        );
        let observation = classification.observation()?;
        assert_eq!(
            field::Observation::from(&observation),
            field::Observation::from(field::Credential {
                field_index: field::Index::TWO,
                role: field::CredentialRole::Password(field::Password::Current,),
                editability: field::Editability::Readonly,
            },)
        );
        assert_eq!(field_index.inner, field::Index::TWO);
        #[cfg(target_arch = "wasm32")]
        assert_eq!(
            field_index
                .value()?
                .to_rust()
                .map_err(WasmValueError::decode)?,
            field::CredentialFieldPosition::from(field::Index::TWO)
        );
        assert_eq!(
            <&nook_companion_core::PageInputFieldObservation>::from(&page_field).input_type,
            nook_companion_core::PageInputType::Password
        );
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn classifier_returns_typed_ignored_for_an_unrelated_input() {
        let field_index = CredentialFillFieldIndex::three();
        let page_field = NookPageInputFieldObservation::new(
            nook_companion_core::PageInputType::Text,
            false,
            false,
            Vec::new(),
            "search".to_owned(),
            false,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );

        let classification = classify_companion_credential_fill_field(&field_index, &page_field);
        assert_eq!(
            classification.kind(),
            credential_fill::CredentialFillFieldClassificationOutcome::Ignored
        );
        assert!(matches!(
            classification.inner,
            field::Classification::Ignored(field::Ignored {
                field_index: field::Index::THREE
            })
        ));
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn wasm_owned_objects_delegate_to_core_policy() -> Result<(), wasm_bindgen::JsError> {
        #[cfg(target_arch = "wasm32")]
        assert_eq!(
            CredentialFillObservations::max_count()
                .value()?
                .to_rust()
                .map_err(WasmValueError::decode)?,
            field::CredentialFieldCount::from(field::Count::MAXIMUM)
        );
        let fields = CredentialFillObservations::new()
            .add(&CredentialFillObservation::credential(
                &CredentialFillFieldIndex::zero(),
                &CredentialFillFieldRole::username(),
                &CredentialFillEditability::writable(),
            ))
            .add(&CredentialFillObservation::credential(
                &CredentialFillFieldIndex::one(),
                &CredentialFillFieldRole::current_password(),
                &CredentialFillEditability::writable(),
            ));

        let result = plan_companion_credential_fill(&fields);
        assert_eq!(
            result.kind(),
            credential_fill::CredentialFillPlanningOutcome::Planned
        );
        let plan = result.plan()?;
        let assignments = plan.take_assignments();
        assert_eq!(assignments.len(), 2);
        let username_assignment = assignments
            .first()
            .ok_or_else(|| wasm_bindgen::JsError::new("missing username assignment"))?;
        let password_assignment = assignments
            .get(1)
            .ok_or_else(|| wasm_bindgen::JsError::new("missing password assignment"))?;
        assert_eq!(
            field::Index::from(&username_assignment.field_index()),
            field::Index::ZERO
        );
        assert_eq!(
            username_assignment.credential(),
            credential_fill::CredentialKind::Username
        );
        assert_eq!(
            field::Index::from(&password_assignment.field_index()),
            field::Index::ONE
        );
        assert_eq!(
            password_assignment.credential(),
            credential_fill::CredentialKind::CurrentPassword
        );
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn rejected_result_exposes_the_typed_core_rejection() -> Result<(), wasm_bindgen::JsError> {
        let field_index = CredentialFillFieldIndex::zero();
        let observation = CredentialFillObservation::credential(
            &field_index,
            &CredentialFillFieldRole::current_password(),
            &CredentialFillEditability::readonly(),
        );
        let mut fields = CredentialFillObservations::new();
        fields = fields.add(&observation);

        let result = plan_companion_credential_fill(&fields);
        assert_eq!(
            result.kind(),
            credential_fill::CredentialFillPlanningOutcome::Rejected
        );
        assert_eq!(
            result.rejection()?,
            credential_fill::CredentialFillRejection::PasswordFieldsReadonly
        );
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn observation_overflow_is_typed_terminal_and_keeps_the_input_borrowed()
    -> Result<(), wasm_bindgen::JsError> {
        let observation = CredentialFillObservation::from(CredentialObservationFixture {
            field_index: field::Index::ZERO,
            role: &CredentialFillFieldRole::username(),
        });
        let expected_observation = field::Observation::from(&observation);
        let mut fields = CredentialFillObservations::new();
        for _ in 0..nook_companion_core::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT {
            fields = fields.add(&observation);
        }

        fields = fields.add(&observation);
        fields = fields.add(&observation);
        assert_eq!(field::Observation::from(&observation), expected_observation);

        for _ in 0..2 {
            let result = plan_companion_credential_fill(&fields);
            assert_eq!(
                result.kind(),
                credential_fill::CredentialFillPlanningOutcome::Rejected
            );
            assert_eq!(
                result.rejection()?,
                credential_fill::CredentialFillRejection::TooManyObservedFields
            );
        }

        let mut reusable_fields = CredentialFillObservations::new();
        reusable_fields = reusable_fields.add(&observation);
        let result = plan_companion_credential_fill(&reusable_fields);
        assert_eq!(
            result.kind(),
            credential_fill::CredentialFillPlanningOutcome::Planned
        );
        Ok(())
    }
}
