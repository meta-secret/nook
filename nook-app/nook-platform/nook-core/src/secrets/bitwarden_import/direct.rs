//! Local unlock of personal, field-encrypted Bitwarden login items.
use super::encryption::BitwardenKdf;
use crate::{SecretImportSourceRecordCount, SecretImportUnsupportedRecordCount, SecretValue};
use serde::{Deserialize, de::IgnoredAny};
use thiserror::Error;

mod cipher;
use cipher::{CipherBatch, CipherDisposition};

const MAX_SYNC_BYTES: usize = 32 * 1024 * 1024;
const MAX_PRELOGIN_BYTES: usize = 16 * 1024;

/// Provider payloads stay borrowed and are never persisted.
pub struct BitwardenVaultSync<'a> {
    pub email: &'a str,
    pub client_id: &'a str,
    pub master_password: &'a str,
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: borrows the provider KDF response bytes"
        )
    )]
    pub prelogin_json: &'a [u8],
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: borrows the encrypted provider sync response bytes"
        )
    )]
    pub sync_json: &'a [u8],
}

/// Counts are disjoint. Items already decrypted are wiped on any later failure.
pub struct BitwardenDirectImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: SecretImportSourceRecordCount,
    pub skipped_unsupported: SecretImportUnsupportedRecordCount,
    pub skipped_organization: SecretImportUnsupportedRecordCount,
    pub skipped_deleted: SecretImportUnsupportedRecordCount,
}

impl Drop for BitwardenDirectImportPlan {
    fn drop(&mut self) {
        for secret in &mut self.items {
            secret.zeroize_plaintext();
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum BitwardenDirectImportError {
    #[error("The Bitwarden response is invalid or exceeds import limits.")]
    InvalidResponse,
    #[error("The Bitwarden vault does not belong to the selected account.")]
    AccountMismatch,
    #[error("This Bitwarden vault uses unsupported unlock settings.")]
    UnsupportedUnlock,
    #[error(
        "The Bitwarden master password is incorrect or the encrypted data failed verification."
    )]
    DecryptionFailed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sync {
    profile: Profile,
    ciphers: CipherBatch,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    id: String,
    email: String,
    key: Option<String>,
    #[serde(default)]
    uses_key_connector: bool,
    #[serde(default)]
    force_password_reset: bool,
    account_keys: Option<AccountKeys>,
}

/// The presence of either V2 field makes the V1-only unwrap ineligible,
/// including incomplete signed state. Do not reinterpret it as a V1 account.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountKeys {
    signature_key_pair: Option<IgnoredAny>,
    security_state: Option<IgnoredAny>,
}

impl Profile {
    fn wrapped_key(&self) -> Result<&str, BitwardenDirectImportError> {
        if self.uses_key_connector
            || self.force_password_reset
            || self.account_keys.as_ref().is_some_and(|keys| {
                keys.security_state.is_some() || keys.signature_key_pair.is_some()
            })
        {
            return Err(BitwardenDirectImportError::UnsupportedUnlock);
        }
        self.key
            .as_deref()
            .filter(|value| value.starts_with("2."))
            .ok_or(BitwardenDirectImportError::UnsupportedUnlock)
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Prelogin {
    Current {
        #[serde(rename = "kdfSettings")]
        settings: BitwardenKdf,
        salt: Option<String>,
    },
    Legacy(BitwardenKdf),
}

impl BitwardenVaultSync<'_> {
    /// Authenticate the V1 account key and convert eligible personal login records.
    ///
    /// # Errors
    /// Returns an error for another account, unsupported unlock settings, an invalid
    /// provider payload or failed authentication of any selected encrypted field.
    pub fn plan(self) -> Result<BitwardenDirectImportPlan, BitwardenDirectImportError> {
        use BitwardenDirectImportError as Error;
        if self.sync_json.len() > MAX_SYNC_BYTES || self.prelogin_json.len() > MAX_PRELOGIN_BYTES {
            return Err(Error::InvalidResponse);
        }
        let sync: Sync =
            serde_json::from_slice(self.sync_json).map_err(|_| Error::InvalidResponse)?;
        let email = self.email.trim().to_lowercase();
        if email.is_empty()
            || sync.profile.email.trim().to_lowercase() != email
            || sync.profile.id.is_empty()
            || self.client_id.strip_prefix("user.") != Some(sync.profile.id.as_str())
        {
            return Err(Error::AccountMismatch);
        }
        let wrapped = sync.profile.wrapped_key()?;
        if self.master_password.is_empty() {
            return Err(Error::UnsupportedUnlock);
        }
        let prelogin: Prelogin =
            serde_json::from_slice(self.prelogin_json).map_err(|_| Error::UnsupportedUnlock)?;
        let (settings, salt) = match prelogin {
            Prelogin::Current { settings, salt } => (settings, salt.unwrap_or(email)),
            Prelogin::Legacy(settings) => (settings, email),
        };
        if salt.is_empty() || salt.len() > 1024 {
            return Err(Error::UnsupportedUnlock);
        }
        let account_key = settings
            .direct_key(&salt, self.master_password)
            .map_err(|_| Error::UnsupportedUnlock)?
            .unwrap_key(wrapped)
            .map_err(|_| Error::DecryptionFailed)?;
        let mut plan = BitwardenDirectImportPlan {
            items: Vec::new(),
            source_count: sync.ciphers.0.len().into(),
            skipped_deleted: 0.into(),
            skipped_organization: 0.into(),
            skipped_unsupported: 0.into(),
        };
        let (mut deleted, mut organization, mut unsupported) = (0, 0, 0);
        for cipher in sync.ciphers.0 {
            match cipher.open(&account_key)? {
                CipherDisposition::Deleted => deleted += 1,
                CipherDisposition::Organization => organization += 1,
                CipherDisposition::Unsupported => unsupported += 1,
                CipherDisposition::Login(item) => plan.items.push(SecretValue::Login(item)),
            }
        }
        plan.skipped_deleted = deleted.into();
        plan.skipped_organization = organization.into();
        plan.skipped_unsupported = unsupported.into();
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::{BitwardenDirectImportError as Error, BitwardenVaultSync, MAX_PRELOGIN_BYTES};
    use crate::SecretValue;
    use serde_json::Value;

    // Independently generated with Node's PBKDF2, HMAC and AES-CBC. All values
    // originate in this synthetic fixture, including its account and item keys.
    const SYNC: &str = include_str!("../fixtures/bitwarden_direct_sync.json");
    const LEGACY: &[u8] = br#"{"kdf":0,"kdfIterations":100000}"#;
    const CURRENT: &[u8] =
        br#"{"kdfSettings":{"kdfType":0,"iterations":100000},"salt":"alice@example.com"}"#;

    impl<'a> BitwardenVaultSync<'a> {
        fn fixture() -> Self {
            Self {
                email: " Alice@Example.com ",
                client_id: "user.7bdd08a2-280d-4dd0-8c5f-1987b22c3010",
                master_password: "test-vault-password",
                prelogin_json: LEGACY,
                sync_json: SYNC.as_bytes(),
            }
        }
    }

    #[test]
    fn unlocks_the_profile_and_item_key_preserving_login_details_and_skip_counts()
    -> anyhow::Result<()> {
        for prelogin_json in [LEGACY, CURRENT] {
            let plan = BitwardenVaultSync {
                prelogin_json,
                ..BitwardenVaultSync::fixture()
            }
            .plan()?;
            let [SecretValue::Login(login)] = plan.items.as_slice() else {
                anyhow::bail!("expected exactly one imported login");
            };
            assert_eq!(login.website_url, "https://example.com");
            assert_eq!(login.username, "alice");
            assert_eq!(login.password, "demo-password");
            assert_eq!(
                login.notes,
                "A synthetic example\n\n## Bitwarden\n- name: Example account\n- uri[2]: https://example.org"
            );
            assert_eq!(usize::from(plan.source_count), 4);
            assert_eq!(usize::from(plan.skipped_deleted), 1);
            assert_eq!(usize::from(plan.skipped_organization), 1);
            assert_eq!(usize::from(plan.skipped_unsupported), 1);
        }
        Ok(())
    }

    #[test]
    fn opens_personal_logins_without_per_item_keys() -> anyhow::Result<()> {
        let mut sync: Value = serde_json::from_str(SYNC)?;
        let ciphers = sync
            .get_mut("ciphers")
            .ok_or_else(|| anyhow::anyhow!("missing fixture ciphers"))?;
        *ciphers = serde_json::json!([{ "type": 1, "login": {}, "name": "2.LCwsLCwsLCwsLCwsLCwsLA==|v76/SIYhD91P9Cl2AtA20QmvghYWliGiO4L8HmTCw/0=|nz3urDw9VyBPnW774b4usZgcCsoQgxCbHW09EHiCm1A=" }]);
        let data = serde_json::to_vec(&sync)?;
        let plan = BitwardenVaultSync {
            sync_json: &data,
            ..BitwardenVaultSync::fixture()
        }
        .plan()?;
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected one login")
        };
        assert_eq!(login.website_url, "direct-key-login");
        Ok(())
    }

    #[test]
    fn wrong_password_and_damaged_item_abort_the_entire_plan() -> anyhow::Result<()> {
        assert!(matches!(
            BitwardenVaultSync {
                master_password: "incorrect",
                ..BitwardenVaultSync::fixture()
            }
            .plan(),
            Err(Error::DecryptionFailed)
        ));
        let mut sync: Value = serde_json::from_str(SYNC)?;
        let mut tampered = sync
            .pointer("/ciphers/0")
            .ok_or_else(|| anyhow::anyhow!("missing fixture cipher"))?
            .clone();
        let password = tampered
            .pointer("/login/password")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("missing fixture password"))?;
        let (body, mac) = password
            .rsplit_once('|')
            .ok_or_else(|| anyhow::anyhow!("missing fixture MAC"))?;
        let replacement = if mac.starts_with('A') { "B" } else { "A" };
        let suffix = mac
            .get(1..)
            .ok_or_else(|| anyhow::anyhow!("empty fixture MAC"))?;
        let bad_password = format!("{body}|{replacement}{suffix}");
        *tampered
            .pointer_mut("/login/password")
            .ok_or_else(|| anyhow::anyhow!("missing fixture password"))? = bad_password.into();
        sync.get_mut("ciphers")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| anyhow::anyhow!("missing fixture items"))?
            .push(tampered);
        let bytes = serde_json::to_vec(&sync)?;
        assert!(matches!(
            BitwardenVaultSync {
                sync_json: &bytes,
                ..BitwardenVaultSync::fixture()
            }
            .plan(),
            Err(Error::DecryptionFailed)
        ));
        Ok(())
    }

    #[test]
    fn enforces_account_and_decryption_limits_before_performing_expensive_work() {
        for input in [
            BitwardenVaultSync {
                email: "mallory@example.com",
                ..BitwardenVaultSync::fixture()
            },
            BitwardenVaultSync {
                client_id: "user.other",
                ..BitwardenVaultSync::fixture()
            },
        ] {
            assert!(matches!(input.plan(), Err(Error::AccountMismatch)));
        }
        for prelogin_json in [
            br#"{"kdf":0,"kdfIterations":10000001}"#.as_slice(),
            br#"{"kdf":1,"kdfMemory":129,"kdfIterations":3,"kdfParallelism":4}"#.as_slice(),
            br#"{"kdf":1,"kdfMemory":64,"kdfIterations":3,"kdfParallelism":0}"#.as_slice(),
        ] {
            assert!(matches!(
                BitwardenVaultSync {
                    prelogin_json,
                    ..BitwardenVaultSync::fixture()
                }
                .plan(),
                Err(Error::UnsupportedUnlock)
            ));
        }
        let oversized = vec![b' '; MAX_PRELOGIN_BYTES + 1];
        assert!(matches!(
            BitwardenVaultSync {
                prelogin_json: &oversized,
                ..BitwardenVaultSync::fixture()
            }
            .plan(),
            Err(Error::InvalidResponse)
        ));
    }

    #[test]
    fn refuses_signed_accounts_incomplete_security_state_and_unknown_key_wraps()
    -> anyhow::Result<()> {
        for markers in [
            serde_json::json!({"securityState":{"securityState":"signed"}, "signatureKeyPair":{}}),
            serde_json::json!({"securityState":{}}),
            serde_json::json!({"signatureKeyPair":{}}),
        ] {
            let mut sync: Value = serde_json::from_str(SYNC)?;
            let profile = sync
                .get_mut("profile")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| anyhow::anyhow!("missing fixture profile"))?;
            profile.insert("accountKeys".into(), markers);
            let data = serde_json::to_vec(&sync)?;
            assert!(matches!(
                BitwardenVaultSync {
                    sync_json: &data,
                    ..BitwardenVaultSync::fixture()
                }
                .plan(),
                Err(Error::UnsupportedUnlock)
            ));
        }
        let mut sync: Value = serde_json::from_str(SYNC)?;
        *sync
            .pointer_mut("/profile/key")
            .ok_or_else(|| anyhow::anyhow!("missing fixture key"))? = "7.opaque".into();
        let data = serde_json::to_vec(&sync)?;
        assert!(matches!(
            BitwardenVaultSync {
                sync_json: &data,
                ..BitwardenVaultSync::fixture()
            }
            .plan(),
            Err(Error::UnsupportedUnlock)
        ));
        Ok(())
    }

    #[test]
    fn archived_personal_logins_never_become_active_destination_records() -> anyhow::Result<()> {
        let mut sync: Value = serde_json::from_str(SYNC)?;
        let login = sync
            .pointer_mut("/ciphers/0")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| anyhow::anyhow!("missing fixture login"))?;
        login.insert("archivedDate".into(), "2026-12-01T00:00:00Z".into());
        let data = serde_json::to_vec(&sync)?;
        let plan = BitwardenVaultSync {
            sync_json: &data,
            ..BitwardenVaultSync::fixture()
        }
        .plan()?;
        assert!(plan.items.is_empty());
        assert_eq!(usize::from(plan.source_count), 4);
        assert_eq!(usize::from(plan.skipped_unsupported), 2);
        assert_eq!(usize::from(plan.skipped_deleted), 1);
        assert_eq!(usize::from(plan.skipped_organization), 1);
        Ok(())
    }

    #[test]
    fn correctly_reports_unrepresentable_encrypted_login_shapes() -> anyhow::Result<()> {
        let mut sync: Value = serde_json::from_str(SYNC)?;
        *sync
            .get_mut("ciphers")
            .ok_or_else(|| anyhow::anyhow!("missing fixture ciphers"))? = serde_json::json!([
            {"type":1,"data":"opaque encrypted blob"},
            {"type":1,"partialData":"withheld"},
            {"type":1,"viewPassword":false,"name":"withheld","login":{}},
            {"type":1,"attachments":[{"id":"opaque"}]},
            {"type":1,"name":"encrypted","login":{"fido2Credentials":[{}]}},
        ]);
        let data = serde_json::to_vec(&sync)?;
        let plan = BitwardenVaultSync {
            sync_json: &data,
            ..BitwardenVaultSync::fixture()
        }
        .plan()?;
        assert!(plan.items.is_empty());
        assert_eq!(usize::from(plan.skipped_unsupported), 5);
        Ok(())
    }
}
