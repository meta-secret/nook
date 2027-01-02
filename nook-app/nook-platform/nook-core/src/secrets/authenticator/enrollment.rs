//! Browser authenticator enrollment: candidate resolution after the trusted
//! **Add 2FA from this page** action, and reviewed labels at save.
//!
//! Nothing here persists or logs page text, QR payloads, setup keys, or URIs.
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use crate::{ValidationError, WebsiteHostError};
use std::fmt;

mod candidates;
mod reviewed_labels;
mod setup_key_text;

pub use candidates::{
    EnrollmentOtpauthUri, EnrollmentQrPayload, NookAuthenticatorEnrollmentCandidate,
    NookAuthenticatorEnrollmentCandidateRequest, NookAuthenticatorEnrollmentCandidateSource,
    NookAuthenticatorEnrollmentCandidates,
};
pub use reviewed_labels::{
    AuthenticatorEnrollmentSave, NookReviewedAuthenticatorLabels,
    NookReviewedAuthenticatorLabelsVerdict,
};
pub use setup_key_text::{SetupKeyTextClassification, VisibleSetupKeyText};

/// Rejected enrollment input. Variants never carry page text, payloads, or keys.
#[derive(Debug, PartialEq, Eq, thiserror::Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(AuthenticatorEnrollmentErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(
    doc = "Why reviewed authenticator enrollment input was refused, without the input."
)]
pub enum AuthenticatorEnrollmentError {
    #[error("too many QR payloads in one enrollment request")]
    QrPayloadCountExceeded,
    #[error("a QR payload exceeds the enrollment size limit")]
    QrPayloadTooLong,
    #[error("too many setup-key texts in one enrollment request")]
    SetupKeyTextCountExceeded,
    #[error("a setup-key text exceeds the enrollment size limit")]
    SetupKeyTextTooLong,
    #[error("the enrollment page origin has no website host")]
    PageOriginInvalid(#[from] WebsiteHostError),
    #[error("the setup-key otpauth URI could not be written")]
    OtpauthUriSerialization(#[from] fmt::Error),
    #[error("the reviewed service or account name is too long or contains control characters")]
    ReviewedLabelsInvalid,
    #[error("{0}")]
    Validation(#[from] ValidationError),
}
