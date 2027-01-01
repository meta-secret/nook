//! Consented authenticator enrollment writes for the unlocked extension session.

use super::NookVaultManager;
use super::secrets::SecretReplacementInput;
use crate::{NookError, TypedOutput};
use nook_core::{
    AuthenticatorEnrollmentSave, AuthenticatorSecret, BackupCodeAttachMode,
    NookReviewedAuthenticatorLabels, SecretId, SecretPayloadYaml, SecretType, SecretValue,
    ValidationError,
};
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

/// Proof that reviewed authenticator recovery codes were persisted exactly.
/// A receipt is issued only after both checks and the durable append succeed.
#[wasm_bindgen]
pub struct NookAuthenticatorBackupAttachResult {
    secret_id: SecretId,
}

#[wasm_bindgen]
impl NookAuthenticatorBackupAttachResult {
    #[wasm_bindgen(getter, js_name = secretId)]
    pub fn secret_id(&self) -> Result<tsify::Ts<SecretId>, crate::NookRejection> {
        Ok(self.secret_id.encode()?)
    }

    #[wasm_bindgen(getter, js_name = backupCodesVerified)]
    pub fn backup_codes_verified(&self) -> bool {
        self.reviewed_input_persisted()
    }

    /// JavaScript requires both flags. Only a verified, durable append
    /// issues this receipt with the replacement secret's ID.
    #[wasm_bindgen(getter)]
    pub fn reviewed_input_persisted(&self) -> bool {
        matches!(self, Self { secret_id: _ })
    }
}

impl NookVaultManager {
    async fn persist_authenticator_yaml(
        &mut self,
        id: String,
        yaml: nook_core::SecretPayloadYaml,
    ) -> Result<String, NookError> {
        self.add_secret_inner(super::secrets::SecretAdditionInput {
            id: id.clone().into(),
            secret_type: SecretType::Authenticator,
            data: yaml,
        })
        .await?;
        Ok(id)
    }

    async fn attach_authenticator_backup_codes_inner(
        &mut self,
        secret_id: &str,
        codes: Zeroizing<Vec<String>>,
        mode: &str,
    ) -> Result<NookAuthenticatorBackupAttachResult, NookError> {
        let mode = BackupCodeAttachMode::try_from(mode)
            .map_err(|_| NookError::from(ValidationError::AuthenticatorBackupCodesInvalid))?;
        let review = nook_core::ReviewedBackupAttachment::try_from(nook_core::BackupCodeReview {
            codes: nook_core::BackupCodeInput::from(codes.as_slice()),
            mode,
        })
        .map_err(NookError::from)?;
        drop(codes);
        let id = SecretId::parse(secret_id).map_err(NookError::from)?;
        let crypto = self.vault.crypto.get()?;
        let selected = (nook_core::ReplacementProjection {
            live: &self.vault.meta,
            crypto,
        })
        .select_authenticator(id)
        .map_err(NookError::from)?;
        let nook_core::BackupSourceSelection::Authenticator(selected) = selected else {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::AuthenticatorExpected,
            ));
        };
        let payload = review.attach(selected).map_err(NookError::from)?;
        let new_id = SecretId::generate().map_err(NookError::from)?;
        self.replace_secret_with_projection_verification(SecretReplacementInput {
            new_id: new_id.clone().into(),
            content: nook_core::SecretReplacementContent::ReviewedAuthenticator(payload),
        })
        .await?;
        Ok(NookAuthenticatorBackupAttachResult { secret_id: new_id })
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod wasm_tests {
    use super::*;
    use crate::TypedInput;
    use nook_core::{AuthenticatorSecret, VaultApplication};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn reviewed_backup_attach_rejects_invalid_input_and_commits_verified_projection()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.application = VaultApplication::Extension;
        manager
            .delete_local_browser_data()
            .await
            .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(|error| anyhow::anyhow!("protect extension identity: {error:?}"))?;
        let identity = manager.device_identity()?;
        manager.initialize_genesis_vault(&identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;

        let authenticator = AuthenticatorSecret::try_from(
            "otpauth://totp/Nook:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Nook",
        )?;
        let authenticator_yaml =
            SecretPayloadYaml::try_from(&SecretValue::Authenticator(authenticator))?;
        let original_id = nook_core::SecretId::generate()?.to_string();
        manager
            .persist_authenticator_yaml(original_id.clone(), authenticator_yaml)
            .await
            .map_err(|error| anyhow::anyhow!("persist authenticator fixture: {error:?}"))?;
        let event_count_before_rejection = manager.export_event_log_records().await?.len();

        let invalid_codes = vec!["x".repeat(nook_core::MAX_AUTHENTICATOR_BACKUP_CODE_LEN + 1)];
        assert!(
            manager
                .attach_authenticator_backup_codes_inner(
                    original_id.as_str(),
                    invalid_codes.into(),
                    "replace",
                )
                .await
                .is_err()
        );
        assert_eq!(
            manager.export_event_log_records().await?.len(),
            event_count_before_rejection
        );
        assert!(
            manager
                .vault
                .meta
                .secrets
                .contains_key(&SecretId::parse(&original_id)?)
        );

        let reviewed_codes = vec!["  alpha-code  ".to_owned(), "beta-code".to_owned()];
        let proof = manager
            .attach_authenticator_backup_codes_inner(
                original_id.as_str(),
                reviewed_codes.into(),
                "replace",
            )
            .await
            .map_err(|error| anyhow::anyhow!("attach reviewed codes: {error:?}"))?;
        assert!(proof.backup_codes_verified());
        assert!(proof.reviewed_input_persisted());
        assert_eq!(
            manager.export_event_log_records().await?.len(),
            event_count_before_rejection + 1
        );

        let encoded_id = proof
            .secret_id()
            .map_err(|error| anyhow::anyhow!("encode receipt ID: {error:?}"))?;
        assert!(encoded_id.js_value().is_string());
        let replacement_id = encoded_id.decode()?;
        assert_eq!(replacement_id, proof.secret_id);
        assert!(
            !manager
                .vault
                .meta
                .secrets
                .contains_key(&SecretId::parse(&original_id)?)
        );
        let crypto = manager.vault.crypto.get()?;
        let mut projected = nook_core::VaultSecretSession::new(&manager.vault.meta.secrets, crypto)
            .decrypt(&replacement_id)?;
        let persisted_codes = match &projected.data {
            SecretValue::Authenticator(authenticator) => authenticator.backup_codes.clone(),
            _ => anyhow::bail!("replacement projection is not an authenticator"),
        };
        projected.zeroize_plaintext();
        assert_eq!(persisted_codes, ["alpha-code", "beta-code"]);
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Create an authenticator from a consented `otpauth://totp/...` URI with
    /// the service and account labels the user reviewed in the preview.
    #[wasm_bindgen]
    pub async fn add_authenticator_from_otpauth_js(
        &mut self,
        uri: &str,
        page_origin: &str,
        reviewed_issuer: &str,
        reviewed_account: &str,
    ) -> Result<String, crate::NookRejection> {
        self.ensure_passkey_extension_capability()?;
        self.ensure_vault_crypto_from_cache().await?;
        let authenticator = AuthenticatorSecret::try_from(AuthenticatorEnrollmentSave {
            otpauth_uri: uri,
            page_origin,
            labels: NookReviewedAuthenticatorLabels {
                reviewed_issuer: reviewed_issuer.to_owned(),
                reviewed_account: reviewed_account.to_owned(),
            },
        })
        .map_err(NookError::from)?;
        let yaml = SecretPayloadYaml::try_from(&SecretValue::Authenticator(authenticator))
            .map_err(NookError::from)?;
        let id = nook_core::SecretId::generate()
            .map_err(NookError::from)?
            .to_string();
        self.persist_authenticator_yaml(id, yaml)
            .await
            .map_err(Into::into)
    }

    /// Attach reviewed recovery codes to an authenticator via replace/merge.
    #[wasm_bindgen]
    pub async fn attach_authenticator_backup_codes_js(
        &mut self,
        secret_id: &str,
        codes: Vec<String>,
        mode: &str,
    ) -> Result<NookAuthenticatorBackupAttachResult, crate::NookRejection> {
        let codes = Zeroizing::new(codes);
        self.ensure_passkey_extension_capability()?;
        self.ensure_vault_crypto_from_cache().await?;
        self.attach_authenticator_backup_codes_inner(secret_id, codes, mode)
            .await
            .map_err(Into::into)
    }
}
