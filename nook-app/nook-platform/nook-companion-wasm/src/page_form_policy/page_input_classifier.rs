//! Plain-object policy projections for the direct and offscreen browser hosts.

use crate::WasmValueError;
use nook_companion_core::{
    BrowserPageInput, IdleAuthenticationTextDependencies, IndexedPageInputClassification,
    LoginContextObservation, PageInputClassification, PageInputContext, PageInputFieldRequest,
    PageInputLabel, PageInputsClassification, PageInputsObservation,
};
use tsify::{Ts, Tsify};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
pub struct NookPageInputClassifier;

#[wasm_bindgen]
impl NookPageInputClassifier {
    /// Export the classifiers' necessary text once during extension packaging.
    pub fn idle_text_dependencies() -> Result<Ts<IdleAuthenticationTextDependencies>, JsError> {
        IdleAuthenticationTextDependencies::from_classifiers()
            .into_ts()
            .map_err(WasmValueError::encode)
    }

    pub fn classify_page_inputs(
        input: &Ts<PageInputsObservation>,
    ) -> Result<Ts<PageInputsClassification>, JsError> {
        let input = input.to_rust().map_err(WasmValueError::decode)?;
        PageInputsClassification::from(input)
            .into_ts()
            .map_err(WasmValueError::encode)
    }

    pub fn classify_page_input(
        input: &Ts<PageInputFieldRequest>,
    ) -> Result<Ts<IndexedPageInputClassification>, JsError> {
        let input = input.to_rust().map_err(WasmValueError::decode)?;
        IndexedPageInputClassification::from(input)
            .into_ts()
            .map_err(WasmValueError::encode)
    }

    pub fn classify_field(
        input: &Ts<BrowserPageInput>,
    ) -> Result<Ts<PageInputClassification>, JsError> {
        let input = input.to_rust().map_err(WasmValueError::decode)?;
        PageInputClassification::from(input)
            .into_ts()
            .map_err(WasmValueError::encode)
    }

    pub fn classify_context(
        input: &Ts<LoginContextObservation>,
    ) -> Result<Ts<PageInputContext>, JsError> {
        let input = input.to_rust().map_err(WasmValueError::decode)?;
        PageInputContext::from(&input)
            .into_ts()
            .map_err(WasmValueError::encode)
    }

    pub fn classify_label(input: &Ts<PageInputLabel>) -> Result<bool, JsError> {
        Ok(input.to_rust().map_err(WasmValueError::decode)?.matches())
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::NookPageInputClassifier;
    use crate::WasmValueError;
    use nook_companion_core::{LoginContextObservation, PageLoginContext};
    use serde::Deserialize;
    use tsify::Tsify;
    use wasm_bindgen::JsError;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Deserialize)]
    struct ClassifiedContext {
        #[serde(rename = "loginContext")]
        login_context: PageLoginContext,
    }

    #[wasm_bindgen_test]
    fn ancestor_identity_reaches_the_browser_login_context() -> Result<(), JsError> {
        let observation = LoginContextObservation {
            form_identity: String::new(),
            ancestor_identities: vec!["login-form".to_owned()],
            advance_control_label: "Submit".to_owned(),
            path_context: "/ example.test".to_owned(),
        };
        let context = NookPageInputClassifier::classify_context(
            &observation.into_ts().map_err(WasmValueError::encode)?,
        )?;
        let classified: ClassifiedContext = serde_wasm_bindgen::from_value(context.js_value())
            .map_err(WasmValueError::deserialize)?;
        assert_eq!(classified.login_context, PageLoginContext::Authentication);
        Ok(())
    }
}
