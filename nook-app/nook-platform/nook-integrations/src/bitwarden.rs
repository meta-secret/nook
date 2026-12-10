//! Local unlock of personal, field-encrypted Bitwarden login items.
use nook_core::{BitwardenImportError, BitwardenKdf};
use nook_core::{SecretImportSourceRecordCount, SecretImportUnsupportedRecordCount, SecretValue};
use serde::{Deserialize, de::IgnoredAny};
use thiserror::Error;

mod cipher;
pub mod protocol;
use cipher::{CipherBatch, CipherDisposition};

const MAX_SYNC_BYTES: usize = 32 * 1024 * 1024;
const MAX_PRELOGIN_BYTES: usize = 16 * 1024;

/// Provider payloads stay borrowed and are never persisted.
pub struct BitwardenVaultSync<'a> {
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

/// A verified correspondence between the selected personal API identity and
/// the profile in this sync response. Only the normalized salt is needed later.
struct MatchedAccount {
    email: String,
}

/// The browser transport never receives this borrowed local unlocking secret.
struct LocalMasterPassword<'a>(&'a str);
impl<'a> LocalMasterPassword<'a> {
    fn admit(value: &'a str) -> Result<Self, BitwardenDirectImportError> {
        if value.is_empty() {
            return Err(BitwardenDirectImportError::UnsupportedUnlock);
        }
        Ok(Self(value))
    }
}

/// Only canonical, non-nil provider UUIDs can enter a non-fillable identity label.
struct ProviderId<'a>(&'a str);

impl<'a> ProviderId<'a> {
    fn parse(value: &'a str) -> Option<Self> {
        (value.len() == 36
            && value != "00000000-0000-0000-0000-000000000000"
            && value.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            }))
        .then_some(Self(value))
    }

    fn non_fillable_label(&self) -> String {
        // The fixed space excludes both an absolute URL and a bare host. The
        // stable ID keeps equal credentials on different sites distinct even
        // after edits to a source title. Provider text stays in encrypted notes.
        format!("Bitwarden · {}", self.0.to_ascii_lowercase())
    }
}

impl Profile {
    fn match_account(&self, client_id: &str) -> Result<MatchedAccount, BitwardenDirectImportError> {
        if self.email.len() > 256 || self.email.chars().any(char::is_control) {
            return Err(BitwardenDirectImportError::AccountMismatch);
        }
        let email = self.email.trim().to_lowercase();
        if ProviderId::parse(&self.id).is_none()
            || email.len() > 256
            || email.matches('@').count() != 1
            || email.contains("..")
            || (nook_auth2::EnrollmentEmail { value: &email })
                .check_plausibility()
                .is_err()
            || client_id.strip_prefix("user.") != Some(self.id.as_str())
        {
            return Err(BitwardenDirectImportError::AccountMismatch);
        }
        Ok(MatchedAccount { email })
    }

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
        let account = sync.profile.match_account(self.client_id)?;
        let wrapped = sync.profile.wrapped_key()?;
        let password = LocalMasterPassword::admit(self.master_password)?;
        let prelogin: Prelogin =
            serde_json::from_slice(self.prelogin_json).map_err(|_| Error::UnsupportedUnlock)?;
        let (settings, salt) = match prelogin {
            Prelogin::Current { settings, salt } => (settings, salt.unwrap_or(account.email)),
            Prelogin::Legacy(settings) => (settings, account.email),
        };
        if salt.is_empty() || salt.len() > 1024 {
            return Err(Error::UnsupportedUnlock);
        }
        let account_key = settings
            .unlock_account_key(&salt, password.0, wrapped)
            .map_err(|error| match error {
                BitwardenImportError::InvalidPassword => Error::DecryptionFailed,
                _ => Error::UnsupportedUnlock,
            })?;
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
    use nook_core::{
        LoginHostMatch, LoginHostMatchRequest, SecretValue, SymmetricKey, WebsiteHost,
    };
    use serde_json::Value;
    use url::Url;

    // Independently generated with Node's PBKDF2, HMAC and AES-CBC. All values
    // originate in this synthetic fixture, including its account and item keys.
    const SYNC: &str = include_str!("bitwarden/fixtures/bitwarden_direct_sync.json");
    const LEGACY: &[u8] = br#"{"kdf":0,"kdfIterations":100000}"#;
    const CURRENT: &[u8] =
        br#"{"kdfSettings":{"kdfType":0,"iterations":100000},"salt":"alice@example.com"}"#;

    impl BitwardenVaultSync<'_> {
        fn fixture() -> Self {
            Self {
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
        *ciphers = serde_json::json!([{ "id":"395a1d45-072c-44b2-8030-be5f73a81966", "type": 1, "login": {}, "name": "2.LCwsLCwsLCwsLCwsLCwsLA==|v76/SIYhD91P9Cl2AtA20QmvghYWliGiO4L8HmTCw/0=|nz3urDw9VyBPnW774b4usZgcCsoQgxCbHW09EHiCm1A=" }]);
        let data = serde_json::to_vec(&sync)?;
        let plan = BitwardenVaultSync {
            sync_json: &data,
            ..BitwardenVaultSync::fixture()
        }
        .plan()?;
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected one login")
        };
        assert_eq!(
            login.website_url,
            "Bitwarden · 395a1d45-072c-44b2-8030-be5f73a81966"
        );
        assert_eq!(login.notes, "## Bitwarden\n- name: direct-key-login");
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
                client_id: "user.7bdd08a2-280d-4dd0-8c5f-1987b22c3011",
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
    fn inherited_and_restrictive_uri_rules_preserve_credentials_without_expanding_autofill()
    -> anyhow::Result<()> {
        let mut sync: Value = serde_json::from_str(SYNC)?;
        let original = sync
            .pointer("/ciphers/0")
            .ok_or_else(|| anyhow::anyhow!("missing fixture login"))?
            .clone();
        let records = sync
            .get_mut("ciphers")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| anyhow::anyhow!("missing ciphers"))?;
        records.clear();
        for rule in [
            serde_json::json!(1),
            serde_json::json!(2),
            serde_json::json!(3),
            serde_json::json!(4),
            serde_json::json!(5),
            serde_json::json!(245),
            Value::Null,
        ] {
            let mut record = original.clone();
            *record
                .pointer_mut("/login/uris/0/match")
                .ok_or_else(|| anyhow::anyhow!("missing rule"))? = rule.clone();
            *record
                .pointer_mut("/login/uris/1/match")
                .ok_or_else(|| anyhow::anyhow!("missing rule"))? = rule;
            records.push(record);
        }
        let mut mixed = original.clone();
        *mixed
            .pointer_mut("/login/uris/0/match")
            .ok_or_else(|| anyhow::anyhow!("missing rule"))? = 5.into();
        records.push(mixed);
        let mut reprompted = original;
        reprompted
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("missing fixture login"))?
            .insert("reprompt".into(), 1.into());
        records.push(reprompted);
        let data = serde_json::to_vec(&sync)?;
        let plan = BitwardenVaultSync {
            sync_json: &data,
            ..BitwardenVaultSync::fixture()
        }
        .plan()?;
        assert_eq!(usize::from(plan.skipped_unsupported), 1);
        let (last, implicit) = plan
            .items
            .split_last()
            .ok_or_else(|| anyhow::anyhow!("missing imported logins"))?;
        assert_eq!(implicit.len(), 7);
        for item in implicit {
            let SecretValue::Login(login) = item else {
                anyhow::bail!("expected a retained login")
            };
            assert_eq!(
                login.website_url,
                "Bitwarden · 395a1d45-072c-44b2-8030-be5f73a81966"
            );
            assert_eq!(login.password, "demo-password");
            assert!(login.notes.contains("uri[1]: https://example.com"));
            assert!(login.notes.contains("uri[2]: https://example.org"));
        }
        let SecretValue::Login(mixed) = last else {
            anyhow::bail!("expected mixed URI rules")
        };
        assert_eq!(mixed.website_url, "https://example.org");
        assert!(mixed.notes.contains("uri[1]: https://example.com"));
        Ok(())
    }

    #[test]
    fn identical_credentials_on_distinct_inherited_sites_retain_non_fillable_identities()
    -> anyhow::Result<()> {
        let mut sync: Value = serde_json::from_str(SYNC)?;
        let original = sync
            .pointer("/ciphers/0")
            .ok_or_else(|| anyhow::anyhow!("missing fixture login"))?;
        let mut left = original.clone();
        let mut right = original.clone();
        let sites = original
            .pointer("/login/uris")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow::anyhow!("missing fixture sites"))?;
        let [site_a, site_b] = sites.as_slice() else {
            anyhow::bail!("expected two sites")
        };
        for (record, site, id) in [
            (&mut left, site_a, "395a1d45-072c-44b2-8030-be5f73a81966"),
            (&mut right, site_b, "395a1d45-072c-44b2-8030-be5f73a81967"),
        ] {
            *record
                .get_mut("id")
                .ok_or_else(|| anyhow::anyhow!("missing id"))? = id.into();
            let uri = site
                .get("uri")
                .ok_or_else(|| anyhow::anyhow!("missing encrypted URI"))?;
            *record
                .pointer_mut("/login/uris")
                .ok_or_else(|| anyhow::anyhow!("missing URIs"))? = serde_json::json!([{"uri":uri}]);
        }
        let mut malformed = left.clone();
        *malformed
            .get_mut("id")
            .ok_or_else(|| anyhow::anyhow!("missing id"))? = "example.com@evil.test".into();
        let mut missing = right.clone();
        let removed_id = missing
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("missing cipher"))?
            .remove("id");
        assert!(removed_id.is_some());
        *sync
            .get_mut("ciphers")
            .ok_or_else(|| anyhow::anyhow!("missing ciphers"))? =
            serde_json::json!([left, right, malformed, missing]);
        let data = serde_json::to_vec(&sync)?;
        let import = || {
            BitwardenVaultSync {
                sync_json: &data,
                ..BitwardenVaultSync::fixture()
            }
            .plan()
        };
        let first = import()?;
        let repeat = import()?;
        let key = SymmetricKey::parse(&"a".repeat(64))?;
        let [left, right] = first.items.as_slice() else {
            anyhow::bail!("expected two distinct accounts")
        };
        assert_eq!(usize::from(first.skipped_unsupported), 2);
        assert_ne!(
            left.import_fingerprint(&key)?,
            right.import_fingerprint(&key)?
        );
        assert_ne!(
            left.identity_fingerprint(&key)?,
            right.identity_fingerprint(&key)?
        );
        assert_eq!(first.items.len(), repeat.items.len());
        for ((item, again), site) in first
            .items
            .iter()
            .zip(&repeat.items)
            .zip(["https://example.com", "https://example.org"])
        {
            assert_eq!(
                item.import_fingerprint(&key)?,
                again.import_fingerprint(&key)?
            );
            assert_eq!(item.reconcile_import(again)?, *item);
            let SecretValue::Login(login) = item else {
                anyhow::bail!("expected login")
            };
            assert_eq!(login.username, "alice");
            assert_eq!(login.password, "demo-password");
            assert!(login.notes.contains(site));
            assert!(WebsiteHost::normalize(&login.website_url).is_err());
            assert!(Url::parse(&login.website_url).is_err());
            assert_eq!(
                LoginHostMatchRequest {
                    website_url: &login.website_url,
                    origin: site
                }
                .assess(),
                LoginHostMatch::Unmatched
            );
        }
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
