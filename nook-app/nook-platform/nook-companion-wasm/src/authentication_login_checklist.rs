//! Typed projection adapter for observed login checklist progress.
use nook_companion_core::{
    AuthenticationLoginChecklistPresentation, AuthenticationLoginChecklistProjection,
};
use tsify::{Ts, Tsify};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn project_authentication_login_checklist(
    request: &Ts<AuthenticationLoginChecklistProjection>,
) -> Result<Ts<AuthenticationLoginChecklistPresentation>, JsError> {
    let request = request
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;
    Tsify::into_ts(&AuthenticationLoginChecklistPresentation::from(request))
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use nook_companion_core::{
        AuthenticationLoginChecklistActivity, AuthenticationLoginChecklistObservation,
        AuthenticationLoginChecklistProjection, AuthenticationLoginChecklistResult,
        AuthenticationLoginChecklistState, AuthenticationOutcomeObservation,
        AuthenticationOutcomeVerdict,
    };
    use serde::Deserialize;
    use tsify::Tsify;
    use wasm_bindgen::JsError;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Deserialize)]
    struct RetainedChecklist {
        state: AuthenticationLoginChecklistState,
    }

    #[wasm_bindgen_test]
    fn submitted_login_with_an_error_marker_requires_attention() -> Result<(), JsError> {
        let request = AuthenticationLoginChecklistProjection {
            state: AuthenticationLoginChecklistState::Activity {
                activity: AuthenticationLoginChecklistActivity::Submitted,
            },
            observation: AuthenticationLoginChecklistObservation::Outcome {
                verdict: AuthenticationOutcomeVerdict::Insufficient,
                observation: AuthenticationOutcomeObservation {
                    error_marker_present: true,
                    ..AuthenticationOutcomeObservation::default()
                },
            },
        };
        let presentation = super::project_authentication_login_checklist(&request.into_ts()?)?;
        let retained: RetainedChecklist = serde_wasm_bindgen::from_value(presentation.js_value())?;
        assert_eq!(
            retained.state,
            AuthenticationLoginChecklistState::Outcome {
                result: AuthenticationLoginChecklistResult::Attention,
            }
        );
        Ok(())
    }
}
