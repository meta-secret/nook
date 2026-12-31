//! In-memory session: the plaintext `Database` and its (en|de)cryption paths.
//!
//! The `Database` is a sorted map of `(id → SecretRecord)`. It is the only
//! place where plaintext user secrets ever live in the wasm-side session.
//! YAML storage enters and leaves through this struct, so encryption boundaries
//! stay localised.

use crate::RecordTypeDeclarationV1;
use crate::{AgeArmoredCiphertext, VaultFormat, VaultFormatDocument};
use crate::{SecretId, multi_device, vault_format};

use crate::errors::{DatabaseError, DatabaseResult, VaultFormatError};
use crate::secret_types::{
    SecretRecord, SecretType, SecretValue, StoredRecordPayload, StoredSecretRecord,
};
use crate::vault_crypto::VaultCrypto;
use crate::vault_wire::{SecretPayloadYaml, StoredVaultBlob, StoredVaultYaml, SymmetricKey};
use std::collections::HashMap;
use std::fmt;

#[derive(Clone, PartialEq, Eq)]
pub struct Database {
    records: HashMap<SecretId, SecretRecord>,
}

impl fmt::Debug for Database {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Database")
            .field("count", &self.records.len())
            .finish_non_exhaustive()
    }
}

impl Default for Database {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum SecretRemoval {
    AlreadyAbsent,
    Removed(SecretRecord),
}

impl Database {
    #[must_use]
    pub fn new() -> Self {
        Self {
            records: HashMap::new(),
        }
    }

    pub fn from_stored(stored: &StoredVaultBlob, passphrase: &str) -> DatabaseResult<Self> {
        let stored_records =
            VaultFormatDocument::from(stored).deserialize(VaultFormat::from(stored))?;
        Self::from_stored_records(&stored_records, passphrase)
    }

    pub fn from_stored_auto(stored: &str, passphrase: &str) -> DatabaseResult<Self> {
        Self::from_stored(&StoredVaultBlob::try_from(stored)?, passphrase)
    }

    pub fn from_stored_yaml(
        stored_yaml: &StoredVaultYaml,
        passphrase: &str,
    ) -> DatabaseResult<Self> {
        let stored_records = VaultFormatDocument::from(stored_yaml).deserialize_yaml()?;
        Self::from_stored_records(&stored_records, passphrase)
    }

    pub fn to_stored(&self, passphrase: &str) -> DatabaseResult<StoredVaultBlob> {
        let stored_records = self.to_stored_records(passphrase)?;
        vault_format::VaultRecordSet::serialize(&stored_records, VaultFormat::Yaml)
            .map_err(Into::into)
    }

    pub fn to_stored_yaml(&self, passphrase: &str) -> DatabaseResult<StoredVaultYaml> {
        match self.to_stored(passphrase)? {
            StoredVaultBlob::Yaml(blob) => Ok(blob),
        }
    }

    pub fn insert(&mut self, id: SecretId, data: SecretValue) {
        self.records.insert(
            id.clone(),
            SecretRecord {
                id,
                secret_type: SecretType::from(&data),
                data,
            },
        );
    }

    pub fn remove(&mut self, key: &SecretId) -> SecretRemoval {
        match self.records.remove(key) {
            Some(record) => SecretRemoval::Removed(record),
            None => SecretRemoval::AlreadyAbsent,
        }
    }

    pub fn remove_and_zeroize(&mut self, key: &SecretId) -> bool {
        let Some(mut record) = self.records.remove(key) else {
            return false;
        };
        record.zeroize_plaintext();
        true
    }

    pub fn clear(&mut self) {
        for record in self.records.values_mut() {
            record.zeroize_plaintext();
        }
        self.records.clear();
    }

    #[must_use]
    pub fn list(&self) -> Vec<SecretRecord> {
        let mut records: Vec<SecretRecord> = self.records.values().cloned().collect();
        records.sort_by(|a, b| a.id.cmp(&b.id));
        records
    }

    pub fn from_stored_records(
        stored_records: &[StoredSecretRecord],
        passphrase: &str,
    ) -> DatabaseResult<Self> {
        Self::from_stored_records_with_key(stored_records, &SymmetricKey::parse(passphrase)?)
    }

    pub fn from_stored_records_with_key(
        stored_records: &[StoredSecretRecord],
        passphrase: &SymmetricKey,
    ) -> DatabaseResult<Self> {
        let crypto = VaultCrypto::new(passphrase)?;
        Self::from_stored_records_with_crypto(stored_records, &crypto)
    }

    pub fn from_stored_records_with_crypto(
        stored_records: &[StoredSecretRecord],
        crypto: &VaultCrypto,
    ) -> DatabaseResult<Self> {
        let user_records = multi_device::VaultRecordView::from(stored_records)
            .user_records()
            .map_err(|error| VaultFormatError::InvalidAuthRecord(error.to_string()))?;
        // Each value owns its cleanup, including replacement and partial loads.
        let mut database = Self::new();
        for stored in user_records {
            let RecordTypeDeclarationV1::Secret(secret_type) = stored.secret_type else {
                return Err(DatabaseError::MissingSecretType {
                    key: stored.key.clone(),
                });
            };
            let decrypted =
                crypto.decrypt_value(&AgeArmoredCiphertext::parse(stored.value.as_str())?)?;
            let value = SecretValue::from_yaml_str(secret_type, decrypted.as_str())?;
            database.insert(stored.key.clone(), value);
        }
        Ok(database)
    }

    fn to_stored_records(&self, passphrase: &str) -> DatabaseResult<Vec<StoredSecretRecord>> {
        let crypto = VaultCrypto::new(&SymmetricKey::parse(passphrase)?)?;
        self.to_stored_records_with_crypto(&crypto)
    }

    pub fn to_stored_records_with_crypto(
        &self,
        crypto: &VaultCrypto,
    ) -> DatabaseResult<Vec<StoredSecretRecord>> {
        let mut records: Vec<&SecretRecord> = self.records.values().collect();
        records.sort_by(|left, right| left.id.cmp(&right.id));
        let mut stored_records = Vec::with_capacity(records.len());
        for record in records {
            let yaml = SecretPayloadYaml::try_from(&record.data)?;
            stored_records.push(StoredSecretRecord {
                key: record.id.clone(),
                secret_type: RecordTypeDeclarationV1::Secret(record.secret_type),
                value: StoredRecordPayload::from(crypto.encrypt_value(&yaml)?),
            });
        }
        Ok(stored_records)
    }

    /// Build sorted stored records from an armored-value cache (no encryption).
    #[must_use]
    pub fn stored_records_from_armored(
        armored: &HashMap<SecretId, String>,
        secret_types: &HashMap<SecretId, SecretType>,
    ) -> Vec<StoredSecretRecord> {
        let mut keys: Vec<&SecretId> = armored.keys().collect();
        keys.sort();
        keys.into_iter()
            .map(|key| StoredSecretRecord {
                key: key.clone(),
                secret_type: secret_types.get(key).copied().map_or(
                    RecordTypeDeclarationV1::Undeclared,
                    RecordTypeDeclarationV1::Secret,
                ),
                value: StoredRecordPayload::from(armored.get(key).cloned().unwrap_or_default()),
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unnecessary_wraps)]
mod tests {
    use crate::{SecretPayloadYaml, SymmetricKey, VaultCrypto};

    use std::{fs, io, path};

    use super::{Database, SecretRemoval};
    use crate::errors::{DatabaseError, VaultFormatError};
    use crate::secret_types::StoredRecordPayload;
    use crate::vault_wire::{StoredVaultBlob, StoredVaultYaml};
    use crate::{
        ApiKeySecret, RecordTypeDeclarationV1, SecretId, SecretType, SecretValue,
        StoredSecretRecord,
    };

    fn sid(label: &str) -> SecretId {
        SecretId::from_vault_record(label)
    }

    const TEST_PASSPHRASE: &str =
        "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef";

    fn test_key() -> anyhow::Result<crate::SymmetricKey> {
        Ok(SymmetricKey::parse(TEST_PASSPHRASE)?)
    }

    fn api_key(value: &str) -> SecretValue {
        SecretValue::ApiKey(ApiKeySecret {
            website_url: "https://example.com".to_owned(),
            key: value.to_owned(),
            expires_at: String::new(),
        })
    }

    #[test]
    fn replacing_a_record_keeps_only_the_new_value_and_redacts_the_session() {
        let mut database = Database::new();
        let id = sid("secret_private-rec");
        database.insert(id.clone(), api_key("retired-key"));
        database.insert(id.clone(), api_key("current-key"));
        let debug = format!("{database:?}");
        assert!(!debug.contains("secret_private-rec"));
        assert!(!debug.contains("current-key"));
        let replaced = database.records.get(&id).is_some_and(
            |record| matches!(&record.data, SecretValue::ApiKey(key) if key.key == "current-key"),
        );
        assert!(replaced);
        database.clear();
        assert!(database.records.is_empty());
    }

    fn sample_db() -> Database {
        let mut db = Database::new();
        db.insert(sid("secret_aaaaaaaaaaa"), api_key("hunter2"));
        db.insert(sid("secret_ccccccccccc"), api_key("token-abc"));
        db
    }

    #[test]
    fn database_roundtrip() -> anyhow::Result<()> {
        let mut db = Database::new();
        db.insert(sid("secret_foo00000000"), api_key("bar"));
        db.insert(sid("secret_hello000000"), api_key("world"));

        let parsed = db.clone();
        assert_eq!(parsed.list(), db.list());
        Ok(())
    }

    #[test]
    fn stored_yaml_encrypts_values_only() -> anyhow::Result<()> {
        let passphrase = TEST_PASSPHRASE;

        let db = sample_db();
        let stored = db.to_stored_yaml(passphrase)?;

        assert!(stored.as_str().contains("secret_aaaaaaaaaaa"));
        assert!(stored.as_str().contains("BEGIN AGE ENCRYPTED FILE"));
        assert!(stored.as_str().contains('|'));
        assert!(!stored.as_str().contains("hunter2"));
        assert!(!stored.as_str().contains("token-abc"));
        assert!(!stored.as_str().contains("\\n"));

        let restored = Database::from_stored_yaml(&stored, passphrase)?;
        assert_eq!(restored.list(), db.list());
        Ok(())
    }

    #[test]
    fn stored_auto_accepts_yaml() -> anyhow::Result<()> {
        let passphrase = TEST_PASSPHRASE;
        let mut db = Database::new();
        db.insert(sid("secret_x0000000000"), api_key("y"));
        let yaml = db.to_stored_yaml(passphrase)?;

        assert_eq!(
            Database::from_stored_auto(yaml.as_str(), passphrase)?.list(),
            db.list()
        );
        Ok(())
    }

    #[test]
    fn to_stored_writes_yaml() -> anyhow::Result<()> {
        let mut db = Database::new();
        db.insert(sid("secret_a0000000000"), api_key("1"));
        let passphrase = TEST_PASSPHRASE;

        let yaml = db.to_stored(passphrase)?;
        assert!(yaml.as_str().contains("secrets:"));
        Ok(())
    }

    #[test]
    fn example_fixtures_roundtrip() -> anyhow::Result<()> {
        let fixtures = path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let passphrase = TEST_PASSPHRASE;

        let yaml = fs::read_to_string(fixtures.join("nook-projection.example.yaml"))?;

        assert!(yaml.as_str().contains("secrets:"));
        assert!(yaml.as_str().contains('|'));

        let from_yaml = Database::from_stored_yaml(&StoredVaultYaml::from(yaml), passphrase)?;
        let ids: Vec<_> = from_yaml
            .list()
            .into_iter()
            .map(|record| record.id.to_string())
            .collect();
        assert_eq!(
            ids,
            vec![
                "secret_aaaaaaaaaaa",
                "secret_bbbbbbbbbbb",
                "secret_ccccccccccc"
            ]
        );
        Ok(())
    }

    #[test]
    fn wrong_passphrase_fails() -> anyhow::Result<()> {
        const WRONG_PASSPHRASE: &str =
            "cafebabecafebabecafebabecafebabecafebabecafebabecafebabecafebabe";
        let db = sample_db();
        let stored_yaml = db.to_stored_yaml(TEST_PASSPHRASE)?;
        assert!(Database::from_stored_yaml(&stored_yaml, WRONG_PASSPHRASE).is_err());
        assert!(Database::from_stored_auto(stored_yaml.as_str(), WRONG_PASSPHRASE).is_err());
        Ok(())
    }

    #[test]
    fn both_stored_views_reject_a_document_without_sections() {
        let yaml = StoredVaultYaml::from("version: V2\ndata: []\n".to_owned());
        assert!(matches!(
            Database::from_stored_yaml(&yaml, TEST_PASSPHRASE),
            Err(DatabaseError::VaultFormat(
                VaultFormatError::YamlMissingSections
            ))
        ));
        let blob = StoredVaultBlob::Yaml(yaml);
        assert!(matches!(
            Database::from_stored(&blob, TEST_PASSPHRASE),
            Err(DatabaseError::VaultFormat(
                VaultFormatError::YamlMissingSections
            ))
        ));
    }

    #[test]
    fn empty_vault_roundtrip_yaml() -> anyhow::Result<()> {
        let db = Database::new();
        assert!(db.list().is_empty());

        let stored_yaml = db.to_stored_yaml(TEST_PASSPHRASE)?;

        assert!(
            Database::from_stored_yaml(&stored_yaml, TEST_PASSPHRASE)?
                .list()
                .is_empty()
        );
        assert!(
            Database::from_stored_auto(stored_yaml.as_str(), TEST_PASSPHRASE)?
                .list()
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn insert_overwrites_duplicate_key() -> anyhow::Result<()> {
        let mut db = Database::new();
        db.insert(sid("secret_site0000000"), api_key("old"));
        db.insert(sid("secret_site0000000"), api_key("new"));

        assert_eq!(db.list().len(), 1);
        assert_eq!(
            db.list().first().map(|item| &item.data),
            Some(&api_key("new"))
        );
        Ok(())
    }

    #[test]
    fn remove_returns_previous_value() -> anyhow::Result<()> {
        let mut db = sample_db();
        assert_eq!(
            match db.remove(&sid("secret_aaaaaaaaaaa")) {
                SecretRemoval::Removed(record) => record.data,
                SecretRemoval::AlreadyAbsent =>
                    return Err(io::Error::other("removed record must exist").into()),
            },
            api_key("hunter2")
        );
        assert_eq!(
            db.remove(&sid("secret_aaaaaaaaaaa")),
            SecretRemoval::AlreadyAbsent
        );
        assert_eq!(db.list().len(), 1);
        Ok(())
    }

    #[test]
    fn list_is_sorted_by_key() -> anyhow::Result<()> {
        let records = sample_db().list();
        let keys: Vec<&str> = records.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(keys, vec!["secret_aaaaaaaaaaa", "secret_ccccccccccc"]);
        Ok(())
    }

    #[test]
    fn unicode_and_special_characters_roundtrip() -> anyhow::Result<()> {
        let key = "secret_unicode0001";
        let value = "🔐 café.example.com パスワード \"quotes\" \\ backslash\nline2";
        let mut db = Database::new();
        db.insert(sid(key), api_key(value));

        let stored_yaml = db.to_stored_yaml(TEST_PASSPHRASE)?;
        let from_yaml = Database::from_stored_yaml(&stored_yaml, TEST_PASSPHRASE)?;
        let records = from_yaml.list();
        let record = records
            .first()
            .unwrap_or_else(|| panic!("database fixture must contain one item"));
        assert_eq!(record.id.as_str(), key);
        assert_eq!(record.data, api_key(value));
        Ok(())
    }

    #[test]
    fn empty_secret_value_roundtrip() -> anyhow::Result<()> {
        let mut db = Database::new();
        db.insert(sid("secret_empty-value"), api_key(""));

        let stored = db.to_stored_yaml(TEST_PASSPHRASE)?;
        let restored = Database::from_stored_yaml(&stored, TEST_PASSPHRASE)?;
        assert_eq!(
            restored.list().first().map(|item| &item.data),
            Some(&api_key(""))
        );
        Ok(())
    }

    #[test]
    fn mutate_through_stored_yaml_roundtrip() -> anyhow::Result<()> {
        let mut db = sample_db();
        db.insert(sid("secret_new-entry00"), api_key("added-later"));
        db.remove(&sid("secret_ccccccccccc"));

        let stored = db.to_stored_yaml(TEST_PASSPHRASE)?;
        let mut restored = Database::from_stored_yaml(&stored, TEST_PASSPHRASE)?;
        restored.insert(sid("secret_another0000"), api_key("value"));

        let keys: Vec<String> = restored
            .list()
            .into_iter()
            .map(|record| record.id.to_string())
            .collect();
        assert!(keys.contains(&"secret_aaaaaaaaaaa".to_owned()));
        assert!(keys.contains(&"secret_new-entry00".to_owned()));
        assert!(keys.contains(&"secret_another0000".to_owned()));
        assert!(!keys.contains(&"secret_ccccccccccc".to_owned()));
        Ok(())
    }

    #[test]
    fn multiline_secret_uses_yaml_block_scalar_not_escapes() -> anyhow::Result<()> {
        let mut db = Database::new();
        db.insert(
            sid("secret_bbbbbbbbbbb"),
            api_key("line-one\nline-two\nline-three"),
        );

        let stored = db.to_stored_yaml(TEST_PASSPHRASE)?;
        assert!(stored.as_str().contains('|'));
        assert!(!stored.as_str().contains("\\n"));

        let restored = Database::from_stored_yaml(&stored, TEST_PASSPHRASE)?;
        assert_eq!(
            restored
                .list()
                .first()
                .unwrap_or_else(|| panic!("database fixture must contain one item"))
                .data,
            api_key("line-one\nline-two\nline-three")
        );
        Ok(())
    }

    #[test]
    fn stored_records_from_armored_is_sorted_and_preserves_ciphertext() -> anyhow::Result<()> {
        use crate::VaultCrypto;
        use std::collections::HashMap;

        let crypto = VaultCrypto::new(&test_key()?)?;
        let mut armored = HashMap::new();
        armored.insert(
            sid("secret_z-last00000"),
            crypto.encrypt_value("z")?.as_str().to_owned(),
        );
        armored.insert(
            sid("secret_a-first0000"),
            crypto.encrypt_value("a")?.as_str().to_owned(),
        );

        let secret_types = HashMap::from([
            (sid("secret_z-last00000"), SecretType::ApiKey),
            (sid("secret_a-first0000"), SecretType::ApiKey),
        ]);
        let records = Database::stored_records_from_armored(&armored, &secret_types);
        assert_eq!(records.len(), 2);
        let first = records
            .first()
            .unwrap_or_else(|| panic!("record fixture must contain first item"));
        let second = records
            .get(1)
            .unwrap_or_else(|| panic!("record fixture must contain second item"));
        assert_eq!(first.key.as_str(), "secret_a-first0000");
        assert_eq!(second.key.as_str(), "secret_z-last00000");
        assert_ne!(first.value.as_str(), second.value.as_str());
        Ok(())
    }

    #[test]
    fn stored_records_from_armored_empty() -> anyhow::Result<()> {
        use std::collections::HashMap;

        assert!(Database::stored_records_from_armored(&HashMap::new(), &HashMap::new()).is_empty());
        Ok(())
    }

    #[test]
    fn stored_records_with_crypto_roundtrip() -> anyhow::Result<()> {
        use crate::VaultCrypto;

        let crypto = VaultCrypto::new(&test_key()?)?;
        let db = sample_db();
        let stored = db.to_stored_records_with_crypto(&crypto)?;
        let restored = Database::from_stored_records_with_crypto(&stored, &crypto)?;
        assert_eq!(restored.list(), db.list());
        Ok(())
    }

    #[test]
    fn stored_type_is_plaintext_and_selects_decrypted_payload() -> anyhow::Result<()> {
        let mut db = Database::new();
        db.insert(
            sid("secret_login-id000"),
            SecretValue::Login(crate::LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: "alice".to_owned(),
                password: "private-password".to_owned(),
                notes: String::new(),
            }),
        );

        let stored = db.to_stored_yaml(TEST_PASSPHRASE)?;
        assert!(stored.as_str().contains("kind: secret"));
        assert!(stored.as_str().contains("data: login"));
        assert!(!stored.as_str().contains("private-password"));
        assert_eq!(
            Database::from_stored_yaml(&stored, TEST_PASSPHRASE)?.list(),
            db.list()
        );
        Ok(())
    }

    #[test]
    fn typed_payload_yaml_preserves_multiline_notes() -> anyhow::Result<()> {
        let value = SecretValue::Login(crate::LoginSecret {
            website_url: "https://example.com".to_owned(),
            username: "alice".to_owned(),
            password: "secret".to_owned(),
            notes: "first line\nsecond line\nthird line".to_owned(),
        });

        let yaml = SecretPayloadYaml::try_from(&value)?;
        assert!(yaml.as_str().contains("notes: |-"));
        assert!(yaml.as_str().contains("  second line"));
        assert_eq!(SecretValue::from_yaml(SecretType::Login, &yaml)?, value);
        Ok(())
    }

    #[test]
    fn missing_or_mismatched_type_metadata_is_rejected() -> anyhow::Result<()> {
        let crypto = VaultCrypto::new(&test_key()?)?;
        let login_yaml = SecretPayloadYaml::try_from(&SecretValue::Login(crate::LoginSecret {
            website_url: "https://example.com".to_owned(),
            username: "alice".to_owned(),
            password: "secret".to_owned(),
            notes: String::new(),
        }))?;
        let ciphertext = crypto.encrypt_value(login_yaml.as_str())?;

        let missing = StoredSecretRecord {
            key: sid("secret_missing0000"),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from(ciphertext.clone()),
        };
        assert!(Database::from_stored_records_with_crypto(&[missing], &crypto).is_err());

        let mismatched = StoredSecretRecord {
            key: sid("secret_mismatched0"),
            secret_type: RecordTypeDeclarationV1::Secret(SecretType::SeedPhrase),
            value: StoredRecordPayload::from(ciphertext),
        };
        assert!(Database::from_stored_records_with_crypto(&[mismatched], &crypto).is_err());
        Ok(())
    }

    #[test]
    fn validate_before_insert_rejects_blank_label() -> anyhow::Result<()> {
        use crate::SecretId;

        assert!(SecretId::parse("   ").is_err());
        assert!(SecretValue::validate_secret_data("").is_err());
        Ok(())
    }
}
