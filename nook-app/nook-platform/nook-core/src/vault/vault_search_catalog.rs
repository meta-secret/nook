//! Unlocked in-memory projection used for fast list/search.
//!
//! Canonical secret payloads remain encrypted. This derived catalog contains only
//! [`SecretListItem`] data while the vault is unlocked. Persistence is split into
//! independently encrypted buckets by the WASM adapter, so a 10,000-item search
//! avoids per-query decryption without exposing searchable metadata at rest.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::errors::{
    SearchCatalogError, SearchCatalogSerializationError, SessionError, VaultResult,
};
use crate::{
    AgeArmoredCiphertext, MAX_SECRET_PAGE_SIZE, SecretId, SecretListItem, SecretPage, SecretType,
    SecretTypeFilter, SecretValue, StoredRecordPayload, SymmetricKey, VaultCrypto,
    VaultSecretSession,
};
use hmac::Mac;
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::hash::BuildHasher;
use zeroize::Zeroizing;

mod login_accounts;
pub use login_accounts::{LoginAccountMetadata, LoginAccountUsername, LoginAccountWebsiteUrl};
mod site_secrets;
pub use site_secrets::SiteSecretOrigin;
mod transfer;
pub use transfer::{
    EncodedSearchCatalogHint, EncryptedSearchCatalogBucket, PublishedSearchCatalogHintRequest,
    SearchCatalogHintAdmitRequest, SearchCatalogHintContext, SearchCatalogHintSignRequest,
    SignedSearchCatalogHint,
};

const SEARCH_CATALOG_VERSION: u8 = 2;
const PAYLOAD_DIGEST_BYTES: usize = 16;
const SEARCH_CATALOG_INTEGRITY_DOMAIN: &[u8] = b"nook/secret-search-catalog/v1\0";
pub const SECRET_SEARCH_CATALOG_BUCKET_COUNT: u8 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
struct SecretSearchCatalogPayloadDigest([u8; PAYLOAD_DIGEST_BYTES]);

impl From<[u8; PAYLOAD_DIGEST_BYTES]> for SecretSearchCatalogPayloadDigest {
    fn from(value: [u8; PAYLOAD_DIGEST_BYTES]) -> Self {
        Self(value)
    }
}

impl SecretSearchCatalogPayloadDigest {
    fn as_bytes(self) -> [u8; PAYLOAD_DIGEST_BYTES] {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
struct SecretSearchCatalogIntegrityTag(String);

impl SecretSearchCatalogIntegrityTag {
    fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SecretSearchCatalogEntry {
    payload_digest: SecretSearchCatalogPayloadDigest,
    item: SecretListItem,
    integrity_tag: SecretSearchCatalogIntegrityTag,
    #[serde(skip)]
    normalized_search_text: SecretString,
}

struct SecretSearchCatalogEntryRequest<'a> {
    payload_digest: SecretSearchCatalogPayloadDigest,
    item: SecretListItem,
    integrity_key: &'a SymmetricKey,
}

struct SecretSearchCatalogIntegrityTagRequest<'a> {
    payload_digest: SecretSearchCatalogPayloadDigest,
    item: &'a SecretListItem,
    integrity_key: &'a SymmetricKey,
}

impl SecretSearchCatalogEntry {
    fn new(request: SecretSearchCatalogEntryRequest<'_>) -> VaultResult<Self> {
        let SecretSearchCatalogEntryRequest {
            payload_digest,
            item,
            integrity_key,
        } = request;
        let normalized_search_text = SecretString::from(item.normalized_search_text());
        let integrity_request = SecretSearchCatalogIntegrityTagRequest {
            payload_digest,
            item: &item,
            integrity_key,
        };
        let integrity_tag = Self::integrity_tag(&integrity_request)?;
        Ok(Self {
            payload_digest,
            item,
            integrity_tag,
            normalized_search_text,
        })
    }

    fn has_valid_integrity(&self, integrity_key: &SymmetricKey) -> bool {
        let Ok(tag) = hex::decode(self.integrity_tag.as_str()) else {
            return false;
        };
        let Ok(item_json) = serde_json::to_vec(&self.item).map(Zeroizing::new) else {
            return false;
        };
        let Ok(mut mac) = integrity_key.hmac_sha256() else {
            return false;
        };
        mac.update(SEARCH_CATALOG_INTEGRITY_DOMAIN);
        mac.update(&self.payload_digest.as_bytes());
        mac.update(&item_json);
        mac.verify_slice(&tag).is_ok()
    }

    fn restore_search_text(&mut self) {
        self.normalized_search_text = SecretString::from(self.item.normalized_search_text());
    }

    fn payload_digest(payload: &str) -> SecretSearchCatalogPayloadDigest {
        let digest = Sha256::digest(payload.as_bytes());
        let mut truncated = [0_u8; PAYLOAD_DIGEST_BYTES];
        for (target, source) in truncated.iter_mut().zip(digest) {
            *target = source;
        }
        truncated.into()
    }

    fn integrity_tag(
        request: &SecretSearchCatalogIntegrityTagRequest<'_>,
    ) -> VaultResult<SecretSearchCatalogIntegrityTag> {
        let item_json = serde_json::to_vec(request.item)
            .map(Zeroizing::new)
            .map_err(SearchCatalogSerializationError::Json)
            .map_err(SessionError::from)?;
        let mut mac = request
            .integrity_key
            .hmac_sha256()
            .map_err(SearchCatalogError::IntegrityKey)
            .map_err(SessionError::from)?;
        mac.update(SEARCH_CATALOG_INTEGRITY_DOMAIN);
        mac.update(&request.payload_digest.as_bytes());
        mac.update(&item_json);
        Ok(SecretSearchCatalogIntegrityTag(hex::encode(
            mac.finalize().into_bytes(),
        )))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretSearchCatalog {
    version: u8,
    entries: BTreeMap<SecretId, SecretSearchCatalogEntry>,
}

/// Metadata projected from the same value that produced a new canonical ciphertext.
pub struct ImportedSearchCatalogRow {
    item: SecretListItem,
    payload_digest: SecretSearchCatalogPayloadDigest,
}

#[derive(Clone, Copy)]
pub struct ImportedSearchCatalogRowSource<'a> {
    pub id: &'a SecretId,
    pub value: &'a SecretValue,
    pub ciphertext: &'a AgeArmoredCiphertext,
}

impl From<ImportedSearchCatalogRowSource<'_>> for ImportedSearchCatalogRow {
    fn from(source: ImportedSearchCatalogRowSource<'_>) -> Self {
        Self {
            item: source.value.list_item_for_id(source.id),
            payload_digest: SecretSearchCatalogEntry::payload_digest(source.ciphertext.as_str()),
        }
    }
}

pub struct ImportedSearchCatalogRows<'a, S: BuildHasher> {
    pub rows: Vec<ImportedSearchCatalogRow>,
    pub live: &'a HashMap<SecretId, (SecretType, StoredRecordPayload), S>,
    pub integrity_key: &'a SymmetricKey,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SecretSearchCatalogBucketV1 {
    version: u8,
    bucket: u8,
    entries: BTreeMap<SecretId, SecretSearchCatalogEntry>,
}

impl Versioned for SecretSearchCatalogBucketV1 {
    type Family = SecretSearchCatalogBucketVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub(crate) type SecretSearchCatalogBucket = Current<SecretSearchCatalogBucketVersions>;

pub(crate) enum SecretSearchCatalogBucketVersions {
    V1(SecretSearchCatalogBucketV1),
}

impl VersionFamily for SecretSearchCatalogBucketVersions {
    type Current = SecretSearchCatalogBucketV1;
    const ID: ObjectId = ObjectId::SecretSearchCatalogBucket;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(value) = self;
        value
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SecretSearchCatalogChangeCount(usize);

impl From<usize> for SecretSearchCatalogChangeCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<SecretSearchCatalogChangeCount> for usize {
    fn from(value: SecretSearchCatalogChangeCount) -> Self {
        value.0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct SecretSearchCatalogBucketMask(u64);

impl SecretSearchCatalogBucketMask {
    fn for_bucket(bucket: crate::SecretSearchCatalogBucket) -> Self {
        Self(1_u64 << u8::from(bucket))
    }

    fn contains(self, bucket: crate::SecretSearchCatalogBucket) -> bool {
        self.0 & Self::for_bucket(bucket).0 != 0
    }

    fn union_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SecretSearchCatalogReconcile {
    pub added: SecretSearchCatalogChangeCount,
    pub updated: SecretSearchCatalogChangeCount,
    pub removed: SecretSearchCatalogChangeCount,
    changed_bucket_mask: SecretSearchCatalogBucketMask,
}

impl SecretSearchCatalogReconcile {
    #[must_use]
    pub fn changed(self) -> bool {
        self.added.0 > 0 || self.updated.0 > 0 || self.removed.0 > 0
    }

    pub fn changed_buckets(self) -> impl Iterator<Item = crate::SecretSearchCatalogBucket> {
        (0..SECRET_SEARCH_CATALOG_BUCKET_COUNT)
            .map(crate::SecretSearchCatalogBucket::from)
            .filter(move |bucket| self.changed_bucket_mask.contains(*bucket))
    }
}

impl Default for SecretSearchCatalog {
    fn default() -> Self {
        Self {
            version: SEARCH_CATALOG_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

impl SecretSearchCatalog {
    /// Build a sparse catalog using only rows whose exact ciphertext committed.
    pub fn from_imported_rows<S: BuildHasher>(
        request: ImportedSearchCatalogRows<'_, S>,
    ) -> VaultResult<Self> {
        let mut catalog = Self::default();
        for row in request.rows {
            if let Some((secret_type, payload)) = request.live.get(&row.item.id)
                && *secret_type == SecretType::from(&row.item)
                && SecretSearchCatalogEntry::payload_digest(payload.as_str()) == row.payload_digest
            {
                let id = row.item.id.clone();
                let entry = SecretSearchCatalogEntry::new(SecretSearchCatalogEntryRequest {
                    payload_digest: row.payload_digest,
                    item: row.item,
                    integrity_key: request.integrity_key,
                })?;
                catalog.entries.insert(id, entry);
            }
        }
        Ok(catalog)
    }

    fn bucket_for(id: &SecretId) -> crate::SecretSearchCatalogBucket {
        let digest: [u8; 32] = Sha256::digest(id.as_str().as_bytes()).into();
        let [first, ..] = digest;
        (first % SECRET_SEARCH_CATALOG_BUCKET_COUNT).into()
    }

    fn bucket_mask_for(id: &SecretId) -> SecretSearchCatalogBucketMask {
        SecretSearchCatalogBucketMask::for_bucket(Self::bucket_for(id))
    }

    /// Restore one authenticated plaintext bucket after the adapter decrypts it.
    pub fn restore_bucket_json(
        &mut self,
        expected_bucket: crate::SecretSearchCatalogBucket,
        json: &str,
    ) -> VaultResult<()> {
        if u8::from(expected_bucket) >= SECRET_SEARCH_CATALOG_BUCKET_COUNT {
            return Err(
                SessionError::from(SearchCatalogError::BucketOutOfRange(expected_bucket)).into(),
            );
        }
        let stored: SecretSearchCatalogBucketV1 = serde_json::from_str(json)
            .map_err(|error| SearchCatalogError::BucketData(error.into()))
            .map_err(SessionError::from)?;
        // The original encrypted bucket uses a single byte as its discriminator.
        let source = match ObjectVersion::try_from(u32::from(stored.version)) {
            Ok(SecretSearchCatalogBucketV1::VERSION) => {
                SecretSearchCatalogBucketVersions::V1(stored)
            }
            Err(error) => {
                return Err(SessionError::from(SearchCatalogError::ZeroVersion(error)).into());
            }
            Ok(_) => {
                return Err(SessionError::from(SearchCatalogError::UnsupportedVersion).into());
            }
        };
        let mut bucket = source.curr();
        if bucket.bucket != u8::from(expected_bucket) {
            return Err(SessionError::from(SearchCatalogError::BucketHeaderMismatch).into());
        }
        for (id, entry) in &mut bucket.entries {
            if &entry.item.id != id || Self::bucket_for(id) != expected_bucket {
                return Err(SessionError::from(SearchCatalogError::EntryBucketMismatch).into());
            }
            if self.entries.contains_key(id) {
                return Err(SessionError::from(SearchCatalogError::DuplicateId).into());
            }
            entry.restore_search_text();
        }
        self.entries.append(&mut bucket.entries);
        Ok(())
    }

    /// Serialize one bucket for immediate encryption by the persistence adapter.
    pub fn bucket_json(
        &self,
        bucket: crate::SecretSearchCatalogBucket,
    ) -> VaultResult<SearchCatalogBucketPayload> {
        if u8::from(bucket) >= SECRET_SEARCH_CATALOG_BUCKET_COUNT {
            return Err(SessionError::from(SearchCatalogError::BucketOutOfRange(bucket)).into());
        }
        let entries = self
            .entries
            .iter()
            .filter(|(id, _)| Self::bucket_for(id) == bucket)
            .map(|(id, entry)| (id.clone(), entry.clone()))
            .collect::<BTreeMap<_, _>>();
        if entries.is_empty() {
            return Ok(SearchCatalogBucketPayload::Empty);
        }
        serde_json::to_string(&SecretSearchCatalogBucket {
            version: u8::try_from(SecretSearchCatalogBucket::VERSION.get())
                .map_err(SearchCatalogSerializationError::BucketVersion)
                .map_err(SessionError::from)?,
            bucket: u8::from(bucket),
            entries,
        })
        .map(SecretString::from)
        .map(SearchCatalogBucketPayload::Json)
        .map_err(SearchCatalogSerializationError::Json)
        .map_err(SessionError::from)
        .map_err(Into::into)
    }

    /// Reuse unchanged public rows and decrypt only new or changed ciphertexts.
    pub fn reconcile<S: BuildHasher>(
        &mut self,
        secrets: &HashMap<SecretId, (SecretType, StoredRecordPayload), S>,
        crypto: &VaultCrypto,
        integrity_key: &SymmetricKey,
    ) -> VaultResult<SecretSearchCatalogReconcile> {
        let mut outcome = SecretSearchCatalogReconcile {
            removed: self
                .entries
                .keys()
                .filter(|id| !secrets.contains_key(*id))
                .count()
                .into(),
            ..SecretSearchCatalogReconcile::default()
        };
        for id in self.entries.keys().filter(|id| !secrets.contains_key(*id)) {
            outcome
                .changed_bucket_mask
                .union_assign(Self::bucket_mask_for(id));
        }
        let mut next = BTreeMap::new();
        for (id, (secret_type, payload)) in secrets {
            let digest = SecretSearchCatalogEntry::payload_digest(payload.as_str());
            if let Some(existing) = self.entries.get(id)
                && existing.payload_digest == digest
                && SecretType::from(&existing.item) == *secret_type
                && existing.has_valid_integrity(integrity_key)
            {
                next.insert(id.clone(), existing.clone());
                continue;
            }

            if self.entries.contains_key(id) {
                outcome.updated.0 += 1;
            } else {
                outcome.added.0 += 1;
            }
            outcome
                .changed_bucket_mask
                .union_assign(Self::bucket_mask_for(id));
            let item = SecretListItem::from(&VaultSecretSession::new(secrets, crypto).decrypt(id)?);
            next.insert(
                id.clone(),
                SecretSearchCatalogEntry::new(SecretSearchCatalogEntryRequest {
                    payload_digest: digest,
                    item,
                    integrity_key,
                })?,
            );
        }
        self.entries = next;
        Ok(outcome)
    }

    #[must_use]
    pub fn query(
        &self,
        query: &str,
        secret_type_filter: SecretTypeFilter,
        offset: crate::SecretPageOffset,
        limit: crate::SecretPageLimit,
    ) -> SecretPage {
        let offset = usize::from(offset);
        let limit = usize::from(limit);
        let needle = Zeroizing::new(query.trim().to_lowercase());
        let limit = limit.clamp(1, MAX_SECRET_PAGE_SIZE);
        let matches = self.entries.values().filter(|entry| {
            secret_type_filter.matches(SecretType::from(&entry.item))
                && (needle.is_empty()
                    || entry
                        .normalized_search_text
                        .expose_secret()
                        .contains(needle.as_str()))
        });
        let total = matches.clone().count();
        let records = matches
            .skip(offset)
            .take(limit)
            .map(|entry| entry.item.clone())
            .collect();
        SecretPage {
            records,
            total: total.into(),
            offset: offset.into(),
            limit: limit.into(),
        }
    }
}

#[derive(Debug)]
pub enum SearchCatalogBucketPayload {
    Empty,
    Json(SecretString),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        LoginSecret, SecretPayloadYaml, SecretRecord, SecretValue, StoredRecordPayload, VaultKeys,
    };

    fn login_item(index: usize, username: &str) -> SecretListItem {
        SecretListItem::from(&SecretRecord {
            id: SecretId::from_vault_record(&format!("secret_catalo{index:05}")),
            data: SecretValue::Login(LoginSecret {
                website_url: format!("https://site-{index}.example.com"),
                username: username.to_owned(),
                password: "never-catalogued".to_owned(),
                notes: String::new(),
            }),
        })
    }

    fn integrity_key() -> anyhow::Result<SymmetricKey> {
        Ok(SymmetricKey::parse(&"a".repeat(64))?)
    }

    #[test]
    fn ten_thousand_item_catalog_returns_a_specific_match() -> anyhow::Result<()> {
        let mut catalog = SecretSearchCatalog::default();
        let integrity_key = integrity_key()?;
        for index in 0..10_000 {
            let username = if index == 9_876 {
                "needle-account"
            } else {
                "ordinary-account"
            };
            let item = login_item(index, username);
            catalog.entries.insert(
                item.id.clone(),
                SecretSearchCatalogEntry::new(SecretSearchCatalogEntryRequest {
                    payload_digest: SecretSearchCatalogPayloadDigest::from(
                        [0_u8; PAYLOAD_DIGEST_BYTES],
                    ),
                    item,
                    integrity_key: &integrity_key,
                })?,
            );
        }

        let page = catalog.query("needle-account", SecretTypeFilter::All, 0.into(), 50.into());
        assert_eq!(usize::from(page.total), 1);
        assert_eq!(
            page.records.first().map(|record| &record.id),
            Some(&SecretId::from_vault_record("secret_catalo09876"))
        );
        Ok(())
    }

    #[test]
    fn out_of_range_catalog_bucket_preserves_its_diagnostic() -> anyhow::Result<()> {
        use crate::VaultError;
        let mut catalog = SecretSearchCatalog::default();
        let bucket = SECRET_SEARCH_CATALOG_BUCKET_COUNT.into();
        let Err(error) = catalog.restore_bucket_json(bucket, "{}") else {
            anyhow::bail!("out-of-range bucket was admitted");
        };
        assert!(matches!(
            &error,
            VaultError::Session(SessionError::SearchCatalogInvalid(
                SearchCatalogError::BucketOutOfRange(rejected)
            )) if *rejected == bucket
        ));
        assert_eq!(
            error.to_string(),
            "Secret search catalog is invalid: bucket 64 is out of range"
        );
        Ok(())
    }

    #[test]
    fn catalog_rejects_unknown_bucket_versions_and_mismatched_keys() {
        let mut catalog = SecretSearchCatalog::default();
        for invalid in [
            r#"{"version":0,"bucket":1,"entries":{}}"#,
            r#"{"version":2,"bucket":1,"entries":{}}"#,
            r#"{"version":1,"bucket":2,"entries":{}}"#,
        ] {
            assert!(catalog.restore_bucket_json(1.into(), invalid).is_err());
        }
    }

    #[test]
    fn encrypted_bucket_hides_searchable_metadata_and_secret_values() -> VaultResult<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let mut catalog = SecretSearchCatalog::default();
        let item = login_item(1, "visible-user");
        let bucket = SecretSearchCatalog::bucket_for(&item.id);
        catalog.entries.insert(
            item.id.clone(),
            SecretSearchCatalogEntry::new(SecretSearchCatalogEntryRequest {
                payload_digest: SecretSearchCatalogPayloadDigest::from(
                    [1_u8; PAYLOAD_DIGEST_BYTES],
                ),
                item,
                integrity_key: &keys.secrets_key,
            })?,
        );

        let SearchCatalogBucketPayload::Json(json) = catalog.bucket_json(bucket)? else {
            panic!("bucket is non-empty");
        };
        assert!(!format!("{json:?}").contains("visible-user"));
        let json = json.expose_secret();
        assert!(json.contains("visible-user"));
        assert!(json.starts_with(r#"{"version":1,"bucket":"#));
        assert!(!json.contains("never-catalogued"));
        let ciphertext = crypto.encrypt_value(json)?;
        assert!(!ciphertext.as_str().contains("visible-user"));
        assert!(!ciphertext.as_str().contains("never-catalogued"));

        let plaintext = crypto.decrypt_value(&ciphertext)?;
        let mut restored = SecretSearchCatalog::default();
        restored.restore_bucket_json(bucket, plaintext.as_str())?;
        assert!(matches!(
            restored.bucket_json(bucket)?,
            SearchCatalogBucketPayload::Json(rewritten) if rewritten.expose_secret() == json
        ));
        assert_eq!(
            usize::from(
                restored
                    .query("visible-user", SecretTypeFilter::All, 0.into(), 50.into())
                    .total,
            ),
            1
        );
        Ok(())
    }

    #[test]
    fn reconcile_decrypts_only_new_or_changed_ciphertexts() -> VaultResult<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let mut secrets = HashMap::new();
        for index in 0..3 {
            let record = SecretRecord {
                id: SecretId::from_vault_record(&format!("secret_reconcile{index:02}")),
                data: SecretValue::Login(LoginSecret {
                    website_url: format!("https://{index}.example.com"),
                    username: format!("user-{index}"),
                    password: format!("password-{index}"),
                    notes: String::new(),
                }),
            };
            let ciphertext = crypto.encrypt_value(SecretPayloadYaml::try_from(&record.data)?)?;
            secrets.insert(
                record.id,
                (SecretType::Login, StoredRecordPayload::from(ciphertext)),
            );
        }

        let mut catalog = SecretSearchCatalog::default();
        let initial = catalog.reconcile(&secrets, &crypto, &keys.secrets_key)?;
        assert_eq!(usize::from(initial.added), 3);
        assert_eq!(usize::from(initial.updated), 0);
        assert!(initial.changed() && initial.changed_buckets().next().is_some());
        assert_eq!(
            catalog.reconcile(&secrets, &crypto, &keys.secrets_key)?,
            SecretSearchCatalogReconcile::default()
        );

        let changed_id = SecretId::from_vault_record("secret_reconcile01");
        let changed = SecretValue::Login(LoginSecret {
            website_url: "https://changed.example.com".to_owned(),
            username: "changed-user".to_owned(),
            password: "changed-password".to_owned(),
            notes: String::new(),
        });
        secrets.insert(
            changed_id.clone(),
            (
                SecretType::Login,
                StoredRecordPayload::from(
                    crypto.encrypt_value(SecretPayloadYaml::try_from(&changed)?)?,
                ),
            ),
        );
        let changed = catalog.reconcile(&secrets, &crypto, &keys.secrets_key)?;
        assert_eq!(usize::from(changed.added), 0);
        assert_eq!(usize::from(changed.updated), 1);
        assert_eq!(usize::from(changed.removed), 0);
        assert_eq!(
            changed.changed_buckets().map(u8::from).collect::<Vec<_>>(),
            vec![u8::from(SecretSearchCatalog::bucket_for(&changed_id))]
        );
        assert_eq!(
            usize::from(
                catalog
                    .query("changed-user", SecretTypeFilter::All, 0.into(), 50.into())
                    .total,
            ),
            1
        );
        assert_eq!(
            usize::from(
                catalog
                    .query(
                        "changed-password",
                        SecretTypeFilter::All,
                        0.into(),
                        50.into(),
                    )
                    .total,
            ),
            0
        );
        secrets.remove(&changed_id);
        let removed = catalog.reconcile(&secrets, &crypto, &keys.secrets_key)?;
        assert_eq!(usize::from(removed.removed), 1);
        Ok(())
    }

    #[test]
    fn reconcile_rebuilds_a_tampered_cached_row() -> VaultResult<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let record = SecretRecord {
            id: SecretId::from_vault_record("secret_integrity10"),
            data: SecretValue::Login(LoginSecret {
                website_url: "https://trusted.example.com".to_owned(),
                username: "trusted-user".to_owned(),
                password: "private-password".to_owned(),
                notes: String::new(),
            }),
        };
        let ciphertext = crypto.encrypt_value(SecretPayloadYaml::try_from(&record.data)?)?;
        let secrets = HashMap::from([(
            record.id.clone(),
            (SecretType::Login, StoredRecordPayload::from(ciphertext)),
        )]);
        let mut catalog = SecretSearchCatalog::default();
        catalog.reconcile(&secrets, &crypto, &keys.secrets_key)?;

        let bucket = SecretSearchCatalog::bucket_for(&record.id);
        let SearchCatalogBucketPayload::Json(json) = catalog.bucket_json(bucket)? else {
            panic!("catalog bucket exists");
        };
        let tampered_json = json.expose_secret().replace("trusted-user", "forged-user");
        let mut tampered = SecretSearchCatalog::default();
        tampered.restore_bucket_json(bucket, &tampered_json)?;
        let outcome = tampered.reconcile(&secrets, &crypto, &keys.secrets_key)?;
        assert_eq!(usize::from(outcome.added), 0);
        assert_eq!(usize::from(outcome.updated), 1);
        assert_eq!(usize::from(outcome.removed), 0);
        assert_eq!(
            usize::from(
                tampered
                    .query("forged-user", SecretTypeFilter::All, 0.into(), 50.into())
                    .total,
            ),
            0
        );
        assert_eq!(
            usize::from(
                tampered
                    .query("trusted-user", SecretTypeFilter::All, 0.into(), 50.into())
                    .total,
            ),
            1
        );
        Ok(())
    }

    #[test]
    fn imported_rows_reuse_only_live_ciphertexts_with_verified_metadata() -> VaultResult<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let id = SecretId::from_vault_record("secret_imported000");
        let removed_id = SecretId::from_vault_record("secret_removed0000");
        let imported = SecretValue::Login(LoginSecret {
            website_url: "https://imported.example.com".to_owned(),
            username: "imported-user".to_owned(),
            password: "non-catalogued-password".to_owned(),
            notes: String::new(),
        });
        let ciphertext = crypto.encrypt_value(SecretPayloadYaml::try_from(&imported)?)?;
        let mut live = HashMap::from([(
            id.clone(),
            (
                SecretType::Login,
                StoredRecordPayload::from(ciphertext.clone()),
            ),
        )]);
        let rows = [&id, &removed_id]
            .into_iter()
            .map(|id| {
                ImportedSearchCatalogRow::from(ImportedSearchCatalogRowSource {
                    id,
                    value: &imported,
                    ciphertext: &ciphertext,
                })
            })
            .collect();
        let catalog = SecretSearchCatalog::from_imported_rows(ImportedSearchCatalogRows {
            rows,
            live: &live,
            integrity_key: &keys.secrets_key,
        })?;
        assert_eq!(catalog.entries.len(), 1);

        let bucket = SecretSearchCatalog::bucket_for(&id);
        let SearchCatalogBucketPayload::Json(json) = catalog.bucket_json(bucket)? else {
            panic!("import produces the existing bucket format");
        };
        let json = json.expose_secret();
        assert!(!json.contains("non-catalogued-password"));
        let mut restored = SecretSearchCatalog::default();
        restored.restore_bucket_json(bucket, json)?;
        assert!(
            !restored
                .reconcile(&live, &crypto, &keys.secrets_key)?
                .changed()
        );

        let other_keys = VaultKeys::generate()?;
        assert_eq!(
            usize::from(
                restored
                    .reconcile(&live, &crypto, &other_keys.secrets_key)?
                    .updated
            ),
            1
        );
        let mut restored = SecretSearchCatalog::default();
        restored.restore_bucket_json(bucket, json)?;
        let other_id = SecretId::from_vault_record("secret_missing0000");
        let new_ciphertext = crypto.encrypt_value(SecretPayloadYaml::try_from(&imported)?)?;
        let payload = StoredRecordPayload::from(new_ciphertext);
        live.insert(id.clone(), (SecretType::Login, payload.clone()));
        live.insert(other_id, (SecretType::Login, payload));
        let reconciled = restored.reconcile(&live, &crypto, &keys.secrets_key)?;
        assert_eq!(usize::from(reconciled.updated), 1);
        assert_eq!(usize::from(reconciled.added), 1);
        live.remove(&id);
        assert_eq!(
            usize::from(
                restored
                    .reconcile(&live, &crypto, &keys.secrets_key)?
                    .removed
            ),
            1
        );
        Ok(())
    }
}
