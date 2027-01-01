use crate::passkey_browser::{self, AssertionOptions, RegistrationOptions};
use crate::{BrowserCredentialCreationOptions, BrowserCredentialRequestOptions};
use crate::{TypedBoundaryError, TypedOutput};
use js_sys::Uint8Array;
use nook_auth2::{BrowserCredentialId, BrowserPrfInput, BrowserUserHandle};
use nook_core::PasskeyAssertionRequest;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, derive_more::From)]
pub struct NookPasskeySetup {
    setup: nook_core::DeviceKeyProtectionSetup,
}

#[wasm_bindgen]
impl NookPasskeySetup {
    #[wasm_bindgen(getter, js_name = userHandle)]
    pub fn user_handle(&self) -> Result<Uint8Array, crate::NookRejection> {
        Ok(BrowserUserHandle::from(self.setup.user_handle())
            .encode()?
            .js_value()
            .dyn_into()
            .map_err(|_| TypedBoundaryError::Output)?)
    }

    #[wasm_bindgen(getter, js_name = prfInput)]
    pub fn prf_input(&self) -> Result<Uint8Array, crate::NookRejection> {
        Ok(BrowserPrfInput::from(self.setup.prf_input())
            .encode()?
            .js_value()
            .dyn_into()
            .map_err(|_| TypedBoundaryError::Output)?)
    }

    #[wasm_bindgen]
    pub fn creation_options(
        &self,
        rp_id: &str,
        rp_name: &str,
    ) -> Result<BrowserCredentialCreationOptions, crate::NookRejection> {
        self.creation_options_with_label(rp_id, rp_name, passkey_browser::DEFAULT_PASSKEY_LABEL)
    }

    /// Build browser registration options with the label chosen by the caller.
    /// The browser ceremony remains in the presentation layer; this only
    /// prepares the typed `WebAuthn` request from Rust-owned setup material.
    #[wasm_bindgen]
    pub fn creation_options_with_label(
        &self,
        rp_id: &str,
        rp_name: &str,
        passkey_label: &str,
    ) -> Result<BrowserCredentialCreationOptions, crate::NookRejection> {
        BrowserCredentialCreationOptions::try_from(RegistrationOptions {
            rp_id,
            rp_name,
            passkey_label,
            setup: &self.setup,
        })
        .map_err(Into::into)
    }
}

#[wasm_bindgen]
#[derive(Clone, derive_more::From)]
pub struct NookPasskeyUnlockOptions {
    request: PasskeyAssertionRequest,
}

impl TryFrom<&nook_auth2::WrappedDeviceIdentityV3> for NookPasskeyUnlockOptions {
    type Error = nook_core::DeviceKeyProtectionError;

    fn try_from(record: &nook_core::WrappedDeviceIdentity) -> Result<Self, Self::Error> {
        PasskeyAssertionRequest::try_from(record).map(Self::from)
    }
}

#[wasm_bindgen]
impl NookPasskeyUnlockOptions {
    #[wasm_bindgen(getter, js_name = credentialId)]
    pub fn credential_id(&self) -> Result<Uint8Array, crate::NookRejection> {
        Ok(BrowserCredentialId::from(self.request.credential_id())
            .encode()?
            .js_value()
            .dyn_into()
            .map_err(|_| TypedBoundaryError::Output)?)
    }

    #[wasm_bindgen(getter, js_name = prfInput)]
    pub fn prf_input(&self) -> Result<Uint8Array, crate::NookRejection> {
        Ok(BrowserPrfInput::from(self.request.prf_input())
            .encode()?
            .js_value()
            .dyn_into()
            .map_err(|_| TypedBoundaryError::Output)?)
    }

    #[wasm_bindgen]
    pub fn request_options(
        &self,
        rp_id: &str,
    ) -> Result<BrowserCredentialRequestOptions, crate::NookRejection> {
        BrowserCredentialRequestOptions::try_from(AssertionOptions {
            rp_id,
            request: &self.request,
        })
        .map_err(Into::into)
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookJoinRequest {
    device_id: String,
    public_key: nook_core::DevicePublicKey,
    requested_at: String,
}

impl From<nook_core::JoinRequest> for NookJoinRequest {
    fn from(join: nook_core::JoinRequest) -> Self {
        Self {
            device_id: join.device_id.to_string(),
            public_key: join.public_key,
            requested_at: join.requested_at,
        }
    }
}

#[wasm_bindgen]
impl NookJoinRequest {
    #[wasm_bindgen(getter, js_name = deviceId)]
    pub fn device_id(&self) -> String {
        self.device_id.clone()
    }

    #[wasm_bindgen(getter, js_name = publicKey)]
    pub fn public_key(
        &self,
    ) -> Result<tsify::Ts<nook_core::DevicePublicKey>, crate::NookRejection> {
        Ok(self.public_key.encode()?)
    }

    #[wasm_bindgen(getter, js_name = requestedAt)]
    pub fn requested_at(&self) -> String {
        self.requested_at.clone()
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookVaultMember {
    auth_id: String,
    device_id: String,
    public_key: nook_core::DevicePublicKey,
    enrolled_at: String,
    label: nook_core::MemberLabel,
}

impl From<nook_core::VaultMember> for NookVaultMember {
    fn from(member: nook_core::VaultMember) -> Self {
        Self {
            auth_id: member.auth_id.to_string(),
            device_id: member.device_id.to_string(),
            public_key: member.public_key,
            enrolled_at: member.enrolled_at,
            label: member.label.into(),
        }
    }
}

#[wasm_bindgen]
impl NookVaultMember {
    #[wasm_bindgen(getter, js_name = authId)]
    pub fn auth_id(&self) -> String {
        self.auth_id.clone()
    }

    #[wasm_bindgen(getter, js_name = deviceId)]
    pub fn device_id(&self) -> String {
        self.device_id.clone()
    }

    #[wasm_bindgen(getter, js_name = publicKey)]
    pub fn public_key(
        &self,
    ) -> Result<tsify::Ts<nook_core::DevicePublicKey>, crate::NookRejection> {
        Ok(self.public_key.encode()?)
    }

    #[wasm_bindgen(getter, js_name = enrolledAt)]
    pub fn enrolled_at(&self) -> String {
        self.enrolled_at.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn label(&self) -> Result<tsify::Ts<nook_core::MemberLabel>, crate::NookRejection> {
        Ok(self.label.encode()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn passkey_getters_return_independent_uint8_arrays() -> Result<(), crate::NookRejection> {
        let setup = NookPasskeySetup::from(nook_core::DeviceKeyProtectionSetup::new(
            vec![1; 32].try_into()?,
            vec![4; 32].try_into()?,
        )?);
        let user = setup.user_handle()?;
        let registration_input = setup.prf_input()?;
        assert!(user.is_instance_of::<Uint8Array>());
        assert!(registration_input.is_instance_of::<Uint8Array>());
        assert_eq!(user.to_vec(), [1; 32]);
        assert_eq!(registration_input.to_vec(), [4; 32]);
        user.set_index(0, 0);
        registration_input.set_index(0, 0);
        assert_eq!(setup.user_handle()?.get_index(0), 1);
        assert_eq!(setup.prf_input()?.get_index(0), 4);

        let unlock = NookPasskeyUnlockOptions::from(PasskeyAssertionRequest::new(
            vec![9, 8].try_into()?,
            vec![7; 32].try_into()?,
        ));
        let credential = unlock.credential_id()?;
        let assertion_input = unlock.prf_input()?;
        assert!(credential.is_instance_of::<Uint8Array>());
        assert!(assertion_input.is_instance_of::<Uint8Array>());
        assert_eq!(credential.to_vec(), [9, 8]);
        assert_eq!(assertion_input.to_vec(), [7; 32]);
        credential.set_index(0, 0);
        assertion_input.set_index(0, 0);
        assert_eq!(unlock.credential_id()?.get_index(0), 9);
        assert_eq!(unlock.prf_input()?.get_index(0), 7);

        Ok(())
    }

    #[wasm_bindgen_test]
    fn access_wrappers_project_key_and_label_strings() -> Result<(), crate::NookRejection> {
        use crate::TypedInput;
        let app = nook_core::AppKey::generate()?;
        let join = NookJoinRequest {
            device_id: "device-1".into(),
            public_key: app.public_key(),
            requested_at: "2026-01-01".into(),
        };
        assert_eq!(join.device_id(), "device-1");
        assert_eq!(join.public_key()?.decode()?, app.public_key());
        assert_eq!(join.requested_at(), "2026-01-01");

        let member = NookVaultMember {
            auth_id: "auth-1".into(),
            device_id: "device-1".into(),
            public_key: app.public_key(),
            enrolled_at: "2026-01-02".into(),
            label: nook_core::MemberLabelState::Named("Alice".to_owned()).into(),
        };
        assert_eq!(member.auth_id(), "auth-1");
        assert_eq!(member.device_id(), "device-1");
        assert_eq!(member.public_key()?.decode()?, app.public_key());
        assert_eq!(member.enrolled_at(), "2026-01-02");
        assert_eq!(member.label()?.js_value(), "Alice");
        let unnamed = NookVaultMember {
            label: nook_core::MemberLabelState::Unnamed.into(),
            ..member
        };
        assert_eq!(unnamed.label()?.js_value(), "");
        Ok(())
    }
}
