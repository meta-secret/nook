//! Ciphertext-backed session access for projected or stored user records.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::RecordTypeDeclarationV1;
use crate::{AgeArmoredCiphertext, DecryptedPlaintext, SecretPayloadError};

use crate::errors::{SessionError, VaultResult};
use crate::{
    Database, SecretCategory, SecretId, SecretListItem, SecretRecord, SecretType, SecretValue,
    StoredRecordPayload, StoredSecretRecord, VaultCrypto, VaultMetaState,
};
use std::collections::HashMap;
use std::hash::BuildHasher;

pub const DEFAULT_SECRET_PAGE_SIZE: usize = 50;
pub const MAX_SECRET_PAGE_SIZE: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretTypeFilter {
    All,
    /// Every type in one vault section (secrets or personal data).
    Category(SecretCategory),
    Only(SecretType),
}

impl SecretTypeFilter {
    #[must_use]
    pub fn matches(self, candidate: SecretType) -> bool {
        match self {
            Self::All => true,
            Self::Category(category) => SecretCategory::from(candidate) == category,
            Self::Only(expected) => expected == candidate,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretPage {
    pub records: Vec<SecretListItem>,
    pub total: crate::SecretRecordCount,
    pub offset: crate::SecretPageOffset,
    pub limit: crate::SecretPageLimit,
}

/// The immutable index supplies the key, declaration and payload together.
/// An admitted row never needs a second fallible lookup.
struct IndexedSecret<'a> {
    id: &'a SecretId,
    kind: SecretType,
    payload: &'a StoredRecordPayload,
}

struct SelectedPage<'a> {
    rows: Vec<IndexedSecret<'a>>,
    offset: crate::SecretPageOffset,
    limit: crate::SecretPageLimit,
}

struct SearchPageRequest<'a> {
    page: SelectedPage<'a>,
    needle: &'a str,
}

enum Listing<'a> {
    Page,
    Search(&'a str),
}

impl<'a> From<&'a str> for Listing<'a> {
    fn from(query: &'a str) -> Self {
        match query.trim() {
            "" => Self::Page,
            needle => Self::Search(needle),
        }
    }
}

/// Borrowed ciphertext-backed session state awaiting a read action.
pub struct VaultSecretSession<'a, S: BuildHasher> {
    secrets: &'a HashMap<SecretId, (SecretType, StoredRecordPayload), S>,
    crypto: &'a VaultCrypto,
}

impl<'a, S: BuildHasher> VaultSecretSession<'a, S> {
    #[must_use]
    pub fn new(
        secrets: &'a HashMap<SecretId, (SecretType, StoredRecordPayload), S>,
        crypto: &'a VaultCrypto,
    ) -> Self {
        Self { secrets, crypto }
    }

    pub fn decrypt(&self, id: &SecretId) -> VaultResult<SecretRecord> {
        let (secret_type, payload) = self
            .secrets
            .get(id)
            .ok_or_else(|| SessionError::SecretNotFound { id: id.clone() })?;
        Self::decrypt_record(id, *secret_type, payload, self.crypto)
    }

    /// Decrypt only the requested page from a ciphertext-backed vault session.
    ///
    /// Empty queries select the page by sorted id without decrypting records outside
    /// the page. Non-empty production search uses [`super::SecretSearchCatalog`];
    /// this fallback still zeroizes each decrypted candidate immediately.
    pub fn query(
        &self,
        query: &str,
        secret_type_filter: SecretTypeFilter,
        offset: crate::SecretPageOffset,
        limit: crate::SecretPageLimit,
    ) -> VaultResult<SecretPage> {
        let limit = limit.clamp(1.into(), MAX_SECRET_PAGE_SIZE.into());
        let mut selected = self
            .secrets
            .iter()
            .filter(|(_, (kind, _))| secret_type_filter.matches(*kind))
            .map(|(id, (kind, payload))| IndexedSecret {
                id,
                kind: *kind,
                payload,
            })
            .collect::<Vec<_>>();
        selected.sort_by_key(|row| row.id);

        let page = SelectedPage {
            rows: selected,
            offset,
            limit,
        };
        match Listing::from(query) {
            Listing::Page => self.read_page(page),
            Listing::Search(needle) => self.search_page(SearchPageRequest { page, needle }),
        }
    }

    fn read_page(&self, page: SelectedPage<'_>) -> VaultResult<SecretPage> {
        let SelectedPage {
            rows,
            offset,
            limit,
        } = page;
        let total = rows.len();
        let mut records = Vec::new();
        for (index, row) in rows.into_iter().enumerate() {
            match crate::SecretPageOffset::from(index) {
                position if position < offset => continue,
                _ if crate::SecretPageLimit::from(records.len()) >= limit => break,
                _ => {}
            }
            let record = Self::decrypt_record(row.id, row.kind, row.payload, self.crypto)?;
            records.push(SecretListItem::from(&record));
        }
        Ok(SecretPage {
            records,
            total: total.into(),
            offset,
            limit,
        })
    }

    fn search_page(&self, request: SearchPageRequest<'_>) -> VaultResult<SecretPage> {
        let SearchPageRequest { page, needle } = request;
        let SelectedPage {
            rows,
            offset,
            limit,
        } = page;
        let mut records = Vec::new();
        let mut total = 0_usize;
        for row in rows {
            match Self::decrypt_record(row.id, row.kind, row.payload, self.crypto)? {
                record if !record.matches_search(needle) => continue,
                record
                    if crate::SecretPageOffset::from(total) >= offset
                        && crate::SecretPageLimit::from(records.len()) < limit =>
                {
                    records.push(SecretListItem::from(&record));
                }
                _ => {}
            }
            total += 1;
        }
        Ok(SecretPage {
            records,
            total: total.into(),
            offset,
            limit,
        })
    }

    fn decrypt_record(
        id: &SecretId,
        secret_type: SecretType,
        payload: &StoredRecordPayload,
        crypto: &VaultCrypto,
    ) -> VaultResult<SecretRecord> {
        let ciphertext = AgeArmoredCiphertext::try_from(payload)?;
        let data = SecretValue::try_from(DecryptedSecretYaml {
            kind: secret_type,
            plaintext: crypto.decrypt_value(&ciphertext)?,
        })?;
        Ok(SecretRecord {
            id: id.clone(),
            data,
        })
    }
}

/// Consume the decrypted document at the session's existing YAML decoder.
/// Its plaintext is wiped on success and when admission fails.
pub(crate) struct DecryptedSecretYaml {
    pub(crate) kind: SecretType,
    pub(crate) plaintext: DecryptedPlaintext,
}

impl TryFrom<DecryptedSecretYaml> for SecretValue {
    type Error = SecretPayloadError;

    fn try_from(document: DecryptedSecretYaml) -> Result<Self, Self::Error> {
        let DecryptedSecretYaml {
            kind: secret_type,
            mut plaintext,
        } = document;
        let data = SecretValue::from_yaml_str(secret_type, plaintext.as_str())?;
        plaintext.zeroize_plaintext();
        Ok(data)
    }
}

/// Owned projected user records awaiting replacement or armored hydration.
#[derive(derive_more::From)]
pub struct VaultUserRecordBatch {
    records: Vec<StoredSecretRecord>,
}

impl VaultUserRecordBatch {
    /// Replace only encrypted user records, retaining all metadata buckets.
    pub fn replace(self, state: &mut VaultMetaState) {
        state.secrets.clear();
        for record in self.records {
            if let RecordTypeDeclarationV1::Secret(secret_type) = record.secret_type {
                state
                    .secrets
                    .insert(record.key, (secret_type, record.value));
            }
        }
    }

    /// Decrypt the batch into a database before replacing the encrypted bucket.
    pub fn hydrate(
        self,
        crypto: &VaultCrypto,
        state: &mut VaultMetaState,
    ) -> VaultResult<Database> {
        let db = Database::from_stored_records_with_crypto(&self.records, crypto)?;
        self.replace(state);
        Ok(db)
    }
}

#[cfg(test)]
mod tests {
    use crate::{AppKey, SecretPayloadYaml, SecretType, SessionError, VaultError};

    use std::slice;

    use super::*;
    use crate::{
        ApiKeySecret, LoginSecret, SecretId, SecretValue, StoredRecordPayload, VaultKeys,
        VaultResult,
    };

    #[test]
    fn category_filter_selects_one_vault_section() {
        let personal = SecretTypeFilter::Category(SecretCategory::PersonalData);
        let secrets = SecretTypeFilter::Category(SecretCategory::Secrets);
        for secret_type in [
            SecretType::Person,
            SecretType::Address,
            SecretType::IdentityDocument,
            SecretType::InternationalAccount,
            SecretType::DomesticAccount,
            SecretType::CreditCard,
        ] {
            assert!(personal.matches(secret_type));
            assert!(!secrets.matches(secret_type));
        }
        for secret_type in [
            SecretType::Login,
            SecretType::Passkey,
            SecretType::FileAttachment,
        ] {
            assert!(secrets.matches(secret_type));
            assert!(!personal.matches(secret_type));
        }
        assert!(SecretTypeFilter::Only(SecretType::Person).matches(SecretType::Person));
        assert!(!SecretTypeFilter::Only(SecretType::Person).matches(SecretType::Address));
    }

    #[test]
    fn apply_user_records_preserves_meta_and_replaces_secrets() -> VaultResult<()> {
        let keys = VaultKeys::generate()?;
        let identity = AppKey::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let auth = identity.auth_record(&keys.secrets_key, &keys.members_key)?;
        let ciphertext = crypto.encrypt_value(&SecretPayloadYaml::try_from(
            &SecretValue::ApiKey(ApiKeySecret {
                website_url: "https://example.com".to_owned(),
                key: "secret-value".to_owned(),
                expires_at: String::new(),
            }),
        )?)?;

        let old_id = SecretId::from_vault_record("secret_old00000010");
        let mut state = VaultMetaState::try_from(slice::from_ref(&auth))?;
        state.secrets.insert(
            old_id.clone(),
            (
                SecretType::ApiKey,
                StoredRecordPayload::from("stale".to_owned()),
            ),
        );

        let new_id = SecretId::from_vault_record("secret_new00000010");
        let user_records = vec![StoredSecretRecord {
            key: new_id.clone(),
            secret_type: RecordTypeDeclarationV1::Secret(SecretType::ApiKey),
            value: StoredRecordPayload::from(ciphertext),
        }];

        let db = VaultUserRecordBatch::from(user_records).hydrate(&crypto, &mut state)?;

        assert!(db.list().iter().any(|record| record.id == new_id));
        assert!(!state.secrets.contains_key(&old_id));
        assert!(state.secrets.contains_key(&new_id));
        assert!(state.auth.contains_key(&identity.auth_id()));
        assert_eq!(state.secrets.len(), 1);
        Ok(())
    }

    struct VaultSessionTestData;

    impl VaultSessionTestData {
        fn encrypted_record(
            crypto: &VaultCrypto,
            id: &str,
            username: &str,
            password: &str,
        ) -> VaultResult<(SecretId, (crate::SecretType, StoredRecordPayload))> {
            let id = SecretId::from_vault_record(id);
            let value = SecretValue::Login(LoginSecret {
                website_url: format!("https://{username}.example.com"),
                username: username.to_owned(),
                password: password.to_owned(),
                notes: String::new(),
            });
            let ciphertext = crypto.encrypt_value(SecretPayloadYaml::try_from(&value)?)?;
            Ok((
                id,
                (SecretType::Login, StoredRecordPayload::from(ciphertext)),
            ))
        }

        fn encrypted_note(
            crypto: &VaultCrypto,
            id: &str,
            title: &str,
        ) -> VaultResult<(SecretId, (crate::SecretType, StoredRecordPayload))> {
            let id = SecretId::from_vault_record(id);
            let value = SecretValue::SecureNote(crate::SecureNoteSecret {
                title: title.to_owned(),
                note: "private note body".to_owned(),
            });
            let ciphertext = crypto.encrypt_value(SecretPayloadYaml::try_from(&value)?)?;
            Ok((
                id,
                (
                    SecretType::SecureNote,
                    StoredRecordPayload::from(ciphertext),
                ),
            ))
        }
    }

    #[test]
    fn empty_query_decrypts_only_requested_page() -> VaultResult<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let mut secrets = HashMap::new();
        let other = VaultCrypto::new(&VaultKeys::generate()?.secrets_key)?;
        secrets.extend([
            VaultSessionTestData::encrypted_record(
                &other,
                "secret_c0000000000",
                "carol",
                "off-page-key",
            )?,
            VaultSessionTestData::encrypted_record(&crypto, "secret_a0000000000", "alice", "pw-a")?,
            VaultSessionTestData::encrypted_record(
                &crypto,
                "secret_b0000000000",
                "bob",
                "credential-must-not-cross-page-boundary",
            )?,
        ]);

        let page = VaultSecretSession::new(&secrets, &crypto).query(
            "",
            SecretTypeFilter::All,
            1.into(),
            1.into(),
        )?;

        assert_eq!(page.total, crate::SecretRecordCount::from(3));
        assert_eq!(page.records.len(), 1);
        let record = page
            .records
            .first()
            .unwrap_or_else(|| panic!("search page must contain one record"));
        assert_eq!(record.id.as_str(), "secret_b0000000000");
        assert_eq!(record.summary(), "bob");
        assert!(!format!("{:?}", page.records).contains("credential-must-not-cross-page-boundary"));
        let beyond = VaultSecretSession::new(&secrets, &crypto).query(
            "",
            SecretTypeFilter::All,
            usize::MAX.into(),
            1.into(),
        )?;
        assert!(beyond.records.is_empty());
        assert_eq!(beyond.total, page.total);
        Ok(())
    }

    #[test]
    fn search_counts_matches_and_returns_requested_window() -> VaultResult<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let mut secrets = HashMap::new();
        secrets.extend([
            VaultSessionTestData::encrypted_record(
                &crypto,
                "secret_a0000000000",
                "team-alice",
                "hidden-a",
            )?,
            VaultSessionTestData::encrypted_record(
                &crypto,
                "secret_b0000000000",
                "other",
                "team-password",
            )?,
            VaultSessionTestData::encrypted_record(
                &crypto,
                "secret_c0000000000",
                "team-carol",
                "hidden-c",
            )?,
            VaultSessionTestData::encrypted_record(
                &crypto,
                "secret_d0000000000",
                "team-dave",
                "hidden-d",
            )?,
        ]);

        let page = VaultSecretSession::new(&secrets, &crypto).query(
            "team",
            SecretTypeFilter::All,
            1.into(),
            1.into(),
        )?;

        assert_eq!(page.total, crate::SecretRecordCount::from(3));
        assert_eq!(page.records.len(), 1);
        assert_eq!(
            page.records.first().map(|record| record.id.as_str()),
            Some("secret_c0000000000")
        );
        Ok(())
    }

    #[test]
    fn type_filter_counts_and_pages_only_matching_records() -> VaultResult<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let mut secrets = HashMap::new();
        secrets.extend([
            VaultSessionTestData::encrypted_record(
                &crypto,
                "secret_a0000000000",
                "alice",
                "hidden-a",
            )?,
            VaultSessionTestData::encrypted_note(&crypto, "secret_b0000000000", "Recovery")?,
            VaultSessionTestData::encrypted_note(&crypto, "secret_c0000000000", "Operations")?,
        ]);

        let page = VaultSecretSession::new(&secrets, &crypto).query(
            "",
            SecretTypeFilter::Only(SecretType::SecureNote),
            1.into(),
            1.into(),
        )?;

        assert_eq!(usize::from(page.total), 2);
        assert_eq!(page.records.len(), 1);
        let record = page
            .records
            .first()
            .unwrap_or_else(|| panic!("search page must contain one record"));
        assert_eq!(record.id.as_str(), "secret_c0000000000");
        assert_eq!(SecretType::from(record), SecretType::SecureNote);
        Ok(())
    }

    #[test]
    fn type_filter_combines_with_metadata_search() -> VaultResult<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let secrets = HashMap::from([
            VaultSessionTestData::encrypted_record(
                &crypto,
                "secret_a0000000000",
                "recovery-user",
                "hidden",
            )?,
            VaultSessionTestData::encrypted_note(&crypto, "secret_b0000000000", "Recovery plan")?,
            VaultSessionTestData::encrypted_note(&crypto, "secret_c0000000000", "Operations")?,
        ]);

        let page = VaultSecretSession::new(&secrets, &crypto).query(
            "recovery",
            SecretTypeFilter::Only(SecretType::SecureNote),
            0.into(),
            50.into(),
        )?;

        assert_eq!(usize::from(page.total), 1);
        assert_eq!(
            page.records.first().map(|record| record.id.as_str()),
            Some("secret_b0000000000")
        );
        Ok(())
    }

    #[test]
    fn explicit_decrypt_returns_only_requested_record() -> VaultResult<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let requested = VaultSessionTestData::encrypted_record(
            &crypto,
            "secret_a0000000000",
            "alice",
            "requested-password",
        )?;
        let invalid_id = SecretId::from_vault_record("secret_invalid0000");
        let secrets = HashMap::from([
            requested,
            (
                invalid_id,
                (
                    SecretType::Login,
                    StoredRecordPayload::from("not-age-ciphertext".to_owned()),
                ),
            ),
        ]);

        let id = SecretId::from_vault_record("secret_a0000000000");
        let mut record = VaultSecretSession::new(&secrets, &crypto).decrypt(&id)?;

        assert_eq!(record.primary_credential(), "requested-password");
        record.zeroize_plaintext();
        Ok(())
    }

    #[test]
    fn explicit_decrypt_rejects_unknown_record() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let secrets = HashMap::new();
        let id = SecretId::from_vault_record("secret_missing0000");

        let error = VaultSecretSession::new(&secrets, &crypto)
            .decrypt(&id)
            .err()
            .ok_or_else(|| anyhow::anyhow!("vault session test should reject invalid input"))?;

        assert!(matches!(
            error,
            VaultError::Session(SessionError::SecretNotFound { .. })
        ));
        Ok(())
    }
}
