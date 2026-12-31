#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Concrete browser-extension session request contracts.

#![allow(dead_code)] // Serde reads the private wire fields during concrete decoding.

use super::keyring_membership::{
    ActivateKeyringPayload, BeginKeyringConnectionPayload, ConnectKeyringVaultPayload,
    JoinKeyringPayload, RefreshKeyringVaultsPayload,
};
use super::login_save::{
    DirectLoginSaveActionPayload, GrantedLoginSaveActionPayload, LoginSavePlanPayload,
    OriginPayload,
};
use super::personal_fill::{PersonalFillGrantPayload, PersonalRecordsGrantPayload};
use super::queue::{
    MessageDefaultQueueDisposition, PasskeyCeremonyQueueDisposition, QueueDisposition,
};
use super::vault_event_log::ExportVaultEventLogPayload;
use crate::ExtensionVaultEventPayload;
use crate::credential_fill::CredentialKind;
use nook_auth2::{DeviceKeyProtectionError, DevicePassphraseDisplay, StoreId};
use secrecy::SecretBox;
use serde::{Deserialize, Serialize};
use std::fmt::{Debug, Formatter, Result as FmtResult};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Tsify, Deserialize, Serialize)]
#[serde(try_from = "u32", into = "u32")]
#[tsify(type = "0 | 1")]
pub struct PasskeyDeviceModeWire(nook_authenticator_domain::PasskeyDeviceProtectionMode);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("device mode is not supported")]
pub struct UnsupportedPasskeyDeviceMode;

impl TryFrom<u32> for PasskeyDeviceModeWire {
    type Error = UnsupportedPasskeyDeviceMode;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: decodes the extension passkey setup mode from its 0 or 1 tag"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self(
                nook_authenticator_domain::PasskeyDeviceProtectionMode::Standard,
            )),
            1 => Ok(Self(
                nook_authenticator_domain::PasskeyDeviceProtectionMode::AntiHacker,
            )),
            _ => Err(UnsupportedPasskeyDeviceMode),
        }
    }
}

impl From<PasskeyDeviceModeWire> for u32 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the extension passkey setup mode as 0 or 1"
        )
    )]
    fn from(value: PasskeyDeviceModeWire) -> Self {
        match value.0 {
            nook_authenticator_domain::PasskeyDeviceProtectionMode::Standard => 0,
            nook_authenticator_domain::PasskeyDeviceProtectionMode::AntiHacker => 1,
        }
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionSessionRequestValidation {
    Accepted,
    Rejected,
}

#[derive(PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(transparent)]
pub struct SessionSecretText(String);

impl Debug for SessionSecretText {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("[REDACTED]")
    }
}

impl SessionSecretText {
    #[must_use]
    pub fn as_str(&self) -> &str {
        let Self(value) = self;
        value
    }
}

impl Zeroize for SessionSecretText {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

impl Drop for SessionSecretText {
    fn drop(&mut self) {
        self.zeroize();
    }
}

#[derive(PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(transparent)]
pub struct SessionSecretBytes(Vec<u8>);

impl Debug for SessionSecretBytes {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("[REDACTED]")
    }
}

impl Zeroize for SessionSecretBytes {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

impl Drop for SessionSecretBytes {
    fn drop(&mut self) {
        self.zeroize();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct ExtensionStorageProviderIdentity {
    id: String,
    #[serde(rename = "type")]
    provider_type: ExtensionStorageProviderType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum ExtensionStorageProviderType {
    Local,
    LocalFolder,
    Github,
    #[serde(rename = "oauth-file")]
    OAuthFile,
    S3,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExtensionEventLogRecord {
    pub event_id: String,
    pub event: ExtensionVaultEventPayload,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct EmptyPayload {
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct ClassifyGrantAuthorityPayload {
    stored_json: crate::PairingStorageJson,
    vault_store_id: StoreId,
    queue: MessageDefaultQueueDisposition,
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DevicePassphraseSetupPayload {
    queue: MessageDefaultQueueDisposition,
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct DevicePassphrasePayload {
    pin: SessionSecretText,
    queue: MessageDefaultQueueDisposition,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DevicePassphraseSetupResponse {
    ok: bool,
    words: SessionSecretText,
}

impl TryFrom<DevicePassphraseSetupResponse> for SessionSecretText {
    type Error = crate::ExtensionSessionOperationError;

    fn try_from(response: DevicePassphraseSetupResponse) -> Result<Self, Self::Error> {
        let SessionSecretText(words) = &response.words;
        (response.ok && !words.trim().is_empty())
            .then_some(response.words)
            .ok_or(Self::Error::Rejected)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DevicePassphraseDisplayError {
    #[error("Extension session rejected device passphrase setup.")]
    Rejected,
    #[error(transparent)]
    InvalidWords(DeviceKeyProtectionError),
}

impl TryFrom<DevicePassphraseSetupResponse> for DevicePassphraseDisplay {
    type Error = DevicePassphraseDisplayError;

    fn try_from(response: DevicePassphraseSetupResponse) -> Result<Self, Self::Error> {
        let mut accepted =
            SessionSecretText::try_from(response).map_err(|_| Self::Error::Rejected)?;
        // Transfer the accepted allocation directly to the zeroizing word validator.
        let SessionSecretText(words) = &mut accepted;
        Self::try_from(SecretBox::new(Box::new(std::mem::take(words))))
            .map_err(Self::Error::InvalidWords)
    }
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FinishPasskeySetupPayload {
    credential_id: SessionSecretBytes,
    user_handle: SessionSecretBytes,
    prf_input: SessionSecretBytes,
    prf_output: SessionSecretBytes,
    device_mode: PasskeyDeviceModeWire,
    passkey_label: String,
    queue: QueueDisposition,
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RecoverPasskeyPayload {
    credential_id: SessionSecretBytes,
    user_handle: SessionSecretBytes,
    prf_output: SessionSecretBytes,
    queue: QueueDisposition,
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UnlockPasskeyPayload {
    prf_output: SessionSecretBytes,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ImportVaultPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    providers: Vec<ExtensionStorageProviderIdentity>,
    event_log_records: Vec<ExtensionEventLogRecord>,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UpdateVaultPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    event_log_records: Vec<ExtensionEventLogRecord>,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct VaultSummaryPayload {
    vault_store_id: String,
    app_id: String,
    app_public_key: String,
    app_signing_public_key: String,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PasskeyLookupPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    rp_id: String,
    origin: String,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct OriginGrantPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    origin: String,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SecretGrantPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    origin: String,
    secret_id: String,
    queue: QueueDisposition,
}

/// Existing browser session grant wire fields, with one explicit value selection.
/// Camel-case grant keys preserve the established extension transport contract.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FocusedSecretGrantPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    origin: String,
    secret_id: String,
    #[tsify(type = "keyof typeof CredentialKind")]
    credential: CredentialKind,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QueryGrantPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    query: String,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SecretIdGrantPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    secret_id: String,
    queue: QueueDisposition,
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct OtpauthPayload {
    otpauth_uri: SessionSecretText,
    queue: QueueDisposition,
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct OtpauthGrantPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    otpauth_uri: SessionSecretText,
    origin: String,
    reviewed_issuer: String,
    reviewed_account: String,
    queue: QueueDisposition,
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BackupAttachPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    secret_id: String,
    codes: Vec<SessionSecretText>,
    #[tsify(type = "'replace' | 'merge'")]
    mode: nook_authenticator_domain::BackupCodeAttachMode,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LoginSaveActionPayload {
    origin: String,
    offer_id: String,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RequestPayload {
    request_id: String,
    queue: QueueDisposition,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DirectRequestPayload {
    request_id: String,
    queue: MessageDefaultQueueDisposition,
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PasskeyCeremonyPayload {
    vault_store_id: String,
    device_id: String,
    device_public_key: String,
    device_signing_public_key: String,
    request_id: String,
    request_json: SessionSecretText,
    queue: PasskeyCeremonyQueueDisposition,
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, tag = "type", content = "payload")]
pub enum ExtensionSessionRequest {
    #[serde(rename = "nook:extension-session-classify-grant-authority")]
    ClassifyGrantAuthority(ClassifyGrantAuthorityPayload),
    #[serde(rename = "nook:extension-session-reset")]
    Reset(EmptyPayload),
    #[serde(rename = "nook:extension-session-status")]
    Status(EmptyPayload),
    #[serde(rename = "nook:extension-session-begin-passkey-setup")]
    BeginPasskeySetup(EmptyPayload),
    #[serde(rename = "nook:extension-session-begin-word-pin-setup")]
    BeginDevicePassphraseSetup(DevicePassphraseSetupPayload),
    #[serde(rename = "nook:extension-session-cancel-word-pin-setup")]
    CancelDevicePassphraseSetup(DevicePassphraseSetupPayload),
    #[serde(rename = "nook:extension-session-finish-word-pin-setup")]
    FinishDevicePassphraseSetup(DevicePassphrasePayload),
    #[serde(rename = "nook:extension-session-unlock-word-pin")]
    UnlockDevicePassphrase(DevicePassphrasePayload),
    #[serde(rename = "nook:extension-session-finish-passkey-setup")]
    FinishPasskeySetup(FinishPasskeySetupPayload),
    #[serde(rename = "nook:extension-session-recover-passkey")]
    RecoverPasskey(RecoverPasskeyPayload),
    #[serde(rename = "nook:extension-session-unlock-options")]
    UnlockOptions(EmptyPayload),
    #[serde(rename = "nook:extension-session-unlock-passkey")]
    UnlockPasskey(UnlockPasskeyPayload),
    #[serde(rename = "nook:extension-session-import-vault")]
    ImportVault(ImportVaultPayload),
    #[serde(rename = "nook:extension-session-join-keyring")]
    JoinKeyring(JoinKeyringPayload),
    #[serde(rename = "nook:extension-session-connect-keyring-vault")]
    ConnectKeyringVault(ConnectKeyringVaultPayload),
    #[serde(rename = "nook:extension-session-refresh-keyring-vaults")]
    RefreshKeyringVaults(RefreshKeyringVaultsPayload),
    #[serde(rename = "nook:extension-session-begin-keyring-connection")]
    BeginKeyringConnection(BeginKeyringConnectionPayload),
    #[serde(rename = "nook:extension-session-cancel-keyring-connection")]
    CancelKeyringConnection(EmptyPayload),
    #[serde(rename = "nook:extension-session-activate-keyring")]
    ActivateKeyring(ActivateKeyringPayload),
    #[serde(rename = "nook:extension-session-update-vault")]
    UpdateVault(UpdateVaultPayload),
    ExportVaultEventLog(ExportVaultEventLogPayload),
    #[serde(rename = "nook:extension-session-vault-summary")]
    VaultSummary(VaultSummaryPayload),
    #[serde(rename = "nook:extension-session-list-passkeys")]
    ListPasskeys(PasskeyLookupPayload),
    #[serde(rename = "nook:extension-session-list-logins")]
    ListLogins(OriginGrantPayload),
    #[serde(rename = "nook:extension-session-list-site-secrets")]
    ListSiteSecrets(OriginGrantPayload),
    #[serde(rename = "nook:extension-session-reveal-login")]
    RevealLogin(SecretGrantPayload),
    #[serde(rename = "nook:extension-session-reveal-focused-login")]
    RevealFocusedLogin(FocusedSecretGrantPayload),
    #[serde(rename = "nook:extension-session-list-personal-records")]
    ListPersonalRecords(PersonalRecordsGrantPayload),
    #[serde(rename = "nook:extension-session-reveal-personal-fill")]
    RevealPersonalFill(PersonalFillGrantPayload),
    #[serde(rename = "nook:extension-session-list-authenticators")]
    ListAuthenticators(QueryGrantPayload),
    #[serde(rename = "nook:extension-session-authenticator-code")]
    AuthenticatorCode(SecretIdGrantPayload),
    #[serde(rename = "nook:extension-session-authenticator-enroll-preview")]
    AuthenticatorEnrollPreview(OtpauthPayload),
    #[serde(rename = "nook:extension-session-authenticator-enroll-code")]
    AuthenticatorEnrollCode(OtpauthPayload),
    #[serde(rename = "nook:extension-session-authenticator-enroll-confirm")]
    AuthenticatorEnrollConfirm(OtpauthGrantPayload),
    #[serde(rename = "nook:extension-session-authenticator-backup-attach")]
    AuthenticatorBackupAttach(BackupAttachPayload),
    #[serde(rename = "nook:extension-session-plan-login-save")]
    PlanLoginSave(LoginSavePlanPayload),
    #[serde(rename = "nook:extension-session-pending-login-save")]
    PendingLoginSave(OriginPayload),
    #[serde(rename = "nook:extension-session-commit-login-save")]
    CommitLoginSave(GrantedLoginSaveActionPayload),
    #[serde(rename = "nook:extension-session-dismiss-login-save")]
    DismissLoginSave(DirectLoginSaveActionPayload),
    #[serde(rename = "nook:extension-session-cancel-passkey")]
    CancelPasskey(DirectRequestPayload),
    #[serde(rename = "nook:extension-session-register-passkey")]
    RegisterPasskey(PasskeyCeremonyPayload),
    #[serde(rename = "nook:extension-session-assert-passkey")]
    AssertPasskey(PasskeyCeremonyPayload),
    #[serde(rename = "nook:extension-session-lock")]
    Lock(EmptyPayload),
}

/// A concrete session request decoded directly from the browser value.
///
/// The generated boundary exposes the exact request union rather than a generic
/// JavaScript value. Secret fields own their cleanup, including on decode
/// failure. Projection transfers ownership and the browser clears its transport
/// value after staging.
#[derive(Debug, Deserialize, Serialize, Tsify)]
#[serde(transparent)]
pub struct ExtensionSessionRequestWire(ExtensionSessionRequest);

impl ExtensionSessionRequestWire {
    #[must_use]
    pub fn decoded(self) -> ExtensionSessionRequest {
        self.0
    }
}

impl ExtensionSessionRequestValidation {
    #[must_use]
    pub fn validate_extension_session_request_json(
        serialized: &str,
    ) -> ExtensionSessionRequestValidation {
        if serde_json::from_str::<ExtensionSessionRequestWire>(serialized).is_ok() {
            ExtensionSessionRequestValidation::Accepted
        } else {
            ExtensionSessionRequestValidation::Rejected
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    struct ProviderTypeWire {
        tag: &'static str,
        provider_type: ExtensionStorageProviderType,
    }

    #[test]
    fn provider_identities_name_every_storage_provider_type() -> anyhow::Result<()> {
        for case in [
            ProviderTypeWire {
                tag: "local",
                provider_type: ExtensionStorageProviderType::Local,
            },
            ProviderTypeWire {
                tag: "local-folder",
                provider_type: ExtensionStorageProviderType::LocalFolder,
            },
            ProviderTypeWire {
                tag: "github",
                provider_type: ExtensionStorageProviderType::Github,
            },
            ProviderTypeWire {
                tag: "oauth-file",
                provider_type: ExtensionStorageProviderType::OAuthFile,
            },
            ProviderTypeWire {
                tag: "s3",
                provider_type: ExtensionStorageProviderType::S3,
            },
        ] {
            let wire = serde_json::json!({ "id": "provider", "type": case.tag });
            let identity: ExtensionStorageProviderIdentity = serde_json::from_value(wire.clone())?;
            assert_eq!(identity.provider_type, case.provider_type);
            assert_eq!(serde_json::to_value(&identity)?, wire);
        }
        assert!(
            serde_json::from_value::<ExtensionStorageProviderIdentity>(
                serde_json::json!({ "id": "provider", "type": "S3" })
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn focused_reveal_transport_preserves_one_typed_value_selection() -> anyhow::Result<()> {
        let request = ExtensionSessionRequest::RevealFocusedLogin(FocusedSecretGrantPayload {
            vault_store_id: "store_SMypl8K0w9a".to_owned(),
            device_id: "device".to_owned(),
            device_public_key: "public".to_owned(),
            device_signing_public_key: "signing".to_owned(),
            origin: "https://example.com".to_owned(),
            secret_id: "secret_SMypl8K0w9a".to_owned(),
            credential: CredentialKind::Username,
            queue: QueueDisposition::MessageDefault {},
        });
        let encoded = serde_json::to_string(&request)?;
        let decoded: ExtensionSessionRequest = serde_json::from_str(&encoded)?;
        assert_eq!(decoded, request);
        assert!(encoded.contains("nook:extension-session-reveal-focused-login"));
        assert!(
            ExtensionSessionRequest::DECL.contains("nook:extension-session-reveal-focused-login")
        );
        let unknown_selection = encoded.replace("Username", "Unavailable");
        assert!(serde_json::from_str::<ExtensionSessionRequest>(&unknown_selection).is_err());
        let missing_selection = encoded.replace(r#""credential":"Username","#, "");
        assert!(serde_json::from_str::<ExtensionSessionRequest>(&missing_selection).is_err());
        Ok(())
    }

    #[test]
    fn passkey_setup_transport_requires_and_preserves_user_label() -> anyhow::Result<()> {
        let payload = FinishPasskeySetupPayload {
            credential_id: SessionSecretBytes(vec![1]),
            user_handle: SessionSecretBytes(vec![2]),
            prf_input: SessionSecretBytes(vec![3]),
            prf_output: SessionSecretBytes(vec![4]),
            device_mode: PasskeyDeviceModeWire::try_from(1)?,
            passkey_label: "  Extension 🔑  ".to_owned(),
            queue: QueueDisposition::MessageDefault {},
        };
        let serialized = serde_json::to_string(&payload)?;
        let decoded: FinishPasskeySetupPayload = serde_json::from_str(&serialized)?;
        assert_eq!(decoded, payload);
        assert_eq!(decoded.passkey_label, "  Extension 🔑  ");
        let missing_label = serialized.replace(r#""passkeyLabel":"  Extension 🔑  ","#, "");
        assert!(serde_json::from_str::<FinishPasskeySetupPayload>(&missing_label).is_err());
        let unknown_field =
            serialized.replace(r#""queue":"#, r#""unknownLabel":"unexpected","queue":"#);
        assert!(serde_json::from_str::<FinishPasskeySetupPayload>(&unknown_field).is_err());
        Ok(())
    }

    #[test]
    fn session_rejects_retired_requests() {
        for request in [
            r#"{"type":"nook:extension-session-migrate-auth-providers","payload":{"queue":{"kind":"message-default"}}}"#,
            r#"{"type":"nook:extension-session-create-pin","payload":{"pin":"123456","queue":{"kind":"message-default"}}}"#,
            r#"{"type":"nook:extension-session-unlock-pin","payload":{"pin":"123456","queue":{"kind":"message-default"}}}"#,
        ] {
            assert_eq!(
                ExtensionSessionRequestValidation::validate_extension_session_request_json(request),
                ExtensionSessionRequestValidation::Rejected
            );
        }
        assert!(!ExtensionSessionRequest::DECL.contains("nook:extension-session-create-pin"));
        assert!(!ExtensionSessionRequest::DECL.contains("nook:extension-session-unlock-pin"));
    }

    #[test]
    fn device_passphrase_setup_and_unlock_keep_secrets_in_explicit_messages() -> anyhow::Result<()>
    {
        for request in [
            ExtensionSessionRequest::BeginDevicePassphraseSetup(DevicePassphraseSetupPayload {
                queue: MessageDefaultQueueDisposition::MessageDefault {},
            }),
            ExtensionSessionRequest::CancelDevicePassphraseSetup(DevicePassphraseSetupPayload {
                queue: MessageDefaultQueueDisposition::MessageDefault {},
            }),
        ] {
            let serialized = serde_json::to_string(&request)?;
            let wire: ExtensionSessionRequestWire = serde_json::from_str(&serialized)?;
            assert_eq!(wire.decoded(), request);
            let injected = serialized.replace(r#""queue":"#, r#""pin":"injected","queue":"#);
            assert!(serde_json::from_str::<ExtensionSessionRequestWire>(&injected).is_err());
        }
        for operation in ["finish-word-pin-setup", "unlock-word-pin"] {
            let serialized = format!(
                r#"{{"type":"nook:extension-session-{operation}","payload":{{"pin":"one two three four five","queue":{{"kind":"message-default"}}}}}}"#
            );
            let wire: ExtensionSessionRequestWire = serde_json::from_str(&serialized)?;
            assert!(!format!("{wire:?}").contains("one two"));
            let (ExtensionSessionRequest::FinishDevicePassphraseSetup(payload)
            | ExtensionSessionRequest::UnlockDevicePassphrase(payload)) = wire.decoded()
            else {
                anyhow::bail!("unexpected PIN operation");
            };
            assert_eq!(payload.pin.as_str(), "one two three four five");
        }
        let response: DevicePassphraseSetupResponse =
            serde_json::from_str(r#"{"ok":true,"words":"one two three four five"}"#)?;
        assert!(!format!("{response:?}").contains("one two"));
        assert!(SessionSecretText::try_from(response).is_ok());
        let malformed: DevicePassphraseSetupResponse =
            serde_json::from_str(r#"{"ok":true,"words":"1"}"#)?;
        assert!(matches!(
            DevicePassphraseDisplay::try_from(malformed),
            Err(DevicePassphraseDisplayError::InvalidWords(
                DeviceKeyProtectionError::Decrypt
            ))
        ));
        for invalid in [
            r#"{"ok":false,"words":"one two three four five"}"#,
            r#"{"ok":true,"words":" "}"#,
        ] {
            let rejected: DevicePassphraseSetupResponse = serde_json::from_str(invalid)?;
            assert!(matches!(
                DevicePassphraseDisplay::try_from(rejected),
                Err(DevicePassphraseDisplayError::Rejected)
            ));
        }
        assert!(serde_json::from_str::<DevicePassphraseSetupResponse>(r#"{"ok":true}"#).is_err());
        Ok(())
    }

    #[test]
    fn passkey_unlock_moves_and_clears_redacted_prf_bytes() -> anyhow::Result<()> {
        let wire: ExtensionSessionRequestWire = serde_json::from_str(
            r#"{"type":"nook:extension-session-unlock-passkey","payload":{"prfOutput":[191,242,238],"queue":{"kind":"message-default"}}}"#,
        )?;
        let ExtensionSessionRequest::UnlockPasskey(original) = &wire.0 else {
            anyhow::bail!("missing passkey unlock");
        };
        let allocation = original.prf_output.0.as_ptr();
        let rendering = format!("{wire:?}");
        assert!(rendering.contains("[REDACTED]"));
        assert!(!rendering.contains("191"));
        let mut decoded = wire.decoded();
        let ExtensionSessionRequest::UnlockPasskey(payload) = &mut decoded else {
            anyhow::bail!("decoded request must preserve its concrete variant");
        };
        assert_eq!(payload.prf_output.0.as_ptr(), allocation);
        assert_eq!(
            serde_json::to_string(&payload.prf_output)?
                .as_str()
                .cmp("[191,242,238]"),
            Ordering::Equal
        );
        payload.prf_output.zeroize();
        assert!(payload.prf_output.0.is_empty());
        Ok(())
    }

    #[test]
    fn grant_authority_request_rejects_caller_supplied_active_scope() -> anyhow::Result<()> {
        let request = r#"{"type":"nook:extension-session-classify-grant-authority","payload":{"stored_json":"{}","vault_store_id":"store_abcdefghijk","queue":{"kind":"message-default"}}}"#;
        assert!(
            ExtensionSessionRequest::DECL
                .contains("nook:extension-session-classify-grant-authority")
        );
        let decoded: ExtensionSessionRequestWire = serde_json::from_str(request)?;
        assert!(matches!(
            &decoded.0,
            ExtensionSessionRequest::ClassifyGrantAuthority(_)
        ));
        let forged = request.replace(
            r#""stored_json":"{}""#,
            r#""stored_json":"{}","active_vault":{"kind":"NoActiveVault"}"#,
        );
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(&forged),
            ExtensionSessionRequestValidation::Rejected
        );
        let malformed = request.replace(r#""stored_json":"{}""#, r#""stored_json":42"#);
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(&malformed),
            ExtensionSessionRequestValidation::Rejected
        );
        Ok(())
    }

    #[test]
    fn validates_concrete_provider_and_event_log_elements() -> anyhow::Result<()> {
        let valid_event = serde_json::json!({
            "schema_version": 3,
            "store_id": "store_testtoken11",
            "actor_id": format!("key_{}", "0".repeat(64)),
            "actor_signing_public_key": "0".repeat(64),
            "parents": [],
            "created_at": "2026-08-10T00:00:00Z",
            "key_epoch": "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo",
            "operations": [{ "type": "vault-cleared" }],
            "signature": format!("ed25519:{}", "0".repeat(128)),
        });
        let valid_request = serde_json::json!({
            "type": "nook:extension-session-import-vault",
            "payload": {
                "vaultStoreId": "vault",
                "deviceId": "device",
                "devicePublicKey": "public",
                "deviceSigningPublicKey": "signing",
                "providers": [{ "id": "provider", "type": "github" }],
                "eventLogRecords": [{
                    "eventId": "event",
                    "event": valid_event,
                }],
                "queue": { "kind": "message-default" },
            },
        });
        let valid = valid_request.to_string();
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(&valid),
            ExtensionSessionRequestValidation::Accepted
        );

        let mut with_pin = valid_request;
        let Some(payload) = with_pin
            .get_mut("payload")
            .and_then(serde_json::Value::as_object_mut)
        else {
            anyhow::bail!("expected an object payload");
        };
        payload.insert("pin".to_owned(), "123456".into());
        assert!(serde_json::from_value::<ExtensionSessionRequestWire>(with_pin).is_err());

        let malformed_provider = valid.replace(
            r#"{"id":"provider","type":"github"}"#,
            r#"{"githubPat":"secret"}"#,
        );
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &malformed_provider
            ),
            ExtensionSessionRequestValidation::Rejected
        );

        let valid_signature = format!(r#""signature":"ed25519:{}""#, "0".repeat(128));
        let malformed_event = valid.replace(&valid_signature, r#""signature":1"#);
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &malformed_event
            ),
            ExtensionSessionRequestValidation::Rejected
        );
        Ok(())
    }

    #[test]
    fn validates_passkey_bytes_and_queue_metadata() {
        let valid = r#"{"type":"nook:extension-session-finish-passkey-setup","payload":{"credentialId":[1],"userHandle":[2],"prfInput":[3],"prfOutput":[4],"deviceMode":1,"passkeyLabel":"Extension","queue":{"kind":"deadline","expiresAt":42,"priority":"interactive"}}}"#;
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(valid),
            ExtensionSessionRequestValidation::Accepted
        );
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &valid.replace("[4]", "[256]")
            ),
            ExtensionSessionRequestValidation::Rejected
        );
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &valid.replace("interactive", "background")
            ),
            ExtensionSessionRequestValidation::Rejected
        );
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &valid.replace(r#""expiresAt":42"#, r#""expiresAt":null"#,),
            ),
            ExtensionSessionRequestValidation::Rejected
        );
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &valid.replace(r#""priority":"interactive""#, r#""priority":null"#),
            ),
            ExtensionSessionRequestValidation::Rejected
        );
        let ceremony = r#"{"type":"nook:extension-session-register-passkey","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","requestId":"request","requestJson":"{}","queue":{"kind":"deadline","expiresAt":42,"priority":"interactive"}}}"#;
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(ceremony),
            ExtensionSessionRequestValidation::Accepted
        );
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &ceremony.replace("interactive", "probe")
            ),
            ExtensionSessionRequestValidation::Rejected
        );
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &ceremony.replace(
                    r#"{"kind":"deadline","expiresAt":42,"priority":"interactive"}"#,
                    r#"{"kind":"message-default"}"#,
                )
            ),
            ExtensionSessionRequestValidation::Rejected
        );
    }

    #[test]
    fn validates_each_session_request_family() {
        let cases = [
            (
                "recovery",
                r#"{"type":"nook:extension-session-recover-passkey","payload":{"credentialId":[1],"userHandle":[2],"prfOutput":[3],"queue":{"kind":"message-default"}}}"#,
                r#""prfOutput":[3],"#,
            ),
            (
                "passkey unlock",
                r#"{"type":"nook:extension-session-unlock-passkey","payload":{"prfOutput":[3],"queue":{"kind":"message-default"}}}"#,
                r#""prfOutput":[3],"#,
            ),
            (
                "passkey lookup",
                r#"{"type":"nook:extension-session-list-passkeys","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","rpId":"example.com","origin":"https://example.com","queue":{"kind":"message-default"}}}"#,
                r#""rpId":"example.com","#,
            ),
            (
                "origin grant",
                r#"{"type":"nook:extension-session-list-logins","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","origin":"https://example.com","queue":{"kind":"message-default"}}}"#,
                r#""origin":"https://example.com","#,
            ),
            (
                "site secrets",
                r#"{"type":"nook:extension-session-list-site-secrets","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","origin":"https://example.com","queue":{"kind":"message-default"}}}"#,
                r#""origin":"https://example.com","#,
            ),
            (
                "secret grant",
                r#"{"type":"nook:extension-session-reveal-login","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","origin":"https://example.com","secretId":"secret","queue":{"kind":"message-default"}}}"#,
                r#""secretId":"secret","#,
            ),
            (
                "query grant",
                r#"{"type":"nook:extension-session-list-authenticators","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","query":"example","queue":{"kind":"message-default"}}}"#,
                r#""query":"example","#,
            ),
            (
                "secret-id grant",
                r#"{"type":"nook:extension-session-authenticator-code","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","secretId":"secret","queue":{"kind":"message-default"}}}"#,
                r#""secretId":"secret","#,
            ),
            (
                "OTP preview",
                r#"{"type":"nook:extension-session-authenticator-enroll-preview","payload":{"otpauthUri":"otpauth://totp/example","queue":{"kind":"message-default"}}}"#,
                r#""otpauthUri":"otpauth://totp/example","#,
            ),
            (
                "OTP confirm",
                r#"{"type":"nook:extension-session-authenticator-enroll-confirm","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","otpauthUri":"otpauth://totp/example","origin":"https://example.com","reviewedIssuer":"Example","reviewedAccount":"","queue":{"kind":"message-default"}}}"#,
                r#""otpauthUri":"otpauth://totp/example","#,
            ),
            (
                "backup attach",
                r#"{"type":"nook:extension-session-authenticator-backup-attach","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","secretId":"secret","codes":["backup"],"mode":"replace","queue":{"kind":"message-default"}}}"#,
                r#""codes":["backup"],"#,
            ),
            (
                "assert ceremony",
                r#"{"type":"nook:extension-session-assert-passkey","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","requestId":"request","requestJson":"{}","queue":{"kind":"deadline","expiresAt":42,"priority":"interactive"}}}"#,
                r#""requestJson":"{}","#,
            ),
        ];

        for (family, valid, required_field) in cases {
            assert_eq!(
                ExtensionSessionRequestValidation::validate_extension_session_request_json(valid),
                ExtensionSessionRequestValidation::Accepted,
                "{family} request should be accepted"
            );
            assert_eq!(
                ExtensionSessionRequestValidation::validate_extension_session_request_json(
                    &valid.replace(required_field, "")
                ),
                ExtensionSessionRequestValidation::Rejected,
                "{family} request should require its domain fields"
            );
        }
    }

    #[test]
    fn vault_summary_requires_its_vault_grant() {
        let valid = r#"{"type":"nook:extension-session-vault-summary","payload":{"vaultStoreId":"vault","appId":"app","appPublicKey":"public","appSigningPublicKey":"signing","queue":{"kind":"message-default"}}}"#;
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(valid),
            ExtensionSessionRequestValidation::Accepted
        );
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &valid.replace(r#""vaultStoreId":"vault","#, "")
            ),
            ExtensionSessionRequestValidation::Rejected
        );
    }

    #[test]
    fn rejects_open_ended_session_domain_values() {
        let passkey_setup = r#"{"type":"nook:extension-session-finish-passkey-setup","payload":{"credentialId":[1],"userHandle":[2],"prfInput":[3],"prfOutput":[4],"deviceMode":1,"passkeyLabel":"Extension","queue":{"kind":"deadline","expiresAt":42,"priority":"interactive"}}}"#;
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &passkey_setup.replace(r#""deviceMode":1"#, r#""deviceMode":2"#),
            ),
            ExtensionSessionRequestValidation::Rejected
        );
        let backup_attach = r#"{"type":"nook:extension-session-authenticator-backup-attach","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","secretId":"secret","codes":["backup"],"mode":"replace","queue":{"kind":"message-default"}}}"#;
        assert_eq!(
            ExtensionSessionRequestValidation::validate_extension_session_request_json(
                &backup_attach.replace(r#""mode":"replace""#, r#""mode":"append""#),
            ),
            ExtensionSessionRequestValidation::Rejected
        );
    }

    #[test]
    fn every_session_request_rejects_fields_outside_its_variant() {
        for request in [
            r#"{"type":"nook:extension-session-plan-login-save","payload":{"vaultStoreId":"vault","deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing","origin":"https://example.com","username":"alice","password":"password","otpauthUri":"otpauth://totp/foreign","queue":{"kind":"message-default"}}}"#,
            r#"{"type":"nook:extension-session-status","payload":{"queue":{"kind":"message-default"},"requestJson":"{}"}}"#,
            r#"{"type":"nook:extension-session-status","payload":{"queue":{"kind":"message-default"}},"codes":["foreign"]}"#,
        ] {
            assert_eq!(
                ExtensionSessionRequestValidation::validate_extension_session_request_json(request),
                ExtensionSessionRequestValidation::Rejected
            );
        }
    }

    #[test]
    fn direct_session_requests_reject_deadline_queue_semantics() {
        for request in [
            r#"{"type":"nook:extension-session-dismiss-login-save","payload":{"origin":"https://example.com","offerId":"offer","queue":{"kind":"deadline","expiresAt":42,"priority":"interactive"}}}"#,
            r#"{"type":"nook:extension-session-cancel-passkey","payload":{"requestId":"request","queue":{"kind":"deadline","expiresAt":42,"priority":"interactive"}}}"#,
        ] {
            assert_eq!(
                ExtensionSessionRequestValidation::validate_extension_session_request_json(request),
                ExtensionSessionRequestValidation::Rejected
            );
        }
    }
}
