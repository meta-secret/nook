//! Browser generation 1 → 2 stages an isolated copy. Historical envelopes are
//! converted without unlocking keys. Current rows retain their exact bytes.
//! The adapter rereads the candidate and guards publication against changes
//! to the independently retained source.

mod baseline;
mod fingerprint;
mod local_key_store;
mod migration;
mod record_error;
pub use record_error::{VaultGenerationMigrationError, VaultGenerationRecordError};
mod vault_key;
pub use migration::{VaultMigrationPlan, VerifiedVaultGeneration};

use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use nook_auth2::KeyringDirectoryV1;
use std::collections::BTreeMap;

use crate::format_history::{FormatChange, FormatHistory, FormatHistoryError};
use semver::Version;
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use zeroize::Zeroizing;

use crate::{
    AgeArmoredCiphertext, DeviceAccessProfile, DeviceAccessProfileDecodeResult, EventStorageBytes,
    KeyringDirectory, KeyringEvent, KeyringId, StoreId, VaultCrypto, VaultEvent,
    VaultFormatDocument,
};

/// Physical format identity is independent of the projection schema and save revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
#[tsify(rename = "VaultGenerationFormat")]
pub enum VaultGenerationFormatV1 {
    Baseline,
    Isolated,
}

impl Versioned for VaultGenerationFormatV1 {
    type Family = VaultGenerationFormatVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type VaultGenerationFormat = Current<VaultGenerationFormatVersions>;

pub enum VaultGenerationFormatVersions {
    V1(VaultGenerationFormatV1),
}

impl VersionFamily for VaultGenerationFormatVersions {
    type Current = VaultGenerationFormatV1;
    const ID: ObjectId = ObjectId::VaultGenerationFormat;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultGenerationOpen {
    Current,
    UpgradeRequired,
    UpdateRequired,
}

/// Release metadata for the selected browser layout. The version string is
/// produced from the layout's typed semantic version declaration.
#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
pub struct SimpleVaultSchema {
    format: VaultGenerationFormat,
    version: String,
    changes: Vec<FormatChange>,
}

impl From<VaultGenerationFormatV1> for Version {
    fn from(format: VaultGenerationFormatV1) -> Self {
        match format {
            VaultGenerationFormatV1::Baseline => Self::new(1, 0, 0),
            VaultGenerationFormatV1::Isolated => Self::new(2, 0, 0),
        }
    }
}

impl VaultGenerationFormatV1 {
    pub fn schema(self) -> Result<SimpleVaultSchema, FormatHistoryError> {
        let version = Version::from(self);
        let history =
            FormatHistory::try_from(include_str!("../../format-history/browser-vault.json"))?;
        let changes = match self {
            Self::Baseline => history.through(&version)?,
            Self::Isolated => history.for_current(&version)?,
        };
        Ok(SimpleVaultSchema {
            format: self,
            changes,
            version: version.to_string(),
        })
    }

    /// Complete source-controlled physical history. Software release and semantic
    /// schema versions can change without another entry in this list.
    const ORDERED: &[Self] = &[Self::Baseline, Self::Isolated];

    /// Known physical database formats inspected by the compatibility observer.
    #[must_use]
    pub const fn known_formats() -> &'static [Self] {
        Self::ORDERED
    }

    pub(crate) fn predecessor(self) -> Option<Self> {
        Self::ORDERED
            .iter()
            .copied()
            .zip(Self::ORDERED.iter().copied().skip(1))
            .find_map(|(before, after)| (after == self).then_some(before))
    }

    #[must_use]
    pub fn lineage(self) -> VaultGenerationLineage {
        let formats = Self::ORDERED
            .iter()
            .position(|format| *format == self)
            .and_then(|end| Self::ORDERED.get(..=end))
            .unwrap_or_default();
        VaultGenerationLineage(formats.to_vec())
    }

    #[must_use]
    pub fn open_with(self, writer_target: Self) -> VaultGenerationOpen {
        if self == writer_target {
            VaultGenerationOpen::Current
        } else if self.migration_to(writer_target).is_ok() {
            VaultGenerationOpen::UpgradeRequired
        } else {
            VaultGenerationOpen::UpdateRequired
        }
    }
}

/// Oldest through native writer target, inclusive. Serialized as an array so
/// old consumers can safely skip unfamiliar or incomplete migration histories.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(from = "Vec<VaultGenerationFormatV1>")]
pub struct VaultGenerationLineage(Vec<VaultGenerationFormat>);

impl From<Vec<VaultGenerationFormatV1>> for VaultGenerationLineage {
    fn from(formats: Vec<VaultGenerationFormatV1>) -> Self {
        Self(
            formats
                .into_iter()
                .map(|format| VaultGenerationFormatVersions::V1(format).curr())
                .collect(),
        )
    }
}

impl VaultGenerationLineage {
    #[must_use]
    pub fn formats(&self) -> &[VaultGenerationFormat] {
        &self.0
    }

    pub(crate) fn verified_target(&self) -> Option<VaultGenerationFormat> {
        let target = *self.0.last()?;
        (target.lineage() == *self).then_some(target)
    }
}

/// Object stores in the v3.0.1 baseline browser vault layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, strum::EnumString, strum::Display)]
#[strum(serialize_all = "snake_case")]
pub enum VaultGenerationStoreV1 {
    Vault,
    Events,
    Projections,
    ProviderReceipts,
    Outbox,
}

impl Versioned for VaultGenerationStoreV1 {
    type Family = VaultGenerationStoreVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type VaultGenerationStore = Current<VaultGenerationStoreVersions>;

pub enum VaultGenerationStoreVersions {
    V1(VaultGenerationStoreV1),
}

impl VersionFamily for VaultGenerationStoreVersions {
    type Current = VaultGenerationStoreV1;
    const ID: ObjectId = ObjectId::VaultGenerationStore;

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

impl VaultGenerationStoreV1 {
    pub const ALL: [Self; 5] = [
        Self::Vault,
        Self::Events,
        Self::Projections,
        Self::ProviderReceipts,
        Self::Outbox,
    ];
}

/// Keep the structured-clone type. In particular an array of strings can be
/// an S3 publisher floor, while a byte array can be an encrypted checkpoint.
#[derive(Clone, PartialEq, Eq, zeroize::ZeroizeOnDrop)]
pub enum VaultGenerationValueV1 {
    Text(String),
    Bytes(
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                raw_numeric_public_api,
                reason = "database boundary: preserves an IndexedDB Uint8Array without conversion"
            )
        )]
        Vec<u8>,
    ),
    TextList(Vec<String>),
}

impl Versioned for VaultGenerationValueV1 {
    type Family = VaultGenerationValueVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type VaultGenerationValue = Current<VaultGenerationValueVersions>;

pub enum VaultGenerationValueVersions {
    V1(VaultGenerationValueV1),
}

impl VersionFamily for VaultGenerationValueVersions {
    type Current = VaultGenerationValueV1;
    const ID: ObjectId = ObjectId::VaultGenerationValue;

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

impl VaultGenerationValueV1 {
    pub(crate) fn validate_outbox_index(&self) -> Result<(), VaultGenerationMigrationError> {
        let pending = serde_json::from_str::<Vec<String>>(self.text()?)
            .map_err(VaultGenerationRecordError::from)?;
        let pending = Zeroizing::new(pending);
        match pending.as_slice() {
            [] => Ok(()),
            [_, ..] => Err(VaultGenerationMigrationError::PendingOutbox),
        }
    }

    fn text(&self) -> Result<&str, VaultGenerationMigrationError> {
        match self {
            Self::Text(text) => Ok(text),
            Self::Bytes(_) | Self::TextList(_) => Err(VaultGenerationMigrationError::InvalidRecord),
        }
    }
}

type RecordMap = BTreeMap<String, VaultGenerationValue>;

/// The active generation is owned by the publication record. Only pass
/// independently deletable, superseded generations in oldest-first order.
/// Older copies which the user can still edit from a pinned release are not
/// owned by cleanup.
pub struct VaultGenerationRetention;

impl VaultGenerationRetention {
    #[must_use]
    pub fn expired_predecessors<T>(committed_oldest_first: &[T]) -> &[T] {
        const RETAIN_PREDECESSORS: usize = 2;
        committed_oldest_first
            .split_at(
                committed_oldest_first
                    .len()
                    .saturating_sub(RETAIN_PREDECESSORS),
            )
            .0
    }
}

/// A snapshot has an explicit entry even for each empty store. Keys are
/// unique within a store; equal keys in different stores remain independent.
#[derive(PartialEq, Eq)]
pub struct VaultGenerationImage {
    stores: BTreeMap<VaultGenerationStore, RecordMap>,
}

type ScannedStores = BTreeMap<VaultGenerationStoreV1, Vec<(String, VaultGenerationValueV1)>>;

impl TryFrom<ScannedStores> for VaultGenerationImage {
    type Error = VaultGenerationMigrationError;

    fn try_from(scanned: ScannedStores) -> Result<Self, Self::Error> {
        if !VaultGenerationStore::ALL
            .iter()
            .all(|store| scanned.contains_key(store))
        {
            return Err(VaultGenerationMigrationError::MissingStore);
        }
        let mut stores = BTreeMap::new();
        for (store, rows) in scanned {
            let store = VaultGenerationStoreVersions::V1(store).curr();
            let mut records = RecordMap::new();
            for (key, value) in rows {
                let value = VaultGenerationValueVersions::V1(value).curr();
                if records.insert(key, value).is_some() {
                    return Err(VaultGenerationMigrationError::DuplicateKey);
                }
            }
            stores.insert(store, records);
        }
        Ok(Self { stores })
    }
}

impl VaultGenerationImage {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.stores.values().all(RecordMap::is_empty)
    }

    pub fn rows(
        &self,
        store: VaultGenerationStore,
    ) -> impl Iterator<Item = (&str, &VaultGenerationValue)> {
        self.stores
            .get(&store)
            .into_iter()
            .flatten()
            .map(|(key, value)| (key.as_str(), value))
    }

    fn validate_layout(&self) -> Result<(), VaultGenerationMigrationError> {
        let vault = self
            .stores
            .get(&VaultGenerationStore::Vault)
            .ok_or(VaultGenerationMigrationError::MissingStore)?;
        for key in vault.keys() {
            Self::validate_vault_key(key)?;
        }
        for (key, value) in self.rows(VaultGenerationStore::Outbox) {
            if key.starts_with("outbox:") {
                return Err(VaultGenerationMigrationError::PendingOutbox);
            }
            if key.starts_with("outbox_index:") {
                value.validate_outbox_index()?;
            }
        }
        Ok(())
    }

    pub fn validate_migration(&self) -> Result<(), VaultGenerationMigrationError> {
        self.validate_layout()?;
        let vault = self
            .stores
            .get(&VaultGenerationStore::Vault)
            .ok_or(VaultGenerationMigrationError::MissingStore)?;
        Self::validate_keyring(vault)?;
        for (key, value) in vault {
            if key == "device_access_profile" || key.starts_with("device_access_profile:") {
                match DeviceAccessProfile::decode(value.text()?) {
                    DeviceAccessProfileDecodeResult::Current(_) => {}
                    DeviceAccessProfileDecodeResult::FutureVersion => {
                        return Err(VaultGenerationMigrationError::InvalidRecord);
                    }
                    DeviceAccessProfileDecodeResult::Invalid(error) => {
                        return Err(VaultGenerationRecordError::DeviceAccess(error).into());
                    }
                }
            }
            if key.starts_with("secret_search_v2:") {
                let envelope = AgeArmoredCiphertext::parse(value.text()?)
                    .map_err(VaultGenerationRecordError::Validation)?;
                if !VaultCrypto::is_search_catalog_envelope(&envelope) {
                    return Err(VaultGenerationMigrationError::InvalidRecord);
                }
            }
            if let Some(id) = key.strip_prefix("vault:") {
                let expected =
                    StoreId::parse(id).map_err(VaultGenerationRecordError::Validation)?;
                VaultFormatDocument::from(value.text()?)
                    .validate_for_store(&expected)
                    .map_err(VaultGenerationRecordError::Projection)?;
            }
        }
        for (key, value) in self.rows(VaultGenerationStore::Events) {
            Self::validate_event(key, value)?;
        }
        Ok(())
    }

    fn validate_keyring(vault: &RecordMap) -> Result<(), VaultGenerationMigrationError> {
        let directory = match vault.get(KeyringDirectoryV1::STORAGE_KEY) {
            Some(value) => KeyringDirectory::try_from(
                KeyringDirectoryV1::decode(value.text()?)
                    .map_err(VaultGenerationRecordError::from)?,
            )
            .map_err(VaultGenerationRecordError::from)?,
            None => KeyringDirectory::empty(),
        };
        if let Some(value) = vault.get("local_identity_keyring_v1") {
            let key_store = value.read_key_store()?;
            for entry in key_store.entries() {
                if !directory.keyrings().iter().any(|keyring| {
                    &keyring.keyring_id == entry.keyring_id() && keyring.has_app_id(entry.app_id())
                }) {
                    return Err(VaultGenerationMigrationError::InvalidRecord);
                }
            }
        }
        Ok(())
    }

    fn validate_event(
        key: &str,
        value: &VaultGenerationValue,
    ) -> Result<(), VaultGenerationMigrationError> {
        if let Some(key) = key.strip_prefix("event:") {
            let (scope, id) = key
                .split_once(':')
                .ok_or(VaultGenerationMigrationError::InvalidRecord)?;
            let store = StoreId::parse(scope).map_err(VaultGenerationRecordError::Validation)?;
            if store.as_str() != scope {
                return Err(VaultGenerationMigrationError::InvalidRecord);
            }
            let bytes = EventStorageBytes::from(value.text()?.as_bytes().to_vec());
            let event = VaultEvent::parse_event_storage_bytes(&bytes)
                .map_err(VaultGenerationRecordError::from)?;
            event
                .validate_encrypted_payloads()
                .map_err(VaultGenerationRecordError::from)?;
            if event
                .validate_envelope(&store)
                .map_err(VaultGenerationRecordError::from)?
                .as_str()
                != id
            {
                return Err(VaultGenerationMigrationError::InvalidRecord);
            }
        } else if let Some(key) = key.strip_prefix("identity_event:") {
            let (scope, id) = key
                .split_once(':')
                .ok_or(VaultGenerationMigrationError::InvalidRecord)?;
            let keyring =
                KeyringId::parse(scope).map_err(VaultGenerationRecordError::Validation)?;
            if keyring.as_str() != scope {
                return Err(VaultGenerationMigrationError::InvalidRecord);
            }
            let bytes = EventStorageBytes::from(value.text()?.as_bytes().to_vec());
            let event = KeyringEvent::parse_storage_bytes(&bytes)
                .map_err(VaultGenerationRecordError::from)?;
            event
                .validate_encrypted_payloads()
                .map_err(VaultGenerationRecordError::from)?;
            if event
                .validate_envelope(&keyring)
                .map_err(VaultGenerationRecordError::from)?
                .as_str()
                != id
            {
                return Err(VaultGenerationMigrationError::InvalidRecord);
            }
        }
        Ok(())
    }

    /// Use on the complete reread of the candidate and on the final reread
    /// of the source. Enumeration order is immaterial; type, keys and bytes are exact.
    pub fn verify(&self, reopened: &Self) -> Result<(), VaultGenerationMigrationError> {
        if self == reopened {
            Ok(())
        } else {
            Err(VaultGenerationMigrationError::ImageMismatch)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Database, EventId, SecretValue, Sha256Hex};
    use std::ptr;

    struct SourceFixture;
    impl SourceFixture {
        fn isolate(
            source: &VaultGenerationImage,
        ) -> Result<&VaultGenerationImage, VaultGenerationMigrationError> {
            let plan =
                VaultGenerationFormat::Baseline.migration_to(VaultGenerationFormat::Isolated)?;
            if !ptr::eq(plan.execute(source)?.candidate(), source) {
                return Err(VaultGenerationMigrationError::ImageMismatch);
            }
            Ok(source)
        }

        fn stores() -> BTreeMap<VaultGenerationStore, Vec<(String, VaultGenerationValue)>> {
            VaultGenerationStore::ALL
                .into_iter()
                .map(|store| (store, Vec::new()))
                .collect()
        }

        fn image(
            rows: Vec<(VaultGenerationStore, &str, VaultGenerationValue)>,
        ) -> Result<VaultGenerationImage, VaultGenerationMigrationError> {
            let mut stores = Self::stores();
            for (store, key, value) in rows {
                stores
                    .entry(store)
                    .or_default()
                    .push((key.to_owned(), value));
            }
            VaultGenerationImage::try_from(stores)
        }
    }

    #[test]
    fn migration_requires_current_device_access_profiles() -> anyhow::Result<()> {
        for key in [
            "device_access_profile",
            "device_access_profile:0123456789abcdef",
        ] {
            let profile = |text: &str| {
                SourceFixture::image(vec![(
                    VaultGenerationStore::Vault,
                    key,
                    VaultGenerationValue::Text(text.to_owned()),
                )])
            };
            profile(&serde_json::to_string(
                &crate::DeviceAccessProfile::default(),
            )?)?
            .validate_migration()?;
            for old in [
                r#"{"version":1}"#,
                r#"{"version":1,"passkey":{"createdAt":"2026-06-21T00:00:00Z"},"verifiedVaults":[]}"#,
            ] {
                assert!(matches!(
                    profile(old)?.validate_migration(),
                    Err(VaultGenerationMigrationError::Record(
                        VaultGenerationRecordError::DeviceAccess(_)
                    ))
                ));
            }
        }
        Ok(())
    }

    #[test]
    fn migration_preserves_current_projection_bytes_and_secret_values() -> anyhow::Result<()> {
        // Pin the current fixture independently of the runtime encoder.
        const ORIGINAL: &str = include_str!("../../fixtures/nook-projection.example.yaml");
        assert_eq!(
            Sha256Hex::from_bytes(ORIGINAL.as_bytes()).as_str(),
            "7efb384df9e37b8accc57432907e1d7b25386274272fc05d93a5a9398dc20e7a"
        );
        let source = SourceFixture::image(vec![(
            VaultGenerationStore::Vault,
            "vault:store_SMypl8K0w9Y",
            VaultGenerationValue::Text(ORIGINAL.to_owned()),
        )])?;
        let candidate = SourceFixture::isolate(&source)?;
        let (key, value) = candidate
            .rows(VaultGenerationStore::Vault)
            .next()
            .ok_or(anyhow::anyhow!("vault missing"))?;
        assert_eq!(key, "vault:store_SMypl8K0w9Y");
        assert_eq!(value.text()?, ORIGINAL);
        let database = Database::from_stored_auto(value.text()?, &"deadbeef".repeat(8))?;
        let records = database.list();
        assert_eq!(records.len(), 3);
        for (record, (id, expected)) in records.iter().zip([
            ("secret_aaaaaaaaaaa", "hunter2"),
            ("secret_bbbbbbbbbbb", "multiline\nsecret\nwith\ttabs"),
            ("secret_ccccccccccc", "token-abc"),
        ]) {
            assert_eq!(record.id.as_str(), id);
            let SecretValue::ApiKey(secret) = &record.data else {
                anyhow::bail!("wrong migrated secret type");
            };
            let matching = secret.key == expected;
            assert!(matching);
        }
        Ok(())
    }

    #[test]
    fn event_signature_identity_and_original_yaml_survive_the_move() -> anyhow::Result<()> {
        // The archived v3.0.1 writer signed this event and reported this ID.
        const SIGNED: &str = include_str!("../../fixtures/generation/v3.0.1-signed-genesis.yaml");
        let store = StoreId::parse("store_requestvlt1")?;
        let id = EventId::parse("sha256u:4qqou7VpmiFgS3pZvRqFNfS7M6nHIh9N5Je-rDX84Xo")?;
        // A YAML comment has no effect on the signing input, but
        // exposes any migration which decodes and then rewrites the envelope.
        let text = format!("# writer layout\n{SIGNED}");
        let key = format!("event:{store}:{id}");
        let source = SourceFixture::image(vec![(
            VaultGenerationStore::Events,
            &key,
            VaultGenerationValue::Text(text.clone()),
        )])?;
        let migrated = SourceFixture::isolate(&source)?;
        let (_, stored) = migrated
            .rows(VaultGenerationStore::Events)
            .next()
            .ok_or(anyhow::anyhow!("event missing"))?;
        assert_eq!(stored.text()?, text);
        let reopened =
            VaultEvent::parse_event_storage_bytes(&stored.text()?.as_bytes().to_vec().into())?;
        assert_eq!(reopened.validate_envelope(&store)?, id);
        let wrong = SourceFixture::image(vec![(
            VaultGenerationStore::Events,
            "event:store_requestvlt1:wrong",
            VaultGenerationValue::Text(text),
        )])?;
        assert!(matches!(
            wrong.validate_migration(),
            Err(VaultGenerationMigrationError::InvalidRecord)
        ));
        Ok(())
    }

    #[test]
    fn only_an_explicit_forward_format_change_requires_migration() {
        use VaultGenerationFormatV1::{Baseline, Isolated};
        assert_eq!(Baseline.open_with(Baseline), VaultGenerationOpen::Current);
        assert_eq!(Isolated.open_with(Isolated), VaultGenerationOpen::Current);
        assert_eq!(
            Baseline.open_with(Isolated),
            VaultGenerationOpen::UpgradeRequired
        );
        assert_eq!(
            Isolated.open_with(Baseline),
            VaultGenerationOpen::UpdateRequired
        );
    }

    #[test]
    fn layout_transition_keeps_independent_object_versions() -> anyhow::Result<()> {
        use nook_app_common::{Migration, MigrationError};
        assert!(VaultGenerationFormat::DECL.contains("type VaultGenerationFormat ="));
        assert!(!VaultGenerationLineage::DECL.contains("VaultGenerationFormatV1"));
        let encoded = serde_json::to_string(&VaultGenerationFormat::Isolated.lineage())?;
        let lineage: VaultGenerationLineage = serde_json::from_str(&encoded)?;
        assert_eq!(
            lineage.formats(),
            &[
                VaultGenerationFormat::Baseline,
                VaultGenerationFormat::Isolated
            ]
        );
        assert!(
            serde_json::from_str::<VaultGenerationLineage>(r#"["baseline","unknown"]"#).is_err()
        );

        let bytes = VaultGenerationValueVersions::V1(VaultGenerationValueV1::Bytes(vec![0, 255]));
        let wrong_source = Migration {
            from: ObjectVersion::new(2),
            to: VaultGenerationValueVersions::CURRENT,
        };
        assert!(matches!(
            bytes.migrate(wrong_source),
            Err(MigrationError::SourceMismatch {
                declared,
                actual: VaultGenerationValueV1::VERSION
            }) if declared == wrong_source.from
        ));
        let current = VaultGenerationStoreVersions::V1(VaultGenerationStoreV1::Projections).curr();
        assert_eq!("projections".parse::<VaultGenerationStore>()?, current);
        Ok(())
    }

    #[test]
    fn every_admitted_store_and_value_is_preserved() -> anyhow::Result<()> {
        use VaultGenerationStoreV1::{Events, Outbox, Projections, ProviderReceipts, Vault};
        let keys = crate::VaultKeys::generate()?;
        let encrypted = VaultCrypto::for_search_catalog(&keys.secrets_key)?.encrypt_value("{}")?;
        let source = SourceFixture::image(vec![
            (
                Vault,
                "secret_search_v2:store_requestvlt1:02",
                VaultGenerationValue::Text(encrypted.as_str().to_owned()),
            ),
            (
                Projections,
                "projection:a",
                VaultGenerationValue::Text("state".to_owned()),
            ),
            (
                Events,
                "identity_event_index:a",
                VaultGenerationValue::Text("[]".to_owned()),
            ),
            (
                ProviderReceipts,
                "s3_floor_v1:provider",
                VaultGenerationValue::TextList(vec!["digest".into()]),
            ),
            (
                ProviderReceipts,
                "s3_segment_v1:cache",
                VaultGenerationValue::Bytes(vec![0, 255]),
            ),
            (
                Outbox,
                "outbox_index:provider",
                VaultGenerationValue::Text("[]".to_owned()),
            ),
        ])?;
        let candidate = SourceFixture::isolate(&source)?;
        let written: ScannedStores = VaultGenerationStore::ALL
            .into_iter()
            .map(|store| {
                let rows = candidate
                    .rows(store)
                    .map(|(key, value)| (key.to_owned(), value.clone()))
                    .collect();
                (store, rows)
            })
            .collect();
        let reopened = VaultGenerationImage::try_from(written)?;
        source.verify(&reopened)?;
        Ok(())
    }

    #[test]
    fn verification_detects_extra_missing_modified_retyped_or_relocated_rows() -> anyhow::Result<()>
    {
        use VaultGenerationStoreV1::{Projections, ProviderReceipts};
        let source = SourceFixture::image(vec![(
            ProviderReceipts,
            "floor",
            VaultGenerationValue::Text("1".to_owned()),
        )])?;
        for rows in [
            vec![],
            vec![
                (
                    ProviderReceipts,
                    "floor",
                    VaultGenerationValue::Text("1".to_owned()),
                ),
                (
                    Projections,
                    "extra",
                    VaultGenerationValue::Text(String::new()),
                ),
            ],
            vec![(
                ProviderReceipts,
                "floor",
                VaultGenerationValue::Text("2".to_owned()),
            )],
            vec![(
                ProviderReceipts,
                "floor",
                VaultGenerationValue::Bytes(vec![b'1']),
            )],
            vec![(
                ProviderReceipts,
                "floor",
                VaultGenerationValue::TextList(vec!["1".into()]),
            )],
            vec![(
                Projections,
                "floor",
                VaultGenerationValue::Text("1".to_owned()),
            )],
        ] {
            assert!(matches!(
                source.verify(&SourceFixture::image(rows)?),
                Err(VaultGenerationMigrationError::ImageMismatch)
            ));
        }
        Ok(())
    }

    #[test]
    fn admission_rejects_unknown_rows_pending_writes_and_unopenable_records() -> anyhow::Result<()>
    {
        use VaultGenerationMigrationError::{InvalidRecord, PendingOutbox, Record};
        use VaultGenerationStoreV1::{Events, Outbox, Vault};
        for (store, key, value, error) in [
            (Vault, "unknown_row", "unrecognized", InvalidRecord),
            (Vault, "secret_search:a", "plaintext", InvalidRecord),
            (
                Vault,
                "secret_search_v2:store_requestvlt1:02",
                "private-token BEGIN AGE ENCRYPTED FILE",
                InvalidRecord,
            ),
            (
                Vault,
                "vault:store_SMypl8K0w9Y",
                "schema_version: 1\nvault_version: 1\nstore_id: store_SMypl8K0w9Y\nsecrets:\n- id: github.com\n  type: api-key\n  data: private-token\n",
                InvalidRecord,
            ),
            (Outbox, "outbox:drive:abc", "pending", PendingOutbox),
            (Outbox, "outbox_index:drive", r#"["abc"]"#, PendingOutbox),
            (Outbox, "outbox_index:drive", "malformed", InvalidRecord),
            (
                Vault,
                "local_identity_keyring_v1",
                r#"{"version":99,"entries":[]}"#,
                InvalidRecord,
            ),
            (
                Vault,
                "local_identity_keyring_v1",
                r#"{"version":"V2","data":{"entries":[],"entries":[]}}"#,
                InvalidRecord,
            ),
            (Vault, "identity_directory_v1", "malformed", InvalidRecord),
            (Vault, "vault:store_requestvlt1", "", InvalidRecord),
            (
                Events,
                "identity_event:idn_requesterrq:invalid",
                "malformed",
                InvalidRecord,
            ),
        ] {
            let source = SourceFixture::image(vec![(
                store,
                key,
                VaultGenerationValue::Text(value.to_owned()),
            )])?;
            for result in [
                source.validate_migration(),
                SourceFixture::isolate(&source).map(|_| ()),
            ] {
                assert!(matches!(
                    (&error, result),
                    (PendingOutbox, Err(PendingOutbox))
                        | (InvalidRecord, Err(InvalidRecord | Record(_)))
                ));
            }
            assert_eq!(source.rows(store).count(), 1);
        }
        Ok(())
    }

    #[test]
    fn migration_validates_tagged_key_stores_without_rewriting_their_text() -> anyhow::Result<()> {
        const KEY: &str = "local_identity_keyring_v1";
        const RAW: &str = r#"{ "data": {"entries":[]}, "version":"V2" }"#;
        let source = SourceFixture::image(vec![(
            VaultGenerationStore::Vault,
            KEY,
            VaultGenerationValue::Text(RAW.to_owned()),
        )])?;
        let candidate = SourceFixture::isolate(&source)?;
        let (_, value) = candidate
            .rows(VaultGenerationStore::Vault)
            .find(|(key, _)| *key == KEY)
            .ok_or(anyhow::anyhow!("local key store missing"))?;
        assert_eq!(value.text()?, RAW);
        Ok(())
    }

    #[test]
    fn a_passkey_key_store_unlocks_after_the_forward_layout_move() -> anyhow::Result<()> {
        let fixture = local_key_store::ProtectedFixture::new()?;
        let source = SourceFixture::image(vec![
            (
                VaultGenerationStore::Vault,
                KeyringDirectoryV1::STORAGE_KEY,
                VaultGenerationValue::Text(fixture.directory.encode()?),
            ),
            (
                VaultGenerationStore::Vault,
                "local_identity_keyring_v1",
                VaultGenerationValue::Text(fixture.encoded()?),
            ),
        ])?;
        let candidate = SourceFixture::isolate(&source)?;
        let (_, value) = candidate
            .rows(VaultGenerationStore::Vault)
            .find(|(key, _)| *key == "local_identity_keyring_v1")
            .ok_or(anyhow::anyhow!("local key store missing"))?;
        let key_store = value.read_key_store()?;
        let [entry] = key_store.entries() else {
            anyhow::bail!("expected one protected entry")
        };
        let material = entry
            .wrapped_app_key()
            .unlock_passkey(&crate::PasskeyIdentityUnlock {
                stored_device_id: entry.app_id(),
                prf_output: &fixture.output,
            })?;
        let app = crate::AppKey::try_from(&material)?;
        assert_eq!(app.app_id(), entry.app_id());
        let matches_fixture = entry.open_signing_seed(&app)?.as_str() == "11".repeat(32);
        assert!(matches_fixture);
        let other = crate::WebAuthnPrfOutput::try_from(vec![10; 32])?;
        assert!(
            entry
                .wrapped_app_key()
                .unlock_passkey(&crate::PasskeyIdentityUnlock {
                    stored_device_id: entry.app_id(),
                    prf_output: &other,
                })
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn cleanup_retains_the_two_latest_completed_predecessors() {
        for (history, expired) in [
            (&[][..], &[][..]),
            (&["A"][..], &[][..]),
            (&["A", "B"][..], &[][..]),
            (&["A", "B", "C"][..], &["A"][..]),
            (&["A", "B", "C", "D"][..], &["A", "B"][..]),
        ] {
            assert_eq!(
                VaultGenerationRetention::expired_predecessors(history),
                expired
            );
        }
    }

    #[test]
    fn empty_stores_must_be_explicit_and_duplicates_never_shadow_rows() -> anyhow::Result<()> {
        let mut missing = SourceFixture::stores();
        missing.remove(&VaultGenerationStore::Events);
        assert!(matches!(
            VaultGenerationImage::try_from(missing),
            Err(VaultGenerationMigrationError::MissingStore)
        ));
        let duplicates = SourceFixture::image(vec![
            (
                VaultGenerationStore::Vault,
                "id",
                VaultGenerationValue::Text("first".to_owned()),
            ),
            (
                VaultGenerationStore::Vault,
                "id",
                VaultGenerationValue::Text("second".to_owned()),
            ),
        ]);
        assert!(matches!(
            duplicates,
            Err(VaultGenerationMigrationError::DuplicateKey)
        ));
        assert!(SourceFixture::isolate(&SourceFixture::image(vec![])?)?.is_empty());
        Ok(())
    }
}
