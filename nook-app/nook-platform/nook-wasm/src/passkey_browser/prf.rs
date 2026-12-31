//! PRF evaluation admission for browser credential ceremonies.
use super::{
    BrowserBooleanProperty, BrowserBufferProperty, BrowserObjectProperty,
    BrowserPasskeyBytesFromBuffer, BrowserPasskeyClient, BrowserPasskeyGetOptionalBool,
    BrowserPasskeyGetOptionalBuffer, BrowserPasskeyGetOptionalObject,
};
use crate::NookError;
use nook_core::WebAuthnPrfOutput;
use web_sys::PublicKeyCredential;
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PasskeyPrfEvaluation {
    NotEvaluated,
    Evaluated(WebAuthnPrfOutput),
}
/// Named values required by `BrowserPasskeyClient::prf_output`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PasskeyPrfRequirement {
    Enabled,
    OutputOnly,
}

#[derive(Clone, Copy)]
pub(crate) struct BrowserPasskeyPrfOutput<'a> {
    pub(crate) credential: &'a PublicKeyCredential,
    pub(crate) requirement: PasskeyPrfRequirement,
}

/// Only an admitted extension can supply secret output bytes.
enum PrfAdmission {
    Unreported,
    Readable(js_sys::Object),
}

impl TryFrom<BrowserPasskeyPrfOutput<'_>> for PrfAdmission {
    type Error = NookError;

    fn try_from(request: BrowserPasskeyPrfOutput<'_>) -> Result<Self, Self::Error> {
        let BrowserPasskeyPrfOutput {
            credential,
            requirement,
        } = request;
        let extension_results: js_sys::Object = credential.get_client_extension_results().into();
        let property =
            BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
                target: &extension_results,
                field: "prf",
            })?;
        let BrowserObjectProperty::Reported(prf) = property else {
            return match requirement {
                PasskeyPrfRequirement::OutputOnly => Ok(Self::Unreported),
                PasskeyPrfRequirement::Enabled => Err(NookError::Refusal(
                    nook_core::Refusal::Passkey(nook_core::PasskeyRefusal::PrfUnavailable),
                )),
            };
        };
        match requirement {
            PasskeyPrfRequirement::OutputOnly => Ok(Self::Readable(prf)),
            PasskeyPrfRequirement::Enabled => {
                match BrowserPasskeyClient::get_optional_bool(BrowserPasskeyGetOptionalBool {
                    target: &prf,
                    field: "enabled",
                })? {
                    BrowserBooleanProperty::Enabled => Ok(Self::Readable(prf)),
                    BrowserBooleanProperty::Unreported | BrowserBooleanProperty::Disabled => {
                        Err(NookError::Refusal(nook_core::Refusal::Passkey(
                            nook_core::PasskeyRefusal::PrfUnavailable,
                        )))
                    }
                }
            }
        }
    }
}

impl TryFrom<PrfAdmission> for PasskeyPrfEvaluation {
    type Error = NookError;

    fn try_from(admission: PrfAdmission) -> Result<Self, Self::Error> {
        let PrfAdmission::Readable(prf) = admission else {
            return Ok(Self::NotEvaluated);
        };
        let BrowserObjectProperty::Reported(results) =
            BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
                target: &prf,
                field: "results",
            })?
        else {
            return Ok(PasskeyPrfEvaluation::NotEvaluated);
        };
        let BrowserBufferProperty::Reported(first) =
            BrowserPasskeyClient::get_optional_buffer(BrowserPasskeyGetOptionalBuffer {
                target: &results,
                field: "first",
            })?
        else {
            return Ok(PasskeyPrfEvaluation::NotEvaluated);
        };
        let output = BrowserPasskeyClient::bytes_from_buffer(BrowserPasskeyBytesFromBuffer {
            value: &first,
            name: "passkey PRF output",
        })?;
        Ok(PasskeyPrfEvaluation::Evaluated(
            WebAuthnPrfOutput::try_from(output)?,
        ))
    }
}

impl BrowserPasskeyClient {
    pub(crate) fn prf_output(
        request: BrowserPasskeyPrfOutput<'_>,
    ) -> Result<PasskeyPrfEvaluation, NookError> {
        PrfAdmission::try_from(request)?.try_into()
    }

    pub(crate) fn require_prf_output(
        credential: &PublicKeyCredential,
    ) -> Result<WebAuthnPrfOutput, NookError> {
        match BrowserPasskeyClient::prf_output(BrowserPasskeyPrfOutput {
            credential,
            requirement: PasskeyPrfRequirement::OutputOnly,
        })? {
            PasskeyPrfEvaluation::Evaluated(output) => Ok(output),
            PasskeyPrfEvaluation::NotEvaluated => Err(NookError::Refusal(
                nook_core::Refusal::Passkey(nook_core::PasskeyRefusal::PrfUnavailable),
            )),
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use js_sys::{ArrayBuffer, JsString, Object, Reflect, Uint8Array};
    use nook_core::DeviceKeyProtectionError;
    use wasm_bindgen::{JsCast, closure::Closure};
    use wasm_bindgen_test::*;
    #[wasm_bindgen_test]
    fn prf_projection_distinguishes_absent_disabled_empty_and_present_results()
    -> Result<(), NookError> {
        let extension_results = Object::new();
        let credential_object = Object::new();
        let callback = Closure::<dyn FnMut() -> Object>::new({
            let extension_results = extension_results.clone();
            move || extension_results.clone()
        });
        Reflect::set(
            &credential_object,
            &JsString::from("getClientExtensionResults"),
            callback.as_ref(),
        )
        .map_err(|_| NookError::invariant("failed to set extension result callback"))?;
        let credential: PublicKeyCredential = credential_object.unchecked_into();

        assert_eq!(
            BrowserPasskeyClient::prf_output(BrowserPasskeyPrfOutput {
                credential: &credential,
                requirement: crate::PasskeyPrfRequirement::OutputOnly
            })?,
            PasskeyPrfEvaluation::NotEvaluated
        );
        assert!(
            BrowserPasskeyClient::prf_output(BrowserPasskeyPrfOutput {
                credential: &credential,
                requirement: crate::PasskeyPrfRequirement::Enabled
            })
            .is_err()
        );

        let prf = Object::new();
        Reflect::set(&extension_results, &JsString::from("prf"), &prf)
            .map_err(|_| NookError::invariant("failed to set PRF object"))?;
        assert_eq!(
            BrowserPasskeyClient::prf_output(BrowserPasskeyPrfOutput {
                credential: &credential,
                requirement: crate::PasskeyPrfRequirement::OutputOnly
            })?,
            PasskeyPrfEvaluation::NotEvaluated
        );
        Reflect::set(
            &prf,
            &JsString::from("enabled"),
            &js_sys::Boolean::from(false),
        )
        .map_err(|_| NookError::invariant("failed to set disabled PRF"))?;
        assert!(
            BrowserPasskeyClient::prf_output(BrowserPasskeyPrfOutput {
                credential: &credential,
                requirement: crate::PasskeyPrfRequirement::Enabled
            })
            .is_err()
        );

        let results = Object::new();
        Reflect::set(
            &prf,
            &JsString::from("enabled"),
            &js_sys::Boolean::from(true),
        )
        .map_err(|_| NookError::invariant("failed to set enabled PRF"))?;
        Reflect::set(&prf, &JsString::from("results"), &results)
            .map_err(|_| NookError::invariant("failed to set PRF results"))?;
        assert_eq!(
            BrowserPasskeyClient::prf_output(BrowserPasskeyPrfOutput {
                credential: &credential,
                requirement: crate::PasskeyPrfRequirement::Enabled
            })?,
            PasskeyPrfEvaluation::NotEvaluated
        );

        let malformed = ArrayBuffer::new(2);
        Reflect::set(&results, &JsString::from("first"), &malformed)
            .map_err(|_| NookError::invariant("failed to set malformed PRF output"))?;
        assert!(matches!(
            BrowserPasskeyClient::require_prf_output(&credential),
            Err(NookError::DeviceKeyProtection(
                DeviceKeyProtectionError::PrfOutputInvalid
            ))
        ));

        let buffer = ArrayBuffer::new(32);
        Uint8Array::new(&buffer).copy_from(&[37; 32]);
        Reflect::set(&results, &JsString::from("first"), &buffer)
            .map_err(|_| NookError::invariant("failed to set PRF output"))?;
        let evaluated = BrowserPasskeyClient::prf_output(BrowserPasskeyPrfOutput {
            credential: &credential,
            requirement: crate::PasskeyPrfRequirement::Enabled,
        })?;
        assert!(!format!("{evaluated:?}").contains("37"));
        assert_eq!(
            evaluated,
            PasskeyPrfEvaluation::Evaluated(WebAuthnPrfOutput::try_from(vec![37; 32])?)
        );
        assert_eq!(
            BrowserPasskeyClient::require_prf_output(&credential)?,
            WebAuthnPrfOutput::try_from(vec![37; 32])?
        );
        drop(callback);
        Ok(())
    }
}
