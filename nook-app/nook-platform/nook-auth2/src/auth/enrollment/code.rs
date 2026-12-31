#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Password-encrypted enrollment envelope representation and key derivation.
use super::super::domain_numbers::EnrollmentKeyDerivation;
#[cfg(test)]
use super::EnrollmentCodeEnvelope;
use crate::EnrollmentKeyDerivationIterations;
#[cfg(test)]
use crate::{EnrollmentError, EnrollmentResult};
#[cfg(test)]
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
mod admission;
mod issuance;
mod links;
pub use admission::CheckedEnrollmentEnvelope;
pub(crate) use issuance::EnrollmentTransfer;
pub use issuance::{CheckedEnrollmentIssuance, EnrollmentIssuance};
pub use links::EnrollmentLinkInput;

const PBKDF2_ITERATIONS: EnrollmentKeyDerivationIterations =
    EnrollmentKeyDerivationIterations::CURRENT;
const SALT_LEN: usize = 16;
const IV_LEN: usize = 12;

#[cfg(test)]
impl EnrollmentCodeEnvelope {
    fn encode(&self) -> EnrollmentResult<String> {
        let encoded = serde_json::to_vec(self).map_err(EnrollmentError::Serialize)?;
        Ok(Engine::encode(&URL_SAFE_NO_PAD, encoded.as_slice()))
    }
}
