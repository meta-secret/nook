//! Refused authenticator enrollment input, the issuer catalog, and website
//! hosts become vault failures; a rejected input inside them stays a
//! validation failure.

use super::super::{NookFailure, VaultFailure};
use crate::{
    AuthenticatorEnrollmentError, AuthenticatorEnrollmentErrorKind, AuthenticatorIssuerHostsError,
    WebsiteHostError,
};

impl From<&AuthenticatorEnrollmentError> for NookFailure {
    fn from(error: &AuthenticatorEnrollmentError) -> Self {
        match error {
            AuthenticatorEnrollmentError::Validation(inner) => Self::from(inner),
            AuthenticatorEnrollmentError::QrPayloadCountExceeded
            | AuthenticatorEnrollmentError::QrPayloadTooLong
            | AuthenticatorEnrollmentError::SetupKeyTextCountExceeded
            | AuthenticatorEnrollmentError::SetupKeyTextTooLong
            | AuthenticatorEnrollmentError::PageOriginInvalid(_)
            | AuthenticatorEnrollmentError::OtpauthUriSerialization(_)
            | AuthenticatorEnrollmentError::ReviewedLabelsInvalid => {
                Self::Vault(VaultFailure::AuthenticatorEnrollment(
                    AuthenticatorEnrollmentErrorKind::from(error),
                ))
            }
        }
    }
}

impl From<&AuthenticatorIssuerHostsError> for NookFailure {
    fn from(error: &AuthenticatorIssuerHostsError) -> Self {
        match error {
            AuthenticatorIssuerHostsError::InvalidBundledCatalog(_) => {
                Self::Vault(VaultFailure::AuthenticatorIssuerCatalog)
            }
        }
    }
}

impl From<&WebsiteHostError> for NookFailure {
    fn from(_: &WebsiteHostError) -> Self {
        Self::Vault(VaultFailure::WebsiteHostInvalid)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{NookFailure, VaultFailure};
    use crate::{
        AuthenticatorEnrollmentError, AuthenticatorEnrollmentErrorKind, ValidationError,
        ValidationKind, WebsiteHostError,
    };
    use nook_auth2::AuthenticatorSecretError;

    #[test]
    fn enrollment_refusals_keep_their_kind_and_inner_validation() {
        assert_eq!(
            NookFailure::from(&AuthenticatorEnrollmentError::QrPayloadTooLong),
            NookFailure::Vault(VaultFailure::AuthenticatorEnrollment(
                AuthenticatorEnrollmentErrorKind::QrPayloadTooLong
            ))
        );
        assert_eq!(
            NookFailure::from(&AuthenticatorEnrollmentError::Validation(
                ValidationError::from(AuthenticatorSecretError::Invalid)
            )),
            NookFailure::Validation(ValidationKind::AuthenticatorSecretInvalid)
        );
        assert_eq!(
            NookFailure::from(&WebsiteHostError::Invalid),
            NookFailure::Vault(VaultFailure::WebsiteHostInvalid)
        );
    }
}
