#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Assertion selection binds the credential, counter, and request before signing.
use super::PasskeyRequestField;
use super::encoding::CeremonyType;
use super::{
    AssertionAuthenticatorData, CanonicalPasskeyField, ClientData, Digest, HashSet,
    MAX_CREDENTIAL_ID_BYTES, PasskeyAssertionRequest, PasskeyAssertionResult,
    PasskeyAuthenticatorError, PasskeyAuthenticatorResult, PasskeyCredentialKey, PasskeyOrigin,
    PasskeySecret, PasskeySignatureCount, Sha256, Signature, Signer, SigningKey, URL_SAFE_NO_PAD,
    Zeroizing,
};
use base64::Engine;
/// A locally selected credential and its next counter, not a global counter reservation.
///
/// ```
/// use nook_core::{WebsitePasskeyAssertionRequest, PasskeySecret, PasskeyAuthenticatorError};
/// let sign = |request: &WebsitePasskeyAssertionRequest, credentials: &[PasskeySecret]|
///     -> Result<_, PasskeyAuthenticatorError> { request.prepare(credentials)?.sign() };
/// ```
///
/// Signing consumes the selection.
///
/// ```compile_fail,E0382
/// use nook_core::{CheckedPasskeyAssertion, PasskeyAuthenticatorError};
/// let twice = |checked: CheckedPasskeyAssertion<'_>| -> Result<_, PasskeyAuthenticatorError> {
///     checked.sign()?;
///     checked.sign()
/// };
/// ```
///
/// The selected credential cannot be altered before its signature is produced.
///
/// ```compile_fail,E0502
/// use nook_core::{WebsitePasskeyAssertionRequest, PasskeySecret, PasskeyAuthenticatorError};
/// let changed = |request: &WebsitePasskeyAssertionRequest, credentials: &mut [PasskeySecret]|
///     -> Result<_, PasskeyAuthenticatorError> {
///     let checked = request.prepare(credentials)?;
///     credentials[0].credential_id.clear();
///     checked.sign()
/// };
/// ```
///
/// Callers cannot supply a counter or client-data value without selection.
///
/// ```compile_fail,E0451
/// use nook_core::{CheckedPasskeyAssertion, WebsitePasskeyAssertionRequest, PasskeySecret, PasskeySignatureCount};
/// let fabricate = |request: &WebsitePasskeyAssertionRequest, credential: &PasskeySecret| {
///     let _ = CheckedPasskeyAssertion {
///         request, credential, next_count: PasskeySignatureCount::ZERO, client_data: Vec::new(),
///     };
/// };
/// ```
pub struct CheckedPasskeyAssertion<'a> {
    request: &'a PasskeyAssertionRequest,
    credential: &'a PasskeySecret,
    next_count: PasskeySignatureCount,
    client_data: Vec<u8>,
}
impl PasskeyAssertionRequest {
    pub fn prepare<'a>(
        &'a self,
        credentials: &'a [PasskeySecret],
    ) -> PasskeyAuthenticatorResult<CheckedPasskeyAssertion<'a>> {
        let request = self;
        (PasskeyOrigin {
            rp_id: &request.rp_id,
            origin: &request.origin,
        })
        .validate()?;
        let client_data = ClientData {
            ceremony_type: CeremonyType::Get,
            challenge: &request.challenge,
            origin: &request.origin,
            cross_origin: false,
        }
        .encode()?;
        let allowed = request
            .allow_credentials
            .iter()
            .map(|descriptor| {
                CanonicalPasskeyField {
                    name: PasskeyRequestField::AllowedCredentialId,
                    value: &descriptor.id,
                    min: 16,
                    max: MAX_CREDENTIAL_ID_BYTES,
                }
                .decode()?;
                Ok(descriptor.id.as_str())
            })
            .collect::<PasskeyAuthenticatorResult<HashSet<_>>>()?;
        let matching = credentials
            .iter()
            .filter(|credential| {
                credential.rp_id.eq_ignore_ascii_case(&request.rp_id)
                    && (allowed.is_empty() || allowed.contains(credential.credential_id.as_str()))
            })
            .collect::<Vec<_>>();
        let credential = matching
            .iter()
            .copied()
            .max_by_key(|credential| credential.signature_count)
            .ok_or(PasskeyAuthenticatorError::CredentialNotFound)?;
        if matching
            .iter()
            .any(|candidate| !credential.same_credential_material(candidate))
        {
            return Err(PasskeyAuthenticatorError::AmbiguousCredential);
        }
        credential
            .validate()
            .map_err(|_| PasskeyAuthenticatorError::InvalidKeyMaterial)?;
        let next_count = credential.signature_count.checked_increment()?;

        Ok(CheckedPasskeyAssertion {
            request,
            credential,
            next_count,
            client_data,
        })
    }
}
impl CheckedPasskeyAssertion<'_> {
    pub fn sign(self) -> PasskeyAuthenticatorResult<PasskeyAssertionResult> {
        let Self {
            request,
            credential,
            next_count,
            client_data,
        } = self;
        let authenticator_data = AssertionAuthenticatorData {
            rp_id: &credential.rp_id,
            count: u32::from(next_count),
            user_verified: request.user_verification.verifies_user(),
        }
        .encode();
        let mut signed_bytes = Zeroizing::new(authenticator_data.clone());
        signed_bytes.extend_from_slice(&Sha256::digest(&client_data));
        let PasskeyCredentialKey::Es256 {
            private_key_pkcs8, ..
        } = &credential.key;
        let signing_key = SigningKey::from(private_key_pkcs8.decode_es256()?);
        let signature: Signature = signing_key.sign(&signed_bytes);
        let mut updated_credential = credential.clone();
        updated_credential.signature_count = next_count;
        Ok(PasskeyAssertionResult {
            credential_id: credential.credential_id.clone(),
            client_data_json: Engine::encode(&URL_SAFE_NO_PAD, client_data),
            authenticator_data: Engine::encode(&URL_SAFE_NO_PAD, authenticator_data),
            signature: Engine::encode(&URL_SAFE_NO_PAD, signature.to_der().as_bytes()),
            user_handle: credential.user_handle.clone(),
            updated_credential,
        })
    }
}
impl crate::PasskeySecretV1 {
    fn same_credential_material(&self, right: &Self) -> bool {
        let left = self;
        left.version == right.version
            && left.rp_id.eq_ignore_ascii_case(&right.rp_id)
            && left.rp_name == right.rp_name
            && left.credential_id == right.credential_id
            && left.user_handle == right.user_handle
            && left.user_name == right.user_name
            && left.user_display_name == right.user_display_name
            && left.key == right.key
            && left.discoverable == right.discoverable
            && left.backup_eligible == right.backup_eligible
            && left.backup_state == right.backup_state
    }
}

#[cfg(test)]
mod tests {
    use super::super::encoding::CoseKeyBytes;
    use super::super::{
        CheckedPasskeyRegistration, Deserialize, PasskeyCredentialDescriptor,
        PasskeyRegistrationRequest, PasskeyUserVerification,
    };
    use super::*;
    use p256::ecdsa::{VerifyingKey, signature::Verifier};
    use std::ptr;
    use std::slice;

    impl PasskeyAssertionRequest {
        fn fixture() -> Self {
            Self {
                origin: "https://login.example.com".to_owned(),
                challenge: Engine::encode(&URL_SAFE_NO_PAD, [9_u8; 32]),
                rp_id: "example.com".to_owned(),
                allow_credentials: Vec::new(),
                user_verification: PasskeyUserVerification::Required,
            }
        }
    }

    struct AssertionRejection {
        request: PasskeyAssertionRequest,
        expected: PasskeyAuthenticatorError,
    }

    impl AssertionRejection {
        fn check(self) -> anyhow::Result<()> {
            match self.request.prepare(&[]) {
                Err(error) => assert_eq!(error, self.expected),
                Ok(_) => anyhow::bail!("invalid assertion reached signing state"),
            }
            Ok(())
        }
    }

    #[test]
    fn device_passphrase_assertion_refuses_required_and_omits_uv() -> anyhow::Result<()> {
        let mut request = PasskeyAssertionRequest::fixture();
        assert_eq!(
            request.user_verification.for_device_passphrase(),
            Err(crate::PasskeyRefusal::CeremonyNotAllowed)
        );
        let credential = PasskeyRegistrationRequest::fixture()
            .prepare(&[])?
            .generate()?
            .credential;
        for preference in [
            PasskeyUserVerification::Preferred,
            PasskeyUserVerification::Discouraged,
        ] {
            request.user_verification = preference
                .for_device_passphrase()
                .map_err(|_| anyhow::anyhow!("optional verification refused"))?;
            let assertion = request.prepare(slice::from_ref(&credential))?.sign()?;
            let data = Engine::decode(&URL_SAFE_NO_PAD, assertion.authenticator_data)?;
            assert_eq!(data.get(32), Some(&0x19));
        }
        Ok(())
    }

    #[test]
    fn admission_preserves_origin_challenge_allow_list_and_lookup_order() -> anyhow::Result<()> {
        let mut request = PasskeyAssertionRequest::fixture();
        request.origin = "https://unrelated.example.net".to_owned();
        request.challenge = "invalid=".to_owned();
        request.allow_credentials = vec![PasskeyCredentialDescriptor {
            id: "invalid=".to_owned(),
        }];
        AssertionRejection {
            request: request.clone(),
            expected: PasskeyAuthenticatorError::RpOriginMismatch,
        }
        .check()?;
        request.origin = "https://example.com".to_owned();
        AssertionRejection {
            request: request.clone(),
            expected: PasskeyAuthenticatorError::InvalidRequest(PasskeyRequestField::Challenge),
        }
        .check()?;
        request.challenge = Engine::encode(&URL_SAFE_NO_PAD, [2_u8; 16]);
        AssertionRejection {
            request: request.clone(),
            expected: PasskeyAuthenticatorError::InvalidRequest(
                PasskeyRequestField::AllowedCredentialId,
            ),
        }
        .check()?;
        request.allow_credentials.clear();
        AssertionRejection {
            request,
            expected: PasskeyAuthenticatorError::CredentialNotFound,
        }
        .check()?;
        Ok(())
    }

    #[test]
    fn checked_selection_borrows_highest_counter_and_drop_leaves_it_unchanged() -> anyhow::Result<()>
    {
        let registration = PasskeyRegistrationRequest::fixture()
            .prepare(&[])?
            .generate()?;
        let mut older = registration.credential.clone();
        older.signature_count = 3.into();
        let mut newer = registration.credential;
        newer.signature_count = 9.into();
        let credentials = vec![older, newer];
        let before = credentials.clone();
        let request = PasskeyAssertionRequest::fixture();
        let checked = request.prepare(&credentials)?;
        assert!(ptr::eq(
            ptr::from_ref(checked.request),
            ptr::from_ref(&request)
        ));
        assert!(ptr::eq(
            ptr::from_ref(checked.credential),
            ptr::from_ref(
                credentials
                    .get(1)
                    .unwrap_or_else(|| panic!("credential fixture must contain selected entry")),
            )
        ));
        assert_eq!(u32::from(checked.next_count), 10);
        drop(checked);
        assert_eq!(credentials, before);
        let signed = request.prepare(&credentials)?.sign()?;
        assert_eq!(u32::from(signed.updated_credential.signature_count), 10);
        assert_eq!(
            Some(&signed.credential_id),
            credentials
                .get(1)
                .map(|credential| &credential.credential_id)
        );
        assert_eq!(credentials, before);
        Ok(())
    }

    #[test]
    fn assertion_signature_verifies_and_counter_advances() -> anyhow::Result<()> {
        let registration = PasskeyRegistrationRequest::fixture()
            .prepare(&[])
            .and_then(CheckedPasskeyRegistration::generate)?;
        let request = PasskeyAssertionRequest {
            origin: "https://login.example.com".to_owned(),
            challenge: Engine::encode(&URL_SAFE_NO_PAD, [9_u8; 32]),
            rp_id: "example.com".to_owned(),
            allow_credentials: vec![PasskeyCredentialDescriptor {
                id: registration.credential.credential_id.clone(),
            }],
            user_verification: PasskeyUserVerification::Required,
        };
        let assertion = request
            .prepare(slice::from_ref(&registration.credential))
            .and_then(CheckedPasskeyAssertion::sign)?;
        assert_eq!(u32::from(assertion.updated_credential.signature_count), 1);
        let auth_data = Engine::decode(&URL_SAFE_NO_PAD, &assertion.authenticator_data)?;
        let client_data = Engine::decode(&URL_SAFE_NO_PAD, &assertion.client_data_json)?;
        let mut signed = auth_data;
        signed.extend_from_slice(&Sha256::digest(client_data));
        let signature =
            Signature::from_der(&Engine::decode(&URL_SAFE_NO_PAD, assertion.signature)?)?;
        let PasskeyCredentialKey::Es256 {
            public_key_cose, ..
        } = &registration.credential.key;
        let (x, y) = CoseKeyBytes(&Engine::decode(
            &URL_SAFE_NO_PAD,
            public_key_cose.encoded(),
        )?)
        .coordinates()?;
        let mut point = vec![4];
        point.extend_from_slice(&x);
        point.extend_from_slice(&y);
        let verifying = VerifyingKey::from_sec1_bytes(&point)?;
        verifying.verify(&signed, &signature)?;
        Ok(())
    }
    #[test]
    fn concurrent_counter_variants_resume_from_the_highest_counter() -> anyhow::Result<()> {
        let registration = PasskeyRegistrationRequest::fixture()
            .prepare(&[])
            .and_then(CheckedPasskeyRegistration::generate)?;
        let mut older = registration.credential.clone();
        older.signature_count = 2.into();
        let mut newer = registration.credential;
        newer.signature_count = 7.into();
        let request = PasskeyAssertionRequest {
            origin: "https://login.example.com".to_owned(),
            challenge: Engine::encode(&URL_SAFE_NO_PAD, [11_u8; 32]),
            rp_id: "example.com".to_owned(),
            allow_credentials: vec![PasskeyCredentialDescriptor {
                id: newer.credential_id.clone(),
            }],
            user_verification: PasskeyUserVerification::Required,
        };

        let assertion = request
            .prepare(&[older, newer])
            .and_then(CheckedPasskeyAssertion::sign)?;

        assert_eq!(u32::from(assertion.updated_credential.signature_count), 8);
        Ok(())
    }
    #[test]
    fn excluded_credentials_register_and_bad_descriptors_or_counters_fail_closed()
    -> anyhow::Result<()> {
        let credential = PasskeyRegistrationRequest::fixture()
            .prepare(&[])
            .and_then(CheckedPasskeyRegistration::generate)?
            .credential;
        // A vault that already holds the account's passkey registers another
        // one even when the site lists the first in excludeCredentials.
        let mut excluded_request = PasskeyRegistrationRequest::fixture();
        excluded_request.exclude_credentials = vec![PasskeyCredentialDescriptor {
            id: credential.credential_id.clone(),
        }];
        let another = excluded_request
            .prepare(slice::from_ref(&credential))
            .and_then(CheckedPasskeyRegistration::generate)?
            .credential;
        assert_ne!(another.credential_id, credential.credential_id);
        assert_eq!(another.user_handle, credential.user_handle);

        let mut assertion_request = PasskeyAssertionRequest {
            origin: "https://login.example.com".to_owned(),
            challenge: Engine::encode(&URL_SAFE_NO_PAD, [12_u8; 32]),
            rp_id: "example.com".to_owned(),
            allow_credentials: vec![PasskeyCredentialDescriptor {
                id: "not-base64url=".to_owned(),
            }],
            user_verification: PasskeyUserVerification::Required,
        };
        assert_eq!(
            assertion_request
                .prepare(slice::from_ref(&credential))
                .and_then(CheckedPasskeyAssertion::sign),
            Err(PasskeyAuthenticatorError::InvalidRequest(
                PasskeyRequestField::AllowedCredentialId
            ))
        );

        let mut exhausted = credential;
        exhausted.signature_count = u32::MAX.into();
        assertion_request.allow_credentials = vec![PasskeyCredentialDescriptor {
            id: exhausted.credential_id.clone(),
        }];
        assert_eq!(
            assertion_request
                .prepare(&[exhausted])
                .and_then(CheckedPasskeyAssertion::sign),
            Err(PasskeyAuthenticatorError::SignatureCounterExhausted)
        );
        Ok(())
    }

    /// Sites that prefer verification, or say nothing, get a verified
    /// assertion, as accounts like Google require for passkey sign-in.
    #[test]
    fn preferred_and_absent_verification_report_a_verified_user() -> anyhow::Result<()> {
        let absent: PasskeyAssertionRequest = serde_json::from_str(
            r#"{"origin":"https://login.example.com","challenge":"CQkJCQkJCQkJCQkJCQkJCQ","rpId":"example.com"}"#,
        )?;
        assert_eq!(absent.user_verification, PasskeyUserVerification::Preferred);
        let credential = PasskeyRegistrationRequest::fixture()
            .prepare(&[])
            .and_then(CheckedPasskeyRegistration::generate)?
            .credential;
        for (verification, flags) in [
            (PasskeyUserVerification::Required, 0x1d_u8),
            (PasskeyUserVerification::Preferred, 0x1d),
            (PasskeyUserVerification::Discouraged, 0x19),
        ] {
            let mut request = PasskeyAssertionRequest::fixture();
            request.user_verification = verification;
            let assertion = request
                .prepare(slice::from_ref(&credential))
                .and_then(CheckedPasskeyAssertion::sign)?;
            let auth_data = Engine::decode(&URL_SAFE_NO_PAD, &assertion.authenticator_data)?;
            assert_eq!(auth_data.get(32), Some(&flags), "{verification:?}");
        }
        Ok(())
    }

    #[derive(Deserialize)]
    struct SignedClientData {
        challenge: String,
    }

    /// Google's sign-in challenge is 8,244 bytes; Nook signs it like any other.
    #[test]
    fn google_sized_sign_in_challenge_is_signed() -> anyhow::Result<()> {
        let credential = PasskeyRegistrationRequest::fixture()
            .prepare(&[])
            .and_then(CheckedPasskeyRegistration::generate)?
            .credential;
        let mut request = PasskeyAssertionRequest::fixture();
        request.origin = "https://accounts.example.com".to_owned();
        request.challenge = Engine::encode(&URL_SAFE_NO_PAD, vec![0x5a_u8; 8_244]);
        let assertion = request
            .prepare(slice::from_ref(&credential))
            .and_then(CheckedPasskeyAssertion::sign)?;
        let client_data = Engine::decode(&URL_SAFE_NO_PAD, &assertion.client_data_json)?;
        let signed: SignedClientData = serde_json::from_slice(&client_data)?;
        assert_eq!(signed.challenge, request.challenge);
        Ok(())
    }

    /// A site that lists its credentials admits only those, so a vault passkey
    /// the site never registered is not offered; an empty list admits any.
    #[test]
    fn a_listing_site_admits_only_its_own_credentials() {
        let mut request = PasskeyAssertionRequest::fixture();
        assert!(request.allows_credential("any-vault-credential"));
        request.allow_credentials = vec![PasskeyCredentialDescriptor {
            id: "registered-credential".to_owned(),
        }];
        assert!(request.allows_credential("registered-credential"));
        assert!(!request.allows_credential("vault-only-credential"));
    }
}
