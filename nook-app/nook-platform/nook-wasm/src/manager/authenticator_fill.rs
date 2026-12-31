//! Authenticator metadata and one-time-code generation for the unlocked extension session.

use super::NookVaultManager;
use crate::NookError;
use crate::types::{NookAuthenticatorAccount, NookTotpCode};
use gloo_timers::future;
use nook_core::{SecretId, SecretType, SecretValue, TotpDelivery};
use std::time::Duration;
use wasm_bindgen::prelude::wasm_bindgen;

enum AuthenticatorFill {
    Ready(NookTotpCode),
    Wait(Duration),
}

impl NookVaultManager {
    fn list_authenticator_accounts(
        &self,
        query: &str,
    ) -> Result<Vec<NookAuthenticatorAccount>, NookError> {
        let crypto = self.vault.crypto.get()?;
        let mut accounts = Vec::new();
        for (id, (secret_type, _)) in &self.vault.meta.secrets {
            if *secret_type != SecretType::Authenticator {
                continue;
            }
            let mut record =
                nook_core::VaultSecretSession::new(&self.vault.meta.secrets, crypto).decrypt(id)?;
            if record.matches_search(query)
                && let SecretValue::Authenticator(authenticator) = &record.data
            {
                accounts.push(NookAuthenticatorAccount::from_authenticator(
                    id,
                    authenticator,
                ));
            }
            record.zeroize_plaintext();
        }
        Ok(accounts)
    }

    fn authenticator_code_for_fill(
        &self,
        secret_id: &str,
        since_epoch: Duration,
    ) -> Result<AuthenticatorFill, NookError> {
        let id = SecretId::parse(secret_id)?;
        let crypto = self.vault.crypto.get()?;
        let mut record =
            nook_core::VaultSecretSession::new(&self.vault.meta.secrets, crypto).decrypt(&id)?;
        let result = match &record.data {
            SecretValue::Authenticator(authenticator) => {
                match authenticator.period.autofill_delivery(since_epoch) {
                    TotpDelivery::Ready => {
                        let seconds = since_epoch.as_secs();
                        authenticator
                            .current_code(seconds.into())
                            .map(|code| {
                                AuthenticatorFill::Ready(NookTotpCode::from_core(code, seconds))
                            })
                            .map_err(NookError::from)
                    }
                    TotpDelivery::Wait(delay) => Ok(AuthenticatorFill::Wait(delay)),
                }
            }
            _ => Err(NookError::Precondition(
                nook_core::EnginePrecondition::AuthenticatorExpected,
            )),
        };
        record.zeroize_plaintext();
        result
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_tests {
    use super::*;
    use crate::manager::VaultCryptoState;
    use nook_core::{AuthenticatorSecret, StoredRecordPayload, VaultCrypto};
    use wasm_bindgen_test::*;

    fn insert_secret(
        manager: &mut NookVaultManager,
        crypto: &nook_core::VaultCrypto,
        id: &str,
        value: nook_core::SecretValue,
    ) -> anyhow::Result<()> {
        let secret_type = match &value {
            SecretValue::Authenticator(_) => SecretType::Authenticator,
            SecretValue::SecureNote(_) => SecretType::SecureNote,
            _ => anyhow::bail!("unsupported test secret"),
        };
        let yaml = value.to_yaml()?;
        let ciphertext = crypto.encrypt_value(yaml.as_str())?;
        manager.vault.meta.secrets.insert(
            SecretId::parse(id)?,
            (
                secret_type,
                StoredRecordPayload::from_age_armored(ciphertext),
            ),
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn authenticator_listing_filters_by_type_and_non_secret_metadata() -> anyhow::Result<()> {
        let keys = nook_core::VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let mut manager = NookVaultManager::new();
        insert_secret(
            &mut manager,
            &crypto,
            "secret_alpha_auth1",
            SecretValue::Authenticator(AuthenticatorSecret::from_otpauth_uri(
                "otpauth://totp/Alpha:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Alpha",
            )?),
        )?;
        insert_secret(
            &mut manager,
            &crypto,
            "secret_beta_auth01",
            SecretValue::Authenticator(AuthenticatorSecret::from_otpauth_uri(
                "otpauth://totp/Beta:bob@example.com?secret=KRSXG5DSNFXGOIDB&issuer=Beta",
            )?),
        )?;
        insert_secret(
            &mut manager,
            &crypto,
            "secret_alpha_note1",
            SecretValue::SecureNote(nook_core::SecureNoteSecret {
                title: "Alpha recovery".to_owned(),
                note: "not an authenticator".to_owned(),
            }),
        )?;
        manager.vault.crypto = VaultCryptoState::unlock(keys)?;

        let all = manager.list_authenticator_accounts("")?;
        assert_eq!(all.len(), 2);

        let matching = manager.list_authenticator_accounts("ALICE@EXAMPLE.COM")?;
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].issuer(), "Alpha");
        assert_eq!(matching[0].account(), "alice@example.com");
        assert!(manager.list_authenticator_accounts("recovery")?.is_empty());
        assert!(
            manager
                .list_authenticator_accounts("JBSWY3DPEHPK3PXP")?
                .is_empty()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn authenticator_code_reveals_totp_and_rejects_other_secret_types() -> anyhow::Result<()> {
        let keys = nook_core::VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let mut manager = NookVaultManager::new();
        insert_secret(
            &mut manager,
            &crypto,
            "secret_SMypl8K0w9a",
            SecretValue::Authenticator(AuthenticatorSecret::from_otpauth_uri(
                "otpauth://totp/Alpha:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Alpha",
            )?),
        )?;
        insert_secret(
            &mut manager,
            &crypto,
            "secret_SMypl8K0w9b",
            SecretValue::SecureNote(nook_core::SecureNoteSecret {
                title: "note".to_owned(),
                note: "not a totp".to_owned(),
            }),
        )?;
        manager.vault.crypto = VaultCryptoState::unlock(keys)?;

        let AuthenticatorFill::Ready(code) = manager.authenticator_code_for_fill(
            "secret_SMypl8K0w9a",
            Duration::from_secs(1_700_000_000),
        )?
        else {
            anyhow::bail!("expected a code");
        };
        assert!(matches!(
            manager.authenticator_code_for_fill("secret_SMypl8K0w9a", Duration::from_millis(29_994))?,
            AuthenticatorFill::Wait(delay) if delay == Duration::from_millis(6)
        ));
        assert_eq!(code.code().len(), 6);
        assert!(code.expires_at_unix_seconds() > 1_700_000_000.0);
        assert!(
            manager
                .authenticator_code_for_fill(
                    "secret_SMypl8K0w9b",
                    Duration::from_secs(1_700_000_000)
                )
                .is_err()
        );
        assert!(
            manager
                .authenticator_code_for_fill(
                    "secret_SMypl8K0w9c",
                    Duration::from_secs(1_700_000_000)
                )
                .is_err()
        );
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen]
    pub async fn list_authenticator_accounts_js(
        &mut self,
        query: &str,
    ) -> Result<Vec<NookAuthenticatorAccount>, crate::NookRejection> {
        self.ensure_passkey_extension_capability()?;
        self.ensure_vault_crypto_from_cache().await?;
        self.list_authenticator_accounts(query).map_err(Into::into)
    }

    #[wasm_bindgen]
    pub async fn current_authenticator_code_for_fill(
        &mut self,
        secret_id: &str,
    ) -> Result<NookTotpCode, crate::NookRejection> {
        self.ensure_passkey_extension_capability()?;
        self.ensure_vault_crypto_from_cache().await?;
        loop {
            let since_epoch = Duration::try_from_secs_f64(js_sys::Date::now() / 1000.0)
                .map_err(|_| NookError::invariant("Invalid system time."))?;
            match self.authenticator_code_for_fill(secret_id, since_epoch)? {
                AuthenticatorFill::Ready(code) => return Ok(code),
                AuthenticatorFill::Wait(delay) => future::sleep(delay).await,
            }
        }
    }
}
