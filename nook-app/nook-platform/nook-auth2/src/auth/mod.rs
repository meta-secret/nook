//! App-key, keyring, enrollment, and unlock-domain primitives.

pub mod device_key_protection;
mod domain_numbers;
pub mod enrollment;
pub mod keyring;
pub(crate) mod keyring_dek_grant;
pub mod keyring_directory;
pub(crate) mod keyring_genesis;
pub mod local_key_store;
pub mod multi_device;
pub mod recovery_passphrase;
pub mod sentinel_genesis;
mod sentinel_genesis_types;
mod sentinel_signing;
pub mod sentinel_unlock;
mod slip39;

pub use domain_numbers::{
    EnrollmentKeyDerivationIterations, KeyringControlEpoch, MockPasskeyCredentialCount,
    PasswordCharacterCount, PasswordWorkFactor, SentinelParticipantCount, SentinelRecordCount,
    SentinelShareCount, SentinelShareIndex, SentinelThreshold, SupportedSentinelQuorum,
    UnsupportedSentinelQuorum,
};

#[cfg(any(test, feature = "mock-passkey"))]
pub mod mock_passkey {
    //! In-memory passkey authenticator emulator for Rust tests and local tooling.
    //!
    //! This module models the part of a resident `WebAuthn` passkey provider that
    //! Nook needs at the device-protection boundary: credential storage, explicit
    //! user authorization, RP-scoped lookup, and PRF output. It does not replace the
    //! production browser ceremony; real web builds still use `navigator.credentials`.

    use std::collections::HashMap;
    use std::fmt;

    use getrandom::{Error as RandomError, fill};
    use sha2::{Digest, Sha256};
    use thiserror::Error;
    use zeroize::Zeroizing;

    use crate::MockPasskeyCredentialCount;
    use crate::errors::DeviceKeyProtectionError;

    const MOCK_CREDENTIAL_ID_LEN: usize = 32;
    const MOCK_PASSKEY_SECRET_LEN: usize = 32;
    const MOCK_PASSKEY_PRF_CONTEXT: &[u8] = b"nook/mock-passkey-prf/v1";

    pub type MockPasskeyResult<T> = Result<T, MockPasskeyError>;

    #[derive(Debug, Error)]
    pub enum MockPasskeyError {
        #[error("Mock passkey user authorization was denied.")]
        AuthorizationDenied,

        #[error("Mock passkey RP id is required.")]
        RpIdEmpty,

        #[error("No matching mock passkey credential was found.")]
        NoMatchingCredential,

        #[error("Multiple discoverable mock passkey credentials match the RP id.")]
        AmbiguousDiscoverableCredential,

        #[error("Mock passkey credential belongs to a different RP id.")]
        RpIdMismatch,

        #[error("Mock passkey credential id collided with an existing credential.")]
        CredentialIdCollision,

        #[error("{0}")]
        DeviceProtection(#[from] DeviceKeyProtectionError),

        #[error("Failed to generate mock passkey random bytes: {0}")]
        RandomBytes(#[from] RandomError),
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MockPasskeyUserAuthorization {
        Approved,
        Denied,
    }

    impl MockPasskeyUserAuthorization {
        fn require_approved(self) -> MockPasskeyResult<()> {
            match self {
                Self::Approved => Ok(()),
                Self::Denied => Err(MockPasskeyError::AuthorizationDenied),
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct MockPasskeyRegistrationRequest {
        rp_id: String,
        label: String,
        user_handle: Vec<u8>,
        prf_input: Vec<u8>,
    }

    impl MockPasskeyRegistrationRequest {
        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock request mirrors WebAuthn user-handle and PRF-input ArrayBuffer bytes"
            )
        )]
        pub fn new(
            rp_id: impl Into<String>,
            label: impl Into<String>,
            user_handle: impl Into<Vec<u8>>,
            prf_input: impl Into<Vec<u8>>,
        ) -> Self {
            Self {
                rp_id: rp_id.into(),
                label: label.into(),
                user_handle: user_handle.into(),
                prf_input: prf_input.into(),
            }
        }

        #[must_use]
        pub fn rp_id(&self) -> &str {
            &self.rp_id
        }

        #[must_use]
        pub fn label(&self) -> &str {
            &self.label
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock request exposes the WebAuthn user handle as ArrayBuffer bytes"
            )
        )]
        pub fn user_handle(&self) -> &[u8] {
            &self.user_handle
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock request exposes the WebAuthn PRF input as ArrayBuffer bytes"
            )
        )]
        pub fn prf_input(&self) -> &[u8] {
            &self.prf_input
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct MockPasskeyAssertionRequest {
        rp_id: String,
        allow_credentials: Vec<Vec<u8>>,
        prf_input: Vec<u8>,
    }

    impl MockPasskeyAssertionRequest {
        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock request accepts WebAuthn PRF-input ArrayBuffer bytes"
            )
        )]
        pub fn discoverable(rp_id: impl Into<String>, prf_input: impl Into<Vec<u8>>) -> Self {
            Self {
                rp_id: rp_id.into(),
                allow_credentials: Vec::new(),
                prf_input: prf_input.into(),
            }
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock request accepts WebAuthn credential-id and PRF-input ArrayBuffer bytes"
            )
        )]
        pub fn with_allowed_credential(
            rp_id: impl Into<String>,
            credential_id: impl Into<Vec<u8>>,
            prf_input: impl Into<Vec<u8>>,
        ) -> Self {
            Self {
                rp_id: rp_id.into(),
                allow_credentials: vec![credential_id.into()],
                prf_input: prf_input.into(),
            }
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock request accepts WebAuthn credential-id and PRF-input ArrayBuffer byte collections"
            )
        )]
        pub fn with_allowed_credentials(
            rp_id: impl Into<String>,
            allow_credentials: impl Into<Vec<Vec<u8>>>,
            prf_input: impl Into<Vec<u8>>,
        ) -> Self {
            Self {
                rp_id: rp_id.into(),
                allow_credentials: allow_credentials.into(),
                prf_input: prf_input.into(),
            }
        }

        #[must_use]
        pub fn rp_id(&self) -> &str {
            &self.rp_id
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock request exposes WebAuthn credential ids as ArrayBuffer byte collections"
            )
        )]
        pub fn allow_credentials(&self) -> &[Vec<u8>] {
            &self.allow_credentials
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock request exposes the WebAuthn PRF input as ArrayBuffer bytes"
            )
        )]
        pub fn prf_input(&self) -> &[u8] {
            &self.prf_input
        }
    }

    impl fmt::Debug for MockPasskeyRegistration {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("MockPasskeyRegistration([REDACTED])")
        }
    }

    #[derive(Clone, PartialEq, Eq)]
    pub struct MockPasskeyRegistration {
        credential_id: Vec<u8>,
        user_handle: Vec<u8>,
        prf_output: Zeroizing<[u8; 32]>,
    }

    impl MockPasskeyRegistration {
        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock registration exposes the WebAuthn credential id as ArrayBuffer bytes"
            )
        )]
        pub fn credential_id(&self) -> &[u8] {
            &self.credential_id
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock registration exposes the WebAuthn user handle as ArrayBuffer bytes"
            )
        )]
        pub fn user_handle(&self) -> &[u8] {
            &self.user_handle
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock registration exposes WebAuthn PRF extension output as ArrayBuffer bytes"
            )
        )]
        pub fn prf_output(&self) -> &[u8] {
            self.prf_output.as_slice()
        }
    }

    impl fmt::Debug for MockPasskeyAssertion {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("MockPasskeyAssertion([REDACTED])")
        }
    }

    #[derive(Clone, PartialEq, Eq)]
    pub struct MockPasskeyAssertion {
        credential_id: Vec<u8>,
        user_handle: Vec<u8>,
        prf_output: Zeroizing<[u8; 32]>,
        sign_count: u32,
    }

    impl MockPasskeyAssertion {
        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock assertion exposes the WebAuthn credential id as ArrayBuffer bytes"
            )
        )]
        pub fn credential_id(&self) -> &[u8] {
            &self.credential_id
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock assertion exposes the WebAuthn user handle as ArrayBuffer bytes"
            )
        )]
        pub fn user_handle(&self) -> &[u8] {
            &self.user_handle
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock assertion exposes WebAuthn PRF extension output as ArrayBuffer bytes"
            )
        )]
        pub fn prf_output(&self) -> &[u8] {
            self.prf_output.as_slice()
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock assertion exposes the WebAuthn authenticator-data sign counter scalar"
            )
        )]
        pub fn sign_count(&self) -> u32 {
            self.sign_count
        }
    }

    impl fmt::Debug for StoredMockPasskey {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("StoredMockPasskey([REDACTED])")
        }
    }

    #[derive(Clone, PartialEq, Eq)]
    pub struct StoredMockPasskey {
        rp_id: String,
        label: String,
        credential_id: Vec<u8>,
        user_handle: Vec<u8>,
        secret: Zeroizing<[u8; MOCK_PASSKEY_SECRET_LEN]>,
        sign_count: u32,
    }

    impl StoredMockPasskey {
        #[must_use]
        pub fn rp_id(&self) -> &str {
            &self.rp_id
        }

        #[must_use]
        pub fn label(&self) -> &str {
            &self.label
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock credential exposes the WebAuthn credential id as ArrayBuffer bytes"
            )
        )]
        pub fn credential_id(&self) -> &[u8] {
            &self.credential_id
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock credential exposes the WebAuthn user handle as ArrayBuffer bytes"
            )
        )]
        pub fn user_handle(&self) -> &[u8] {
            &self.user_handle
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock credential exposes the WebAuthn authenticator-data sign counter scalar"
            )
        )]
        pub fn sign_count(&self) -> u32 {
            self.sign_count
        }
    }

    #[derive(Debug, Default)]
    pub struct MemoryPasskeyAuthenticator {
        credentials: HashMap<Vec<u8>, StoredMockPasskey>,
    }

    impl MemoryPasskeyAuthenticator {
        #[must_use]
        pub fn new() -> Self {
            Self::default()
        }

        pub fn register(
            &mut self,
            request: MockPasskeyRegistrationRequest,
            authorization: MockPasskeyUserAuthorization,
        ) -> MockPasskeyResult<MockPasskeyRegistration> {
            authorization.require_approved()?;
            validate_rp_id(&request.rp_id)?;
            validate_user_handle(&request.user_handle)?;
            validate_prf_input(&request.prf_input)?;

            let credential_id = self.generate_unique_credential_id()?;
            let mut secret = Zeroizing::new([0u8; MOCK_PASSKEY_SECRET_LEN]);
            fill(secret.as_mut_slice())?;
            let prf_output = Zeroizing::new(evaluate_mock_prf(&secret, &request.prf_input));

            let stored = StoredMockPasskey {
                rp_id: request.rp_id,
                label: request.label,
                credential_id: credential_id.clone(),
                user_handle: request.user_handle.clone(),
                secret,
                sign_count: 0,
            };
            self.credentials.insert(credential_id.clone(), stored);

            Ok(MockPasskeyRegistration {
                credential_id,
                user_handle: request.user_handle,
                prf_output,
            })
        }

        pub fn authenticate(
            &mut self,
            request: &MockPasskeyAssertionRequest,
            authorization: MockPasskeyUserAuthorization,
        ) -> MockPasskeyResult<MockPasskeyAssertion> {
            authorization.require_approved()?;
            validate_rp_id(&request.rp_id)?;
            validate_prf_input(&request.prf_input)?;

            let credential_id = self.match_credential_id(request)?;
            self.credentials
                .get_mut(&credential_id)
                .ok_or(MockPasskeyError::NoMatchingCredential)
                .map(|credential| {
                    credential.sign_count = credential.sign_count.saturating_add(1);
                    MockPasskeyAssertion {
                        credential_id: credential.credential_id.clone(),
                        user_handle: credential.user_handle.clone(),
                        prf_output: Zeroizing::new(evaluate_mock_prf(
                            &credential.secret,
                            &request.prf_input,
                        )),
                        sign_count: credential.sign_count,
                    }
                })
        }

        #[must_use]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "FFI boundary: mock authenticator looks up a WebAuthn credential-id ArrayBuffer"
            )
        )]
        pub fn credential(&self, credential_id: &[u8]) -> MockPasskeyResult<&StoredMockPasskey> {
            self.credentials
                .get(credential_id)
                .ok_or(MockPasskeyError::NoMatchingCredential)
        }

        #[must_use]
        pub fn credential_count(&self) -> MockPasskeyCredentialCount {
            self.credentials.len().into()
        }

        fn generate_unique_credential_id(&self) -> MockPasskeyResult<Vec<u8>> {
            for _ in 0..8 {
                let mut credential_id = vec![0u8; MOCK_CREDENTIAL_ID_LEN];
                fill(&mut credential_id)?;
                if !self.credentials.contains_key(&credential_id) {
                    return Ok(credential_id);
                }
            }
            Err(MockPasskeyError::CredentialIdCollision)
        }

        fn match_credential_id(
            &self,
            request: &MockPasskeyAssertionRequest,
        ) -> MockPasskeyResult<Vec<u8>> {
            if request.allow_credentials.is_empty() {
                let mut candidates = self
                    .credentials
                    .iter()
                    .filter(|(_, credential)| credential.rp_id == request.rp_id);
                let (credential_id, _) = candidates
                    .next()
                    .ok_or(MockPasskeyError::NoMatchingCredential)?;
                if candidates.next().is_some() {
                    return Err(MockPasskeyError::AmbiguousDiscoverableCredential);
                }
                return Ok(credential_id.clone());
            }

            let mut saw_wrong_rp = false;
            for credential_id in &request.allow_credentials {
                if let Some(credential) = self.credentials.get(credential_id) {
                    if credential.rp_id == request.rp_id {
                        return Ok(credential_id.clone());
                    }
                    saw_wrong_rp = true;
                }
            }
            if saw_wrong_rp {
                Err(MockPasskeyError::RpIdMismatch)
            } else {
                Err(MockPasskeyError::NoMatchingCredential)
            }
        }
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: mock passkey test fixture validation helper"
        )
    )]
    fn validate_rp_id(rp_id: &str) -> MockPasskeyResult<()> {
        if rp_id.trim().is_empty() {
            Err(MockPasskeyError::RpIdEmpty)
        } else {
            Ok(())
        }
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: mock passkey test fixture validation helper"
        )
    )]
    fn validate_user_handle(user_handle: &[u8]) -> MockPasskeyResult<()> {
        if user_handle.is_empty() || user_handle.len() > 64 {
            Err(DeviceKeyProtectionError::UserHandleInvalid.into())
        } else {
            Ok(())
        }
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: mock passkey test fixture validation helper"
        )
    )]
    fn validate_prf_input(prf_input: &[u8]) -> MockPasskeyResult<()> {
        if prf_input.len() == 32 {
            Ok(())
        } else {
            Err(DeviceKeyProtectionError::PrfInputInvalid.into())
        }
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: mock passkey test fixture cryptographic helper"
        )
    )]
    fn evaluate_mock_prf(secret: &[u8; MOCK_PASSKEY_SECRET_LEN], prf_input: &[u8]) -> [u8; 32] {
        let mut digest = Sha256::new();
        digest.update(MOCK_PASSKEY_PRF_CONTEXT);
        append_hash_field(&mut digest, secret);
        append_hash_field(&mut digest, prf_input);
        digest.finalize().into()
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: mock passkey test fixture hash helper"
        )
    )]
    fn append_hash_field(digest: &mut Sha256, value: &[u8]) {
        digest.update(u32::try_from(value.len()).unwrap_or(u32::MAX).to_be_bytes());
        digest.update(value);
    }

    #[cfg(test)]
    mod tests {
        use crate::{PasskeyRecordMetadata, WrappedDeviceIdentity};
        use std::cmp::Ordering;
        use std::error::Error as _;

        use super::*;
        use crate::{
            WebAuthnCredentialId, WebAuthnPrfInput, WebAuthnPrfOutput, WebAuthnUserHandle,
        };

        const RP_ID: &str = "localhost";

        fn approved_registration(
            authenticator: &mut MemoryPasskeyAuthenticator,
            user_handle: Vec<u8>,
        ) -> anyhow::Result<MockPasskeyRegistration> {
            Ok(authenticator.register(
                MockPasskeyRegistrationRequest::new(
                    RP_ID,
                    "Test passkey",
                    user_handle,
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            )?)
        }

        #[test]
        fn registers_and_authorizes_device_identity_material() -> anyhow::Result<()> {
            let mut authenticator = MemoryPasskeyAuthenticator::new();
            let registration = approved_registration(&mut authenticator, vec![8; 32])?;
            let assertion = authenticator.authenticate(
                &MockPasskeyAssertionRequest::with_allowed_credential(
                    RP_ID,
                    registration.credential_id().to_vec(),
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            )?;

            assert_eq!(registration.credential_id(), assertion.credential_id());
            assert_eq!(registration.user_handle(), assertion.user_handle());
            assert_eq!(
                registration.prf_output().cmp(assertion.prf_output()),
                Ordering::Equal
            );
            assert_eq!(assertion.sign_count(), 1);
            assert!(
                WebAuthnUserHandle::try_from(assertion.user_handle().to_vec())?
                    .derive_identity(&WebAuthnPrfOutput::try_from(
                        assertion.prf_output().to_vec()
                    )?)
                    .is_ok()
            );
            Ok(())
        }

        #[test]
        fn discoverable_assertion_recovers_same_passkey_after_local_metadata_is_missing()
        -> anyhow::Result<()> {
            let mut authenticator = MemoryPasskeyAuthenticator::new();
            let registration = approved_registration(&mut authenticator, vec![9; 32])?;
            let original_identity =
                WebAuthnUserHandle::try_from(registration.user_handle().to_vec())?
                    .derive_identity(&WebAuthnPrfOutput::try_from(
                        registration.prf_output().to_vec(),
                    )?)?;

            let assertion = authenticator.authenticate(
                &MockPasskeyAssertionRequest::discoverable(
                    RP_ID,
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            )?;
            let recovered_identity =
                WebAuthnUserHandle::try_from(assertion.user_handle().to_vec())?.derive_identity(
                    &WebAuthnPrfOutput::try_from(assertion.prf_output().to_vec())?,
                )?;
            let recovered_record = WrappedDeviceIdentity::from(PasskeyRecordMetadata {
                credential_id: &WebAuthnCredentialId::try_from(assertion.credential_id().to_vec())?,
                user_handle: &WebAuthnUserHandle::try_from(assertion.user_handle().to_vec())?,
                prf_input: &WebAuthnPrfInput::deterministic(),
            });

            assert_eq!(recovered_identity, original_identity);
            assert_eq!(
                WebAuthnCredentialId::try_from(&recovered_record)?,
                WebAuthnCredentialId::try_from(registration.credential_id().to_vec())?
            );
            Ok(())
        }

        #[test]
        fn user_can_deny_registration_before_any_passkey_is_stored() {
            let mut authenticator = MemoryPasskeyAuthenticator::new();
            let result = authenticator.register(
                MockPasskeyRegistrationRequest::new(
                    RP_ID,
                    "Denied",
                    vec![8; 32],
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Denied,
            );

            assert!(matches!(result, Err(MockPasskeyError::AuthorizationDenied)));
            assert_eq!(usize::from(authenticator.credential_count()), 0);
        }

        #[test]
        fn user_can_deny_assertion_without_incrementing_sign_count() -> anyhow::Result<()> {
            let mut authenticator = MemoryPasskeyAuthenticator::new();
            let registration = approved_registration(&mut authenticator, vec![8; 32])?;

            let result = authenticator.authenticate(
                &MockPasskeyAssertionRequest::with_allowed_credential(
                    RP_ID,
                    registration.credential_id().to_vec(),
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Denied,
            );

            assert!(matches!(result, Err(MockPasskeyError::AuthorizationDenied)));
            assert_eq!(
                authenticator
                    .credential(registration.credential_id())?
                    .sign_count(),
                0
            );
            Ok(())
        }

        #[test]
        fn assertion_rejects_unknown_allowed_credential() -> anyhow::Result<()> {
            let mut authenticator = MemoryPasskeyAuthenticator::new();
            approved_registration(&mut authenticator, vec![8; 32])?;

            let result = authenticator.authenticate(
                &MockPasskeyAssertionRequest::with_allowed_credential(
                    RP_ID,
                    vec![44; 32],
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            );

            assert!(matches!(
                result,
                Err(MockPasskeyError::NoMatchingCredential)
            ));
            Ok(())
        }

        #[test]
        fn assertion_rejects_credential_registered_for_another_rp() -> anyhow::Result<()> {
            let mut authenticator = MemoryPasskeyAuthenticator::new();
            let registration = approved_registration(&mut authenticator, vec![8; 32])?;

            let result = authenticator.authenticate(
                &MockPasskeyAssertionRequest::with_allowed_credential(
                    "example.com",
                    registration.credential_id().to_vec(),
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            );

            assert!(matches!(result, Err(MockPasskeyError::RpIdMismatch)));
            assert_eq!(
                authenticator
                    .credential(registration.credential_id())?
                    .sign_count(),
                0
            );
            let discoverable = authenticator.authenticate(
                &MockPasskeyAssertionRequest::discoverable(
                    "example.com",
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            );
            assert!(matches!(
                discoverable,
                Err(MockPasskeyError::NoMatchingCredential)
            ));
            assert_eq!(
                authenticator
                    .credential(registration.credential_id())?
                    .sign_count(),
                0
            );
            Ok(())
        }

        #[test]
        fn allowed_credentials_are_checked_in_browser_order() -> anyhow::Result<()> {
            let mut authenticator = MemoryPasskeyAuthenticator::new();
            let first = approved_registration(&mut authenticator, vec![1; 32])?;
            let second = approved_registration(&mut authenticator, vec![2; 32])?;

            let assertion = authenticator.authenticate(
                &MockPasskeyAssertionRequest::with_allowed_credentials(
                    RP_ID,
                    vec![
                        vec![77; 32],
                        second.credential_id().to_vec(),
                        first.credential_id().to_vec(),
                    ],
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            )?;

            assert_eq!(assertion.credential_id(), second.credential_id());
            assert_eq!(
                authenticator
                    .credential(first.credential_id())?
                    .sign_count(),
                0
            );
            assert_eq!(
                authenticator
                    .credential(second.credential_id())?
                    .sign_count(),
                1
            );
            Ok(())
        }

        #[test]
        fn discoverable_assertion_rejects_ambiguous_same_rp_credentials() -> anyhow::Result<()> {
            let mut authenticator = MemoryPasskeyAuthenticator::new();
            let first = approved_registration(&mut authenticator, vec![1; 32])?;
            let second = approved_registration(&mut authenticator, vec![2; 32])?;

            let result = authenticator.authenticate(
                &MockPasskeyAssertionRequest::discoverable(
                    RP_ID,
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            );

            assert!(matches!(
                result,
                Err(MockPasskeyError::AmbiguousDiscoverableCredential)
            ));
            assert_eq!(
                authenticator
                    .credential(first.credential_id())?
                    .sign_count(),
                0
            );
            assert_eq!(
                authenticator
                    .credential(second.credential_id())?
                    .sign_count(),
                0
            );
            Ok(())
        }

        #[test]
        fn separate_passkeys_produce_distinct_device_identities() -> anyhow::Result<()> {
            let mut authenticator = MemoryPasskeyAuthenticator::new();
            let first = approved_registration(&mut authenticator, vec![1; 32])?;
            let second = approved_registration(&mut authenticator, vec![2; 32])?;

            let first_identity = WebAuthnUserHandle::try_from(first.user_handle().to_vec())?
                .derive_identity(&WebAuthnPrfOutput::try_from(first.prf_output().to_vec())?)?;
            let second_identity = WebAuthnUserHandle::try_from(second.user_handle().to_vec())?
                .derive_identity(&WebAuthnPrfOutput::try_from(second.prf_output().to_vec())?)?;

            assert_ne!(first.credential_id(), second.credential_id());
            assert_ne!(first_identity, second_identity);
            Ok(())
        }

        #[test]
        fn random_failure_preserves_the_platform_error() {
            let cause = RandomError::UNSUPPORTED;
            let error = MockPasskeyError::from(cause);
            assert_eq!(
                error
                    .source()
                    .and_then(|source| source.downcast_ref::<RandomError>()),
                Some(&cause)
            );
            assert_eq!(
                error.to_string(),
                format!("Failed to generate mock passkey random bytes: {cause}")
            );
        }

        #[test]
        fn invalid_webauthn_material_is_rejected_before_storage_or_assertion() {
            let mut authenticator = MemoryPasskeyAuthenticator::new();

            let bad_user = authenticator.register(
                MockPasskeyRegistrationRequest::new(
                    RP_ID,
                    "Bad user",
                    Vec::<u8>::new(),
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            );
            let bad_prf = authenticator.authenticate(
                &MockPasskeyAssertionRequest::discoverable(RP_ID, vec![1; 31]),
                MockPasskeyUserAuthorization::Approved,
            );
            let bad_rp = authenticator.authenticate(
                &MockPasskeyAssertionRequest::discoverable(
                    " ",
                    WebAuthnPrfInput::deterministic().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            );

            let Err(error) = bad_user else {
                panic!("invalid user handle was accepted");
            };
            assert!(matches!(
                error,
                MockPasskeyError::DeviceProtection(DeviceKeyProtectionError::UserHandleInvalid)
            ));
            assert!(matches!(
                error
                    .source()
                    .and_then(|source| source.downcast_ref::<DeviceKeyProtectionError>()),
                Some(DeviceKeyProtectionError::UserHandleInvalid)
            ));
            assert!(matches!(
                bad_prf,
                Err(MockPasskeyError::DeviceProtection(
                    DeviceKeyProtectionError::PrfInputInvalid
                ))
            ));
            assert!(matches!(bad_rp, Err(MockPasskeyError::RpIdEmpty)));
            assert_eq!(usize::from(authenticator.credential_count()), 0);
        }
    }
}
