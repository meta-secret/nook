//! End-to-end vault workflows mirroring the WASM session save path.

use nook_core::{SecretRecord, SecretRecordFilter, SessionError};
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

type ArmoredCache = HashMap<SecretId, (SecretType, AgeArmoredCiphertext)>;

fn encrypted_api_key(
    crypto: &VaultCrypto,
    value: &str,
) -> anyhow::Result<(SecretType, AgeArmoredCiphertext)> {
    Ok((
        SecretType::ApiKey,
        crypto.encrypt_value(api_key(value).to_yaml()?)?,
    ))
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

fn armored_cache(records: &[StoredSecretRecord]) -> anyhow::Result<ArmoredCache> {
    let mut armored = HashMap::with_capacity(records.len());
    for record in records {
        let RecordTypeDeclarationV1::Secret(kind) = record.secret_type else {
            anyhow::bail!("expected a declared user record");
        };
        armored.insert(
            record.key.clone(),
            (kind, AgeArmoredCiphertext::try_from(&record.value)?),
        );
    }
    Ok(armored)
}

fn armored_cache_from_db(db: &Database, crypto: &VaultCrypto) -> anyhow::Result<ArmoredCache> {
    armored_cache(&db.to_stored_records_with_crypto(crypto)?)
}

fn save_armored_cache(armored: &ArmoredCache) -> anyhow::Result<StoredVaultYaml> {
    let records = Database::stored_records_from_armored(armored);
    Ok(VaultRecordSet::serialize_yaml(&records)?)
}

fn load_vault(
    yaml: &StoredVaultYaml,
    crypto: &VaultCrypto,
) -> anyhow::Result<(Database, ArmoredCache)> {
    let records = VaultFormatDocument::from(yaml).deserialize_yaml()?;
    let db = Database::from_stored_records_with_crypto(&records, crypto)?;
    Ok((db, armored_cache(&records)?))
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
    let mut armored = armored_cache_from_db(&db, &crypto)?;

    assert!(SecretId::parse("  secret_SMypl8K0w9Y  ").is_err());
    let label = SecretId::parse("secret_SMypl8K0w9Y")?;
    SecretValue::validate_secret_data("generated-secret")?;
    armored.insert(
        label.clone(),
        encrypted_api_key(&crypto, "generated-secret")?,
    );

    let yaml = save_armored_cache(&armored)?;
    let (restored, reloaded_armored) = load_vault(&yaml, &crypto)?;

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
    assert_eq!(armored.len(), reloaded_armored.len());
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
            VaultMetaState::from_stored_records(&db.to_stored_records_with_crypto(&crypto)?)?;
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
            data_yaml: &api_key("new-token").to_yaml()?,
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
        &session.state.to_stored_records(),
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
    let mut armored = armored_cache_from_db(&sample_db(), &crypto)?;
    let old = armored
        .get(&sid("github.com"))
        .ok_or_else(|| io::Error::other("GitHub fixture must exist"))?
        .clone();

    armored.insert(
        sid("github.com"),
        encrypted_api_key(&crypto, "new-password")?,
    );
    assert_ne!(
        armored
            .get(&sid("github.com"))
            .ok_or_else(|| io::Error::other("updated armor must exist"))?,
        &old
    );

    let yaml = save_armored_cache(&armored)?;
    let (restored, _) = load_vault(&yaml, &crypto)?;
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
    let yaml = save_armored_cache(&armored_cache_from_db(&database, &crypto)?)?;
    let (restored, _) = load_vault(&yaml, &crypto)?;
    assert_eq!(
        restored.list().first().map(|item| &item.data),
        Some(&expected)
    );
    Ok(())
}

#[test]
fn filter_secrets_on_loaded_vault() -> anyhow::Result<()> {
    let crypto = VaultCrypto::new(&test_key()?)?;
    let yaml = save_armored_cache(&armored_cache_from_db(&sample_db(), &crypto)?)?;
    let (db, _) = load_vault(&yaml, &crypto)?;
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
    let mut armored = armored_cache_from_db(&sample_db(), &crypto)?;

    armored.remove(&sid("work-vpn"));
    armored.insert(sid("staging"), encrypted_api_key(&crypto, "stage-pass")?);
    let mid = save_armored_cache(&armored)?;
    let (mid_db, mut mid_armored) = load_vault(&mid, &crypto)?;
    assert_eq!(mid_db.list().len(), 2);

    mid_armored.remove(&sid("staging"));
    mid_armored.insert(sid("prod"), encrypted_api_key(&crypto, "prod-pass")?);
    let final_yaml = save_armored_cache(&mid_armored)?;
    let (final_db, _) = load_vault(&final_yaml, &crypto)?;

    let records = final_db.list();
    let keys = records.iter().map(|record| &record.id).collect::<Vec<_>>();
    assert_eq!(keys, vec![&sid("github.com"), &sid("prod")]);
    Ok(())
}

#[test]
fn stored_records_from_armored_matches_serialize_order() -> anyhow::Result<()> {
    let crypto = VaultCrypto::new(&test_key()?)?;
    let armored = armored_cache_from_db(&sample_db(), &crypto)?;
    let records = Database::stored_records_from_armored(&armored);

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
