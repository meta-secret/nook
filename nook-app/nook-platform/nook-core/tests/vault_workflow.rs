//! End-to-end vault workflows mirroring the WASM session save path.

use nook_core::{SecretPayloadYaml, SecretRecord, SecretRecordFilter, SessionError};
use std::io;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use nook_core::{
    AgeArmoredCiphertext, ApiKeySecret, Database, PasskeyRegistrationRequest, PasskeyRelyingParty,
    PasskeyUser, PasswordGenerationOptions, PlaintextSecretSession, RecordTypeDeclarationV1,
    ReplaceSecretInput, SecretId, SecretType, SecretValue, StoredSecretRecord, StoredVaultYaml,
    SymmetricKey, VaultCrypto, VaultFormatDocument, VaultMetaState, VaultRecordSet,
};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

const TEST_PASSPHRASE: &str = "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef";

fn sid(label: &str) -> SecretId {
    let mut hasher = DefaultHasher::new();
    label.hash(&mut hasher);
    let token = URL_SAFE_NO_PAD.encode(hasher.finish().to_be_bytes());
    SecretId::from_vault_record(&format!("secret_{token}"))
}

fn api_key(value: &str) -> SecretValue {
    SecretValue::ApiKey(ApiKeySecret {
        website_url: "https://example.com".to_owned(),
        key: value.to_owned(),
        expires_at: String::new(),
    })
}

fn test_key() -> anyhow::Result<SymmetricKey> {
    Ok(SymmetricKey::parse(TEST_PASSPHRASE)?)
}

fn sample_db() -> Database {
    let mut db = Database::new();
    db.insert(sid("github.com"), api_key("hunter2"));
    db.insert(sid("work-vpn"), api_key("token-abc"));
    db
}

fn passkey() -> anyhow::Result<SecretValue> {
    let request = PasskeyRegistrationRequest {
        origin: "https://login.example.com".to_owned(),
        challenge: URL_SAFE_NO_PAD.encode([1_u8; 32]),
        relying_party: PasskeyRelyingParty {
            id: "login.example.com".to_owned(),
            name: "Example".to_owned(),
        },
        user: PasskeyUser {
            id: URL_SAFE_NO_PAD.encode([2_u8; 32]),
            name: "alice@example.com".to_owned(),
            display_name: "Alice".to_owned(),
        },
        algorithms: vec![-7],
        exclude_credentials: Vec::new(),
        resident_key_required: true,
        user_verification: nook_core::PasskeyUserVerification::Required,
    };
    let mut passkey = request
        .prepare(&[])
        .and_then(nook_core::CheckedPasskeyRegistration::generate)?
        .credential;
    passkey.signature_count = 7.into();
    Ok(SecretValue::Passkey(passkey))
}

#[derive(Default)]
struct ArmoredCache {
    rows: HashMap<SecretId, (SecretType, AgeArmoredCiphertext)>,
}

impl TryFrom<&[StoredSecretRecord]> for ArmoredCache {
    type Error = anyhow::Error;

    fn try_from(records: &[StoredSecretRecord]) -> anyhow::Result<Self> {
        let mut rows = HashMap::with_capacity(records.len());
        for record in records {
            let RecordTypeDeclarationV1::Secret(kind) = record.secret_type else {
                anyhow::bail!("expected a declared user record");
            };
            rows.insert(
                record.key.clone(),
                (kind, AgeArmoredCiphertext::try_from(&record.value)?),
            );
        }
        Ok(Self { rows })
    }
}

impl ArmoredCache {
    fn encrypt(db: &Database, crypto: &VaultCrypto) -> anyhow::Result<Self> {
        Self::try_from(db.to_stored_records_with_crypto(crypto)?.as_slice())
    }

    fn save(&self) -> anyhow::Result<StoredVaultYaml> {
        let records = Database::stored_records_from_armored(&self.rows);
        Ok(VaultRecordSet::serialize_yaml(&records)?)
    }

    fn load(yaml: &StoredVaultYaml, crypto: &VaultCrypto) -> anyhow::Result<(Database, Self)> {
        let records = VaultFormatDocument::from(yaml).deserialize_yaml()?;
        let db = Database::from_stored_records_with_crypto(&records, crypto)?;
        Ok((db, Self::try_from(records.as_slice())?))
    }

    fn put_api_key(
        &mut self,
        crypto: &VaultCrypto,
        id: SecretId,
        value: &str,
    ) -> anyhow::Result<()> {
        let ciphertext = crypto.encrypt_value(SecretPayloadYaml::try_from(&api_key(value))?)?;
        self.rows.insert(id, (SecretType::ApiKey, ciphertext));
        Ok(())
    }
}

#[test]
fn passkey_round_trips_through_encrypted_vault_storage() -> anyhow::Result<()> {
    let crypto = VaultCrypto::new(&test_key()?)?;
    let mut database = Database::new();
    let expected = passkey()?;
    database.insert(sid("passkey-example"), expected.clone());

    let stored = database.to_stored_records_with_crypto(&crypto)?;
    assert_eq!(
        stored
            .first()
            .unwrap_or_else(|| panic!("stored fixture must contain one record"))
            .secret_type,
        RecordTypeDeclarationV1::Secret(SecretType::Passkey)
    );
    let stored_record = stored
        .first()
        .unwrap_or_else(|| panic!("stored fixture must contain one record"));
    assert!(!stored_record.value.as_str().contains("alice@example.com"));
    assert!(!stored_record.value.as_str().contains("login.example.com"));

    let yaml = VaultRecordSet::serialize_yaml(&stored)?;
    let parsed = VaultFormatDocument::from(&yaml).deserialize_yaml()?;
    let restored = Database::from_stored_records_with_crypto(&parsed, &crypto)?;

    assert_eq!(
        restored
            .list()
            .iter()
            .find(|record| record.id == sid("passkey-example"))
            .ok_or_else(|| io::Error::other("passkey record must exist"))?
            .data,
        expected
    );
    Ok(())
}

#[test]
fn incremental_add_secret_matches_full_reencrypt() -> anyhow::Result<()> {
    let crypto = VaultCrypto::new(&test_key()?)?;
    let db = sample_db();
    let mut armored = ArmoredCache::encrypt(&db, &crypto)?;

    assert!(SecretId::parse("  secret_SMypl8K0w9Y  ").is_err());
    let label = SecretId::parse("secret_SMypl8K0w9Y")?;
    SecretValue::validate_secret_data("generated-secret")?;
    armored.put_api_key(&crypto, label.clone(), "generated-secret")?;

    let yaml = armored.save()?;
    let (restored, reloaded_armored) = ArmoredCache::load(&yaml, &crypto)?;

    assert_eq!(restored.list().len(), 3);
    assert_eq!(
        restored
            .list()
            .iter()
            .find(|r| r.id == label)
            .ok_or_else(|| io::Error::other("added record must exist"))?
            .data,
        api_key("generated-secret")
    );
    assert_eq!(armored.rows.len(), reloaded_armored.rows.len());
    Ok(())
}

struct ReplacementSession {
    db: Database,
    state: VaultMetaState,
    crypto: VaultCrypto,
}

impl ReplacementSession {
    const PREVIOUS: &str = "secret_aaaaaaaaaaa";
    const REPLACEMENT: &str = "secret_bbbbbbbbbbb";

    fn load(db: Database) -> anyhow::Result<Self> {
        let crypto = VaultCrypto::new(&test_key()?)?;
        let state =
            VaultMetaState::try_from(db.to_stored_records_with_crypto(&crypto)?.as_slice())?;
        Ok(Self { db, state, crypto })
    }

    fn replace(&mut self, old_id: &str) -> Result<(), SessionError> {
        PlaintextSecretSession {
            database: &mut self.db,
            state: &mut self.state,
            crypto: &self.crypto,
        }
        .replace(&ReplaceSecretInput {
            old_id,
            new_id: Self::REPLACEMENT,
            secret_type: SecretType::ApiKey,
            data_yaml: &SecretPayloadYaml::try_from(&api_key("new-token"))?,
        })
    }
}

#[test]
fn incremental_replace_secret_swaps_id_and_updates_armored_cache() -> anyhow::Result<()> {
    let mut db = Database::new();
    db.insert(
        SecretId::parse(ReplacementSession::PREVIOUS)?,
        api_key("hunter2"),
    );
    let mut session = ReplacementSession::load(db)?;
    session.replace(ReplacementSession::PREVIOUS)?;
    let restored = Database::from_stored_records_with_crypto(
        &session.state.to_stored_records()?,
        &session.crypto,
    )?;
    for database in [&session.db, &restored] {
        let records = database.list();
        let [item] = records.as_slice() else {
            anyhow::bail!("replacement must leave exactly one row");
        };
        assert_eq!(item.id, SecretId::parse(ReplacementSession::REPLACEMENT)?);
        assert_eq!(item.data, api_key("new-token"));
    }
    assert!(
        !session
            .state
            .secrets
            .contains_key(&SecretId::parse(ReplacementSession::PREVIOUS)?)
    );
    assert!(matches!(
        session
            .state
            .secrets
            .get(&SecretId::parse(ReplacementSession::REPLACEMENT)?),
        Some((SecretType::ApiKey, _))
    ));
    Ok(())
}

#[test]
fn rejected_replacement_preserves_the_original_rows_and_armor() -> anyhow::Result<()> {
    let mut db = Database::new();
    db.insert(SecretId::parse(ReplacementSession::PREVIOUS)?, api_key("a"));
    db.insert(
        SecretId::parse(ReplacementSession::REPLACEMENT)?,
        api_key("b"),
    );
    let mut session = ReplacementSession::load(db)?;
    let original = session.state.clone();
    let before = session.db.list();
    let absent = "secret_ccccccccccc";
    assert!(
        matches!(session.replace(absent), Err(SessionError::SecretNotFound { id }) if id == SecretId::parse(absent)?)
    );
    assert!(
        matches!(session.replace(ReplacementSession::PREVIOUS), Err(SessionError::SecretAlreadyExists { id }) if id == SecretId::parse(ReplacementSession::REPLACEMENT)?)
    );
    assert_eq!(before, session.db.list());
    assert_eq!(session.state, original);
    Ok(())
}

#[test]
fn incremental_update_secret_replaces_armored_entry() -> anyhow::Result<()> {
    let crypto = VaultCrypto::new(&test_key()?)?;
    let mut armored = ArmoredCache::encrypt(&sample_db(), &crypto)?;
    let old = armored
        .rows
        .get(&sid("github.com"))
        .ok_or_else(|| io::Error::other("GitHub fixture must exist"))?
        .clone();

    armored.put_api_key(&crypto, sid("github.com"), "new-password")?;
    assert_ne!(
        armored
            .rows
            .get(&sid("github.com"))
            .ok_or_else(|| io::Error::other("updated armor must exist"))?,
        &old
    );

    let yaml = armored.save()?;
    let (restored, _) = ArmoredCache::load(&yaml, &crypto)?;
    assert_eq!(
        restored
            .list()
            .iter()
            .find(|r| r.id == sid("github.com"))
            .ok_or_else(|| io::Error::other("updated record must exist"))?
            .data,
        api_key("new-password")
    );
    Ok(())
}

#[test]
fn generated_password_can_be_stored_and_reloaded() -> anyhow::Result<()> {
    let crypto = VaultCrypto::new(&test_key()?)?;
    let password = PasswordGenerationOptions::generate(PasswordGenerationOptions {
        length: 20.into(),
        lowercase: nook_core::PasswordCharacterSet::Included,
        uppercase: nook_core::PasswordCharacterSet::Included,
        numbers: nook_core::PasswordCharacterSet::Included,
        symbols: nook_core::PasswordCharacterSet::Included,
    })?;

    let expected = SecretValue::ApiKey(password.apply_to_api_key(ApiKeySecret {
        website_url: "https://example.com".to_owned(),
        key: String::new(),
        expires_at: String::new(),
    }));
    let mut database = Database::new();
    database.insert(sid("generated"), expected.clone());
    let yaml = ArmoredCache::encrypt(&database, &crypto)?.save()?;
    let (restored, _) = ArmoredCache::load(&yaml, &crypto)?;
    assert_eq!(
        restored.list().first().map(|item| &item.data),
        Some(&expected)
    );
    Ok(())
}

#[test]
fn filter_secrets_on_loaded_vault() -> anyhow::Result<()> {
    let crypto = VaultCrypto::new(&test_key()?)?;
    let yaml = ArmoredCache::encrypt(&sample_db(), &crypto)?.save()?;
    let (db, _) = ArmoredCache::load(&yaml, &crypto)?;
    let records = db.list();

    assert_eq!(
        SecretRecord::filter_secrets(SecretRecordFilter {
            records: &records,
            query: sid("github.com").as_str()
        })
        .len(),
        1
    );
    assert_eq!(
        SecretRecord::filter_secrets(SecretRecordFilter {
            records: &records,
            query: sid("work-vpn").as_str()
        })
        .len(),
        1
    );
    assert!(
        SecretRecord::filter_secrets(SecretRecordFilter {
            records: &records,
            query: "missing"
        })
        .is_empty()
    );
    assert_eq!(
        SecretRecord::filter_secrets(SecretRecordFilter {
            records: &records,
            query: ""
        }),
        records
    );
    Ok(())
}

#[test]
fn yaml_vault_survives_add_delete_add_cycle() -> anyhow::Result<()> {
    let crypto = VaultCrypto::new(&test_key()?)?;
    let mut armored = ArmoredCache::encrypt(&sample_db(), &crypto)?;

    armored.rows.remove(&sid("work-vpn"));
    armored.put_api_key(&crypto, sid("staging"), "stage-pass")?;
    let mid = armored.save()?;
    let (mid_db, mut mid_armored) = ArmoredCache::load(&mid, &crypto)?;
    assert_eq!(mid_db.list().len(), 2);

    mid_armored.rows.remove(&sid("staging"));
    mid_armored.put_api_key(&crypto, sid("prod"), "prod-pass")?;
    let final_yaml = mid_armored.save()?;
    let (final_db, _) = ArmoredCache::load(&final_yaml, &crypto)?;

    let records = final_db.list();
    let keys = records.iter().map(|record| &record.id).collect::<Vec<_>>();
    assert_eq!(keys, vec![&sid("github.com"), &sid("prod")]);
    Ok(())
}

#[test]
fn stored_records_from_armored_matches_serialize_order() -> anyhow::Result<()> {
    let crypto = VaultCrypto::new(&test_key()?)?;
    let armored = ArmoredCache::encrypt(&sample_db(), &crypto)?;
    let records = Database::stored_records_from_armored(&armored.rows);

    let first = records
        .first()
        .unwrap_or_else(|| panic!("record fixture must contain first record"));
    let second = records
        .get(1)
        .unwrap_or_else(|| panic!("record fixture must contain second record"));
    assert_eq!(first.key, sid("github.com"));
    assert_eq!(second.key, sid("work-vpn"));
    assert_ne!(first.value, second.value);
    assert!(first.value.as_str().contains("BEGIN AGE ENCRYPTED FILE"));
    Ok(())
}
