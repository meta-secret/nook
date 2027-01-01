#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Local registration state binds setup data; it does not verify a browser ceremony.
use super::protected_identity::{
    DeviceIdentityProtection, PasskeyProtectionInput, PasskeyRecordMetadata, WrappedDeviceIdentity,
};
use super::{
    AppKey, DeviceKeyProtectionError, DeviceKeyProtectionResult, PasskeyAssertionRequest,
    PasskeyDeviceIdentityMaterial, PasskeyDeviceProtectionMode, PasskeyMemberSigner,
    PasskeyRegistrationPrfOutput, WebAuthnCredentialId, WebAuthnPrfInput, WebAuthnPrfOutput,
    WebAuthnUserHandle,
};

/// Borrowed setup supplied by the existing browser or direct completion boundary.
pub struct PasskeyRegistrationInput<'a> {
    pub credential_id: &'a WebAuthnCredentialId,
    pub user_handle: &'a WebAuthnUserHandle,
    pub prf_input: &'a WebAuthnPrfInput,
    pub mode: PasskeyDeviceProtectionMode,
}
/// One local registration attempt; no browser authorization is established here.
///
/// ```
/// use nook_auth2::{PasskeyRegistration, PasskeyRegistrationInput, WebAuthnPrfOutput};
/// let complete = |input: PasskeyRegistrationInput<'_>, output: &WebAuthnPrfOutput|
///     -> anyhow::Result<_> { Ok(PasskeyRegistration::from(input).complete(output)?) };
/// ```
///
/// ```compile_fail,E0382
/// use nook_auth2::{PasskeyRegistration, WebAuthnPrfOutput};
/// let twice = |registration: PasskeyRegistration<'_>, output: &WebAuthnPrfOutput|
///     -> anyhow::Result<_> {
///     registration.complete(output)?;
///     Ok(registration.complete(output)?)
/// };
/// ```
///
/// ```compile_fail,E0451
/// use nook_auth2::{PasskeyRegistration, PasskeyRegistrationInput};
/// let fabricate = |input: PasskeyRegistrationInput<'_>| {
///     let _ = PasskeyRegistration { input };
/// };
/// ```
#[derive(derive_more::From)]
pub struct PasskeyRegistration<'a> {
    input: PasskeyRegistrationInput<'a>,
}
/// The original registration remains bound while awaiting its PRF output.
///
/// ```
/// use nook_auth2::{AwaitingPasskeyAssertion, WebAuthnPrfOutput};
/// let finish = |pending: AwaitingPasskeyAssertion<'_>, output: &WebAuthnPrfOutput|
///     -> anyhow::Result<_> { Ok(pending.complete(output)?) };
/// ```
///
/// ```compile_fail,E0382
/// use nook_auth2::{AwaitingPasskeyAssertion, WebAuthnPrfOutput};
/// let twice = |pending: AwaitingPasskeyAssertion<'_>, output: &WebAuthnPrfOutput|
///     -> anyhow::Result<_> {
///     pending.complete(output)?;
///     Ok(pending.complete(output)?)
/// };
/// ```
///
/// ```compile_fail,E0599
/// use nook_auth2::AwaitingPasskeyAssertion;
/// let duplicate = |pending: AwaitingPasskeyAssertion<'_>| pending.clone();
/// ```
///
/// ```compile_fail,E0451
/// use nook_auth2::{AwaitingPasskeyAssertion, PasskeyAssertionRequest};
/// let substitute = |pending: AwaitingPasskeyAssertion<'_>, request: PasskeyAssertionRequest| {
///     let _ = AwaitingPasskeyAssertion { request, ..pending };
/// };
/// ```
///
/// ```compile_fail,E0505
/// use nook_auth2::{AwaitingPasskeyAssertion, WebAuthnPrfOutput};
/// let keep_observation = |pending: AwaitingPasskeyAssertion<'_>, output: &WebAuthnPrfOutput|
///     -> anyhow::Result<_> {
///     let request = pending.request();
///     let material = pending.complete(output)?;
///     let _ = request.credential_id();
///     Ok(material)
/// };
/// ```
pub struct AwaitingPasskeyAssertion<'a> {
    user_handle: &'a WebAuthnUserHandle,
    mode: PasskeyDeviceProtectionMode,
    request: PasskeyAssertionRequest,
}
pub enum PasskeyRegistrationOutcome<'a> {
    Complete(Box<PasskeyDeviceIdentityMaterial>),
    NeedsAssertion(AwaitingPasskeyAssertion<'a>),
}

impl<'a> PasskeyRegistration<'a> {
    pub fn resolve(
        self,
        output: PasskeyRegistrationPrfOutput,
    ) -> DeviceKeyProtectionResult<PasskeyRegistrationOutcome<'a>> {
        match output {
            PasskeyRegistrationPrfOutput::Available(output) => self
                .complete(&output)
                .map(Box::new)
                .map(PasskeyRegistrationOutcome::Complete),
            PasskeyRegistrationPrfOutput::Unavailable => {
                let request = PasskeyAssertionRequest::new(
                    self.input.credential_id.clone(),
                    self.input.prf_input.clone(),
                );
                Ok(PasskeyRegistrationOutcome::NeedsAssertion(
                    AwaitingPasskeyAssertion {
                        user_handle: self.input.user_handle,
                        mode: self.input.mode,
                        request,
                    },
                ))
            }
        }
    }
    pub fn complete(
        self,
        prf_output: &WebAuthnPrfOutput,
    ) -> DeviceKeyProtectionResult<PasskeyDeviceIdentityMaterial> {
        self.input.bind(prf_output).finish()
    }
}

/// A derived identity and signer use the same handle and PRF response.
/// An installation seals a fresh app key and never derives its signer.
enum PasskeyCompletion<'a> {
    Derive {
        metadata: PasskeyRecordMetadata<'a>,
        output: &'a WebAuthnPrfOutput,
    },
    ProtectInstallation(PasskeyProtectionInput<'a>),
}

impl<'a> PasskeyRegistrationInput<'a> {
    fn bind(self, output: &'a WebAuthnPrfOutput) -> PasskeyCompletion<'a> {
        let Self {
            credential_id,
            user_handle,
            prf_input,
            mode,
        } = self;
        match mode {
            PasskeyDeviceProtectionMode::Standard => PasskeyCompletion::Derive {
                metadata: PasskeyRecordMetadata {
                    credential_id,
                    user_handle,
                    prf_input,
                },
                output,
            },
            PasskeyDeviceProtectionMode::AntiHacker => {
                PasskeyCompletion::ProtectInstallation(PasskeyProtectionInput {
                    credential_id,
                    user_handle,
                    prf_input,
                    prf_output: output,
                })
            }
        }
    }
}

impl PasskeyCompletion<'_> {
    fn finish(self) -> DeviceKeyProtectionResult<PasskeyDeviceIdentityMaterial> {
        match self {
            Self::Derive { metadata, output } => {
                let identity_secret = metadata.user_handle.derive_identity(output)?;
                let signer =
                    PasskeyMemberSigner::Derived(metadata.user_handle.derive_signing_seed(output)?);
                let identity = AppKey::try_from(&identity_secret)
                    .map_err(|_| DeviceKeyProtectionError::InvalidDeviceIdentity)?;
                Ok(PasskeyDeviceIdentityMaterial {
                    device_id: identity.app_id().clone(),
                    identity_secret,
                    record: WrappedDeviceIdentity::from(metadata),
                    signer,
                })
            }
            Self::ProtectInstallation(input) => {
                let identity = AppKey::generate()
                    .map_err(|_| DeviceKeyProtectionError::InvalidDeviceIdentity)?;
                let identity_secret = identity.secret_string();
                let record =
                    DeviceIdentityProtection::from(&identity_secret).with_passkey(&input)?;
                Ok(PasskeyDeviceIdentityMaterial {
                    device_id: identity.app_id().clone(),
                    identity_secret,
                    record,
                    signer: PasskeyMemberSigner::Installation,
                })
            }
        }
    }
}

impl AwaitingPasskeyAssertion<'_> {
    #[must_use]
    pub fn request(&self) -> &PasskeyAssertionRequest {
        &self.request
    }
    pub fn complete(
        self,
        prf_output: &WebAuthnPrfOutput,
    ) -> DeviceKeyProtectionResult<PasskeyDeviceIdentityMaterial> {
        PasskeyRegistrationInput {
            credential_id: self.request.credential_id(),
            prf_input: self.request.prf_input(),
            user_handle: self.user_handle,
            mode: self.mode,
        }
        .bind(prf_output)
        .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        DeviceKeyProtectionSetup, DeviceProtectionMode, PasskeyIdentityUnlock,
        PasskeyRecoveryInput, PasskeyRecoveryRequest, WrappedDeviceIdentity,
    };
    use super::*;
    use crate::auth::mock_passkey::{
        MemoryPasskeyAuthenticator, MockPasskeyAssertionRequest, MockPasskeyRegistration,
        MockPasskeyRegistrationRequest, MockPasskeyUserAuthorization,
    };
    const TEST_RP_ID: &str = "localhost";
    struct RegistrationFixture {
        authenticator: MemoryPasskeyAuthenticator,
    }
    impl RegistrationFixture {
        fn new() -> Self {
            Self {
                authenticator: MemoryPasskeyAuthenticator::new(),
            }
        }
        fn typed_credential_id(value: &[u8]) -> anyhow::Result<WebAuthnCredentialId> {
            Ok(value.to_vec().try_into()?)
        }
        fn typed_user_handle(value: &[u8]) -> anyhow::Result<WebAuthnUserHandle> {
            Ok(value.to_vec().try_into()?)
        }
        fn typed_prf_output(value: &[u8]) -> anyhow::Result<WebAuthnPrfOutput> {
            Ok(value.to_vec().try_into()?)
        }
        fn approved_mock_registration(
            &mut self,
            setup: &DeviceKeyProtectionSetup,
        ) -> anyhow::Result<MockPasskeyRegistration> {
            Ok(self.authenticator.register(
                MockPasskeyRegistrationRequest::new(
                    TEST_RP_ID,
                    "Test passkey",
                    setup.user_handle().as_ref().to_vec(),
                    setup.prf_input().as_ref().to_vec(),
                ),
                MockPasskeyUserAuthorization::Approved,
            )?)
        }
        fn complete_mock_registration(
            &mut self,
        ) -> anyhow::Result<(
            DeviceKeyProtectionSetup,
            MockPasskeyRegistration,
            PasskeyDeviceIdentityMaterial,
        )> {
            let setup = DeviceKeyProtectionSetup::generate()?;
            let registration = self.approved_mock_registration(&setup)?;
            let credential_id =
                RegistrationFixture::typed_credential_id(registration.credential_id())?;
            let resolution = PasskeyRegistration::from(PasskeyRegistrationInput {
                credential_id: &credential_id,
                user_handle: setup.user_handle(),
                prf_input: setup.prf_input(),
                mode: PasskeyDeviceProtectionMode::Standard,
            })
            .resolve(PasskeyRegistrationPrfOutput::Available(
                RegistrationFixture::typed_prf_output(registration.prf_output())?,
            ))?;
            let PasskeyRegistrationOutcome::Complete(material) = resolution else {
                return Err(anyhow::anyhow!(
                    "registration should complete from create() PRF output"
                ));
            };
            Ok((setup, registration, *material))
        }
    }

    #[test]
    fn continuation_retains_setup_and_mode_through_both_completion_branches() -> anyhow::Result<()>
    {
        let credential_id = RegistrationFixture::typed_credential_id(&[7; 48])?;
        let user_handle = RegistrationFixture::typed_user_handle(&[8; 32])?;
        let prf_input = WebAuthnPrfInput::try_from(vec![9; 32])?;
        let output = RegistrationFixture::typed_prf_output(&[10; 32])?;
        for mode in [
            PasskeyDeviceProtectionMode::Standard,
            PasskeyDeviceProtectionMode::AntiHacker,
        ] {
            let registration = PasskeyRegistration::from(PasskeyRegistrationInput {
                credential_id: &credential_id,
                user_handle: &user_handle,
                prf_input: &prf_input,
                mode,
            });
            let PasskeyRegistrationOutcome::NeedsAssertion(pending) =
                registration.resolve(PasskeyRegistrationPrfOutput::Unavailable)?
            else {
                anyhow::bail!("missing PRF must retain the assertion continuation");
            };
            assert_eq!(pending.request().credential_id(), &credential_id);
            assert_eq!(pending.request().prf_input(), &prf_input);
            let material = pending.complete(&output)?;
            assert_eq!(
                WebAuthnCredentialId::try_from(material.record())?,
                credential_id
            );
            assert_eq!(
                WebAuthnUserHandle::try_from(material.record())?,
                user_handle
            );
            assert_eq!(WebAuthnPrfInput::try_from(material.record())?, prf_input);
            assert_eq!(
                DeviceProtectionMode::from(material.record()),
                DeviceProtectionMode::Passkey(mode)
            );
            assert_eq!(
                material.record().unlock_passkey(&PasskeyIdentityUnlock {
                    stored_device_id: material.device_id(),
                    prf_output: &output,
                })?,
                *material.identity_secret()
            );
            let immediate = PasskeyRegistration::from(PasskeyRegistrationInput {
                credential_id: &credential_id,
                user_handle: &user_handle,
                prf_input: &prf_input,
                mode,
            })
            .resolve(PasskeyRegistrationPrfOutput::Available(output.clone()))?;
            let PasskeyRegistrationOutcome::Complete(immediate) = immediate else {
                anyhow::bail!("available PRF must complete registration");
            };
            assert_eq!(
                DeviceProtectionMode::from(immediate.record()),
                DeviceProtectionMode::from(material.record())
            );
            assert_eq!(
                WebAuthnCredentialId::try_from(immediate.record())?,
                WebAuthnCredentialId::try_from(material.record())?
            );
            match mode {
                PasskeyDeviceProtectionMode::Standard => assert_eq!(*immediate, material),
                PasskeyDeviceProtectionMode::AntiHacker => {
                    assert!(matches!(
                        immediate.record(),
                        WrappedDeviceIdentity::PasskeyWrappedLocal(_)
                    ));
                    assert_eq!(
                        immediate.record().unlock_passkey(&PasskeyIdentityUnlock {
                            stored_device_id: immediate.device_id(),
                            prf_output: &output,
                        })?,
                        *immediate.identity_secret()
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn passkey_workflow_prf_missing_registration_falls_back_to_assertion() -> anyhow::Result<()> {
        let mut fixture = RegistrationFixture::new();
        let setup = DeviceKeyProtectionSetup::generate()?;
        let registration = fixture.approved_mock_registration(&setup)?;
        let credential_id = RegistrationFixture::typed_credential_id(registration.credential_id())?;
        let resolution = PasskeyRegistration::from(PasskeyRegistrationInput {
            credential_id: &credential_id,
            user_handle: setup.user_handle(),
            prf_input: setup.prf_input(),
            mode: PasskeyDeviceProtectionMode::Standard,
        })
        .resolve(PasskeyRegistrationPrfOutput::Unavailable)?;

        let PasskeyRegistrationOutcome::NeedsAssertion(pending) = resolution else {
            return Err(anyhow::anyhow!(
                "registration without PRF output requires a follow-up assertion"
            ));
        };
        let request = pending.request();
        assert_eq!(
            request.credential_id().as_ref(),
            registration.credential_id()
        );
        assert_eq!(request.prf_input(), setup.prf_input());

        let assertion = fixture.authenticator.authenticate(
            &MockPasskeyAssertionRequest::with_allowed_credential(
                TEST_RP_ID,
                request.credential_id().as_ref().to_vec(),
                request.prf_input().as_ref().to_vec(),
            ),
            MockPasskeyUserAuthorization::Approved,
        )?;
        let material = pending.complete(&RegistrationFixture::typed_prf_output(
            assertion.prf_output(),
        )?)?;

        assert_eq!(
            WebAuthnCredentialId::try_from(material.record())?,
            credential_id
        );
        assert_eq!(
            material.identity_secret(),
            &setup
                .user_handle()
                .derive_identity(&RegistrationFixture::typed_prf_output(
                    assertion.prf_output()
                )?)?
        );
        Ok(())
    }

    #[test]
    fn passkey_workflow_unlock_succeeds_from_stored_metadata() -> anyhow::Result<()> {
        let mut fixture = RegistrationFixture::new();
        let (_, registration, material) = fixture.complete_mock_registration()?;
        let request = crate::PasskeyAssertionRequest::try_from(material.record())?;
        let assertion = fixture.authenticator.authenticate(
            &MockPasskeyAssertionRequest::with_allowed_credential(
                TEST_RP_ID,
                request.credential_id().as_ref().to_vec(),
                request.prf_input().as_ref().to_vec(),
            ),
            MockPasskeyUserAuthorization::Approved,
        )?;

        let unlocked = material.record().unlock_passkey(&PasskeyIdentityUnlock {
            stored_device_id: material.device_id(),
            prf_output: &RegistrationFixture::typed_prf_output(assertion.prf_output())?,
        })?;

        assert_eq!(assertion.credential_id(), registration.credential_id());
        assert_eq!(&unlocked, material.identity_secret());

        let wrong_output = RegistrationFixture::typed_prf_output(&[99u8; 32])?;
        assert!(matches!(
            material.record().unlock_passkey(&PasskeyIdentityUnlock {
                stored_device_id: material.device_id(),
                prf_output: &wrong_output,
            }),
            Err(DeviceKeyProtectionError::DeviceIdentityMismatch)
        ));
        Ok(())
    }

    #[test]
    fn passkey_workflow_recovery_reconstructs_metadata_after_local_record_loss()
    -> anyhow::Result<()> {
        let mut fixture = RegistrationFixture::new();
        let (_, registration, original) = fixture.complete_mock_registration()?;
        let recovery_request = PasskeyRecoveryRequest::deterministic();
        let assertion = fixture.authenticator.authenticate(
            &MockPasskeyAssertionRequest::discoverable(
                TEST_RP_ID,
                recovery_request.prf_input().as_ref().to_vec(),
            ),
            MockPasskeyUserAuthorization::Approved,
        )?;

        let recovered = PasskeyRecoveryRequest::deterministic().recover(&PasskeyRecoveryInput {
            credential_id: &RegistrationFixture::typed_credential_id(assertion.credential_id())?,
            user_handle: &RegistrationFixture::typed_user_handle(assertion.user_handle())?,
            prf_output: &RegistrationFixture::typed_prf_output(assertion.prf_output())?,
        })?;

        assert_eq!(recovered.device_id(), original.device_id());
        assert_eq!(recovered.identity_secret(), original.identity_secret());
        assert_eq!(
            WebAuthnCredentialId::try_from(recovered.record())?,
            RegistrationFixture::typed_credential_id(registration.credential_id())?
        );
        assert_eq!(
            WebAuthnPrfInput::try_from(recovered.record())?,
            WebAuthnPrfInput::deterministic()
        );
        Ok(())
    }
}
