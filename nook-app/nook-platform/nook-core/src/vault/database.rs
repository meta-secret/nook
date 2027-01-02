//! In-memory session: the plaintext `Database` and its (en|de)cryption paths.
//!
//! The `Database` is a sorted map of `(id → SecretRecord)`. It is the only
//! place where plaintext user secrets ever live in the wasm-side session.
//! YAML storage enters and leaves through this struct, so encryption boundaries
//! stay localised.

use crate::AgeArmoredCiphertext;
use crate::RecordTypeDeclarationV1;
use crate::{SecretId, VaultMetaRecord, vault_format};

use crate::errors::{DatabaseError, DatabaseResult, VaultFormatError, VaultRecordError};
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

pub(crate) enum SecretPresence {
    Present,
    Missing,
}

/// Only declared user rows reach decryption. Finish classification of the
/// complete input before touching the first ciphertext.
struct EncryptedSecret {
    id: SecretId,
    kind: SecretType,
    payload: StoredRecordPayload,
}

struct ClassifiedSecrets(Vec<EncryptedSecret>);

impl TryFrom<&[StoredSecretRecord]> for ClassifiedSecrets {
    type Error = DatabaseError;

    fn try_from(records: &[StoredSecretRecord]) -> DatabaseResult<Self> {
        let mut secrets = Vec::new();
        for record in records {
            let row = VaultMetaRecord::try_from(record)
                .map_err(VaultRecordError::from)
                .map_err(VaultFormatError::from)?;
            match row {
                VaultMetaRecord::Secret(id, kind, payload) => {
                    secrets.push(EncryptedSecret { id, kind, payload });
                }
                VaultMetaRecord::Auth(..)
                | VaultMetaRecord::Join(..)
                | VaultMetaRecord::Member(..)
                | VaultMetaRecord::SentinelShare(..) => {}
            }
        }
        Ok(Self(secrets))
    }
}

impl ClassifiedSecrets {
    fn decrypt(self, crypto: &VaultCrypto) -> DatabaseResult<Database> {
        // Dropping an incomplete database clears every value it already owns.
        let mut database = Database::new();
        for secret in self.0 {
            let ciphertext = AgeArmoredCiphertext::try_from(&secret.payload)?;
            let decrypted = crypto.decrypt_value(&ciphertext)?;
            let value = SecretValue::from_yaml_str(secret.kind, decrypted.as_str())?;
            database.insert(secret.id, value);
        }
        Ok(database)
    }
}

impl Database {
    /// Check replacement eligibility without copying plaintext records.
    pub(crate) fn presence(&self, id: &SecretId) -> SecretPresence {
        match self.records.get(id) {
            Some(_) => SecretPresence::Present,
            None => SecretPresence::Missing,
        }
    }

    #[must_use]
    pub fn new() -> Self {
        Self {
            records: HashMap::new(),
        }
    }

    pub fn from_stored(stored: &StoredVaultBlob, passphrase: &str) -> DatabaseResult<Self> {
        let StoredVaultBlob::Yaml(yaml) = stored;
        Self::from_stored_yaml(yaml, passphrase)
    }

    pub fn from_stored_auto(stored: &str, passphrase: &str) -> DatabaseResult<Self> {
        let records = vault_format::VaultFormatDocument::from(stored).read_records()?;
        Self::from_stored_records(&records, passphrase)
    }

    pub fn from_stored_yaml(
        stored_yaml: &StoredVaultYaml,
        passphrase: &str,
    ) -> DatabaseResult<Self> {
        let records = vault_format::VaultFormatDocument::from(stored_yaml).deserialize_yaml()?;
        Self::from_stored_records(&records, passphrase)
    }

    pub fn to_stored(&self, passphrase: &str) -> DatabaseResult<StoredVaultBlob> {
        self.to_stored_yaml(passphrase).map(StoredVaultBlob::Yaml)
    }

    pub fn to_stored_yaml(&self, passphrase: &str) -> DatabaseResult<StoredVaultYaml> {
        let records = self.to_stored_records(passphrase)?;
        Ok(vault_format::VaultRecordSet::serialize_yaml(&records)?)
    }

    pub fn insert(&mut self, id: SecretId, data: SecretValue) {
        self.records.insert(id.clone(), SecretRecord { id, data });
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
        ClassifiedSecrets::try_from(stored_records)?.decrypt(crypto)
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
                secret_type: RecordTypeDeclarationV1::Secret(SecretType::from(&record.data)),
                value: StoredRecordPayload::from(crypto.encrypt_value(&yaml)?),
            });
        }
        Ok(stored_records)
    }

    /// Build sorted stored records from an armored-value cache (no encryption).
    #[must_use]
    pub fn stored_records_from_armored(
        armored: &HashMap<SecretId, (SecretType, AgeArmoredCiphertext)>,
    ) -> Vec<StoredSecretRecord> {
        let mut rows: Vec<_> = armored.iter().collect();
        rows.sort_by_key(|(key, _)| *key);
        rows.into_iter()
            .map(|(key, (kind, ciphertext))| StoredSecretRecord {
                key: key.clone(),
                secret_type: RecordTypeDeclarationV1::Secret(*kind),
                value: StoredRecordPayload::from(ciphertext.clone()),
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unnecessary_wraps)]
mod tests {
    use crate::{SecretPayloadYaml, StoredVaultBlob, StoredVaultYaml, SymmetricKey, VaultCrypto};

    use std::io;

    use super::{Database, SecretRemoval};
    use crate::errors::{DatabaseError, VaultFormatError};
    use crate::secret_types::StoredRecordPayload;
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
        assert_eq!(database.records.len(), 1);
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
        db.insert(sid("secret_ccccccccccc"), api_key("token-abc"));
        db.insert(sid("secret_aaaaaaaaaaa"), api_key("hunter2"));
        db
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
        let records = restored.list();
        assert_eq!(records, db.list());
        assert_eq!(
            records.iter().map(|record| &record.id).collect::<Vec<_>>(),
            [&sid("secret_aaaaaaaaaaa"), &sid("secret_ccccccccccc")]
        );
        Ok(())
    }

    #[test]
    fn stored_auto_accepts_yaml() -> anyhow::Result<()> {
        let passphrase = TEST_PASSPHRASE;
        let mut db = Database::new();
        db.insert(sid("secret_x0000000000"), api_key("y"));
        let yaml = db.to_stored(passphrase)?;
        assert!(yaml.as_str().contains("secrets:"));
        assert_eq!(Database::from_stored(&yaml, passphrase)?.list(), db.list());

        assert_eq!(
            Database::from_stored_auto(yaml.as_str(), passphrase)?.list(),
            db.list()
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
    fn stored_records_from_armored_empty() -> anyhow::Result<()> {
        use std::collections::HashMap;

        assert!(Database::stored_records_from_armored(&HashMap::new()).is_empty());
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
}
