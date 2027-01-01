//! PRF evaluation admission for browser credential ceremonies.
use super::{
    AssertionCredential, BrowserBooleanProperty, BrowserBufferProperty, BrowserObjectProperty,
    BrowserPasskeyClient, BrowserPasskeyGetOptionalBool, BrowserPasskeyGetOptionalBuffer,
    BrowserPasskeyGetOptionalObject, RegistrationCredential,
};
use crate::NookError;
use js_sys::Uint8Array;
use nook_core::{PasskeyRefusal, PasskeyRegistrationPrfOutput, Refusal, WebAuthnPrfOutput};
use web_sys::PublicKeyCredential;
#[derive(Debug, PartialEq, Eq)]
enum PasskeyPrfEvaluation {
    NotEvaluated,
    Evaluated(WebAuthnPrfOutput),
}

enum PrfAdmission {
    Unreported,
    Readable(js_sys::Object),
}

impl PrfAdmission {
    fn extension(credential: &PublicKeyCredential) -> Result<BrowserObjectProperty, NookError> {
        let extension_results: js_sys::Object = credential.get_client_extension_results().into();
        BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
            target: &extension_results,
            field: "prf",
        })
    }
}

impl TryFrom<RegistrationCredential> for PrfAdmission {
    type Error = NookError;
    fn try_from(
        RegistrationCredential(credential): RegistrationCredential,
    ) -> Result<Self, Self::Error> {
        let BrowserObjectProperty::Reported(prf) = Self::extension(&credential)? else {
            return Err(NookError::Refusal(Refusal::Passkey(
                PasskeyRefusal::PrfUnavailable,
            )));
        };
        match BrowserPasskeyClient::get_optional_bool(BrowserPasskeyGetOptionalBool {
            target: &prf,
            field: "enabled",
        })? {
            BrowserBooleanProperty::Enabled => Ok(Self::Readable(prf)),
            BrowserBooleanProperty::Unreported | BrowserBooleanProperty::Disabled => Err(
                NookError::Refusal(Refusal::Passkey(PasskeyRefusal::PrfUnavailable)),
            ),
        }
    }
}

impl TryFrom<&AssertionCredential> for PrfAdmission {
    type Error = NookError;
    fn try_from(
        AssertionCredential(credential): &AssertionCredential,
    ) -> Result<Self, Self::Error> {
        match Self::extension(credential)? {
            BrowserObjectProperty::Reported(prf) => Ok(Self::Readable(prf)),
            BrowserObjectProperty::Null | BrowserObjectProperty::Undefined => Ok(Self::Unreported),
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
        let output = Uint8Array::new(&first);
        match output.length() {
            0 => Err(NookError::invariant("Empty passkey PRF output")),
            _ => Ok(Self::Evaluated(WebAuthnPrfOutput::try_from(
                output.to_vec(),
            )?)),
        }
    }
}

impl TryFrom<RegistrationCredential> for PasskeyRegistrationPrfOutput {
    type Error = NookError;
    fn try_from(credential: RegistrationCredential) -> Result<Self, Self::Error> {
        match PasskeyPrfEvaluation::try_from(PrfAdmission::try_from(credential)?)? {
            PasskeyPrfEvaluation::NotEvaluated => Ok(Self::Unavailable),
            PasskeyPrfEvaluation::Evaluated(output) => Ok(Self::Available(output)),
        }
    }
}

impl TryFrom<&AssertionCredential> for WebAuthnPrfOutput {
    type Error = NookError;

    fn try_from(credential: &AssertionCredential) -> Result<Self, Self::Error> {
        match PasskeyPrfEvaluation::try_from(PrfAdmission::try_from(credential)?)? {
            PasskeyPrfEvaluation::Evaluated(output) => Ok(output),
            PasskeyPrfEvaluation::NotEvaluated => Err(NookError::Refusal(Refusal::Passkey(
                PasskeyRefusal::PrfUnavailable,
            ))),
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use js_sys::{ArrayBuffer, JsString, Object, Reflect};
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
        let registration = || RegistrationCredential(credential.clone());
        let assertion = AssertionCredential(credential.clone());

        assert_eq!(
            PasskeyPrfEvaluation::try_from(PrfAdmission::try_from(&assertion)?)?,
            PasskeyPrfEvaluation::NotEvaluated
        );
        assert!(PasskeyRegistrationPrfOutput::try_from(registration()).is_err());

        let prf = Object::new();
        Reflect::set(&extension_results, &JsString::from("prf"), &prf)
            .map_err(|_| NookError::invariant("failed to set PRF object"))?;
        assert_eq!(
            PasskeyPrfEvaluation::try_from(PrfAdmission::try_from(&assertion)?)?,
            PasskeyPrfEvaluation::NotEvaluated
        );
        Reflect::set(
            &prf,
            &JsString::from("enabled"),
            &js_sys::Boolean::from(false),
        )
        .map_err(|_| NookError::invariant("failed to set disabled PRF"))?;
        assert!(PasskeyRegistrationPrfOutput::try_from(registration()).is_err());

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
            PasskeyRegistrationPrfOutput::try_from(registration())?,
            PasskeyRegistrationPrfOutput::Unavailable
        );

        let empty = ArrayBuffer::new(0);
        Reflect::set(&results, &JsString::from("first"), &empty)
            .map_err(|_| NookError::invariant("failed to set empty PRF output"))?;
        assert!(matches!(
            WebAuthnPrfOutput::try_from(&assertion),
            Err(NookError::Database(reason)) if reason == "Empty passkey PRF output"
        ));

        let malformed = ArrayBuffer::new(2);
        Reflect::set(&results, &JsString::from("first"), &malformed)
            .map_err(|_| NookError::invariant("failed to set malformed PRF output"))?;
        assert!(matches!(
            WebAuthnPrfOutput::try_from(&assertion),
            Err(NookError::DeviceKeyProtection(
                DeviceKeyProtectionError::PrfOutputInvalid(_)
            ))
        ));

        let buffer = ArrayBuffer::new(32);
        Uint8Array::new(&buffer).copy_from(&[37; 32]);
        Reflect::set(&results, &JsString::from("first"), &buffer)
            .map_err(|_| NookError::invariant("failed to set PRF output"))?;
        let evaluated = PasskeyRegistrationPrfOutput::try_from(registration())?;
        assert!(!format!("{evaluated:?}").contains("37"));
        assert_eq!(
            evaluated,
            PasskeyRegistrationPrfOutput::Available(WebAuthnPrfOutput::try_from(vec![37; 32])?)
        );
        Reflect::set(
            &prf,
            &JsString::from("enabled"),
            &js_sys::Boolean::from(false),
        )
        .map_err(|_| NookError::invariant("failed to disable PRF on returned output"))?;
        assert!(matches!(
            PasskeyRegistrationPrfOutput::try_from(registration()),
            Err(NookError::Refusal(Refusal::Passkey(
                PasskeyRefusal::PrfUnavailable
            )))
        ));
        assert_eq!(
            WebAuthnPrfOutput::try_from(&assertion)?,
            WebAuthnPrfOutput::try_from(vec![37; 32])?
        );
        drop(callback);
        Ok(())
    }
}
