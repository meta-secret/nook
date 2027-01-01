use crate::BrowserPasskeyRequestOptions;
use crate::TypedOutput;
use crate::passkey_browser;
use crate::{BrowserCredentialCreationOptions, BrowserCredentialRequestOptions};
use crate::{BrowserPasskeyClient, BrowserPasskeyCreationOptions};
use nook_core::PasskeyAssertionRequest;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, derive_more::From)]
pub struct NookPasskeySetup {
    setup: nook_core::DeviceKeyProtectionSetup,
}

#[wasm_bindgen]
impl NookPasskeySetup {
    #[wasm_bindgen(getter, js_name = userHandle)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `user_handle` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub fn user_handle(&self) -> Vec<u8> {
        self.setup.user_handle().as_ref().to_vec()
    }

    #[wasm_bindgen(getter, js_name = prfInput)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `prf_input` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub fn prf_input(&self) -> Vec<u8> {
        self.setup.prf_input().as_ref().to_vec()
    }

    #[wasm_bindgen]
    pub fn creation_options(
        &self,
        rp_id: &str,
        rp_name: &str,
    ) -> Result<BrowserCredentialCreationOptions, crate::NookRejection> {
        BrowserPasskeyClient::creation_options(BrowserPasskeyCreationOptions {
            rp_id,
            rp_name,
            passkey_label: passkey_browser::DEFAULT_PASSKEY_LABEL,
            user_handle: self.setup.user_handle().as_ref(),
            prf_input: self.setup.prf_input().as_ref(),
        })
        .map_err(Into::into)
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
        BrowserPasskeyClient::creation_options(BrowserPasskeyCreationOptions {
            rp_id,
            rp_name,
            passkey_label,
            user_handle: self.setup.user_handle().as_ref(),
            prf_input: self.setup.prf_input().as_ref(),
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
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `credential_id` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub fn credential_id(&self) -> Vec<u8> {
        self.request.credential_id().as_ref().to_vec()
    }

    #[wasm_bindgen(getter, js_name = prfInput)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `prf_input` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub fn prf_input(&self) -> Vec<u8> {
        self.request.prf_input().as_ref().to_vec()
    }

    #[wasm_bindgen]
    pub fn request_options(
        &self,
        rp_id: &str,
    ) -> Result<BrowserCredentialRequestOptions, crate::NookRejection> {
        BrowserPasskeyClient::request_options(BrowserPasskeyRequestOptions {
            rp_id,
            credential_id: self.request.credential_id().as_ref(),
            prf_input: self.request.prf_input().as_ref(),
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
    fn access_wrappers_project_owned_bytes_and_metadata() -> anyhow::Result<()> {
        let setup = NookPasskeySetup::from(nook_core::DeviceKeyProtectionSetup::new(
            vec![1; 32].try_into()?,
            vec![4; 32].try_into()?,
        )?);
        assert_eq!(setup.user_handle(), vec![1; 32]);
        assert_eq!(setup.prf_input(), vec![4; 32]);

        let unlock = NookPasskeyUnlockOptions::from(PasskeyAssertionRequest::new(
            vec![9, 8].try_into()?,
            vec![7; 32].try_into()?,
        ));
        assert_eq!(unlock.credential_id(), vec![9, 8]);
        assert_eq!(unlock.prf_input(), vec![7; 32]);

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
