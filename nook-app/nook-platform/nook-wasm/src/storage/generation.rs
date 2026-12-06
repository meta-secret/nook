//! Upgrade the Simple app's local storage layout without mutating signed events,
//! wrapped keys or existing browser vault rows. The v3.0.1 build reads its native layout.
use super::NookDatabase;
use crate::{ConfiguredVaultApplication, NookError, SimpleVaultMigrationStatus};
use js_sys::{Array, Uint8Array};
use nook_core::{
    VaultGenerationImage, VaultGenerationMigrationError, VaultGenerationStore, VaultGenerationValue,
};
use rexie::{Transaction, TransactionMode};
use std::collections::BTreeMap;
use std::iter;
use wasm_bindgen::{JsCast, JsValue};

mod lock;
mod retirement;
use lock::GenerationLock;

pub(super) const CONTROL: &str = "generation";
const STATE: &str = "state";
// Reserved projection metadata. Historical readers address their own named projection keys.
const COMMITTED_LOCATOR: &str = "simple_generation_2_committed_image_sha256";
const ACTIVE: &str = "active";
const STAGED: &str = "staged";
const ALL_STORES: [&str; 6] = [
    "vault",
    "events",
    "projections",
    "provider_receipts",
    "outbox",
    CONTROL,
];

#[derive(Clone, Copy)]
pub(super) enum GenerationDatabase {
    Baseline,
    /// Open an existing database at its own version. A read must not upgrade it.
    BaselineInspection,
    IsolatedV2,
}

impl GenerationDatabase {
    /// Oldest first. Never change a released format's database name. The
    /// original independently writable `nook_db` is outside managed retention.
    const MANAGED: &[Self] = &[Self::IsolatedV2];
    pub(super) const CURRENT: Self = Self::IsolatedV2;
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Baseline | Self::BaselineInspection => "nook_db",
            Self::IsolatedV2 => "nook_simple_generation_2",
        }
    }
}

#[derive(PartialEq, Eq)]
enum GenerationState {
    Empty,
    Staged,
    Active,
    Retained(Option<nook_core::Sha256Hex>),
    Retired,
}

enum MigrationChoice {
    Inspect,
    Upgrade,
}

pub(crate) struct SimpleGeneration;

impl SimpleGeneration {
    pub(super) const fn uses_isolated_layout() -> bool {
        #[cfg(feature = "next-vault-generation")]
        const NATIVE_FORMAT: nook_core::VaultGenerationFormat =
            nook_core::VaultGenerationFormat::Isolated;
        #[cfg(not(feature = "next-vault-generation"))]
        const NATIVE_FORMAT: nook_core::VaultGenerationFormat =
            nook_core::VaultGenerationFormat::Baseline;
        matches!(
            nook_core::VaultGenerationFormat::Baseline.open_with(NATIVE_FORMAT),
            nook_core::VaultGenerationOpen::UpgradeRequired
        )
    }

    fn failure() -> NookError {
        NookError::IndexedDb("Vault generation could not be verified".into())
    }

    fn database_error(_: rexie::Error) -> NookError {
        NookError::IndexedDb("Vault generation storage operation failed".into())
    }

    fn require_simple() -> Result<(), NookError> {
        if ConfiguredVaultApplication::simple_configured() {
            Ok(())
        } else {
            Err(Self::failure())
        }
    }

    async fn state(transaction: &Transaction) -> Result<GenerationState, NookError> {
        let value = transaction
            .store(CONTROL)
            .map_err(Self::database_error)?
            .get(JsValue::from_str(STATE))
            .await
            .map_err(Self::database_error)?;
        match value {
            None => Ok(GenerationState::Empty),
            Some(value) => match value.as_string().as_deref() {
                Some(ACTIVE) => Ok(GenerationState::Active),
                Some("retired") => Ok(GenerationState::Retired),
                Some(STAGED) => Ok(GenerationState::Staged),
                Some("retained") => Ok(GenerationState::Retained(None)),
                Some(text) if text.starts_with("retained:") => {
                    Self::retained_seal(text).map(|seal| GenerationState::Retained(Some(seal)))
                }
                _ => Err(Self::failure()),
            },
        }
    }

    fn retained_seal(state: &str) -> Result<nook_core::Sha256Hex, NookError> {
        let digest = state.strip_prefix("retained:").ok_or_else(Self::failure)?;
        nook_core::Sha256Hex::parse(digest).map_err(|_| Self::failure())
    }

    async fn durable_state(database: &NookDatabase) -> Result<GenerationState, NookError> {
        let tx = database
            .transaction(&[CONTROL], TransactionMode::ReadOnly)
            .map_err(Self::database_error)?;
        let state = Self::state(&tx).await?;
        Self::finish(tx).await?;
        match (database.version().map_err(Self::database_error)?, &state) {
            (1, _) | (2, GenerationState::Retired) => Ok(state),
            _ => Err(Self::failure()),
        }
    }

    pub(super) async fn open_active() -> Result<NookDatabase, NookError> {
        let database = NookDatabase::open_named_database(GenerationDatabase::CURRENT).await?;
        if !matches!(
            Self::durable_state(&database).await?,
            GenerationState::Active | GenerationState::Retained(_)
        ) {
            return Err(NookError::IndexedDb(
                "Simple vault migration required".into(),
            ));
        }
        Ok(database)
    }

    async fn baseline_reader() -> Result<NookDatabase, NookError> {
        let db = NookDatabase::open_named_database(GenerationDatabase::BaselineInspection).await?;
        let mut names = db.store_names();
        names.sort_unstable();
        let mut expected = VaultGenerationStore::ALL.map(VaultGenerationStore::as_str);
        expected.sort_unstable();
        if names != expected || db.version().map_err(Self::database_error)? > 2 {
            return Err(Self::failure());
        }
        Ok(db)
    }

    pub(crate) async fn status() -> Result<SimpleVaultMigrationStatus, NookError> {
        Self::require_simple()?;
        if !Self::uses_isolated_layout() {
            return Ok(SimpleVaultMigrationStatus::Ready);
        }
        GenerationLock::run(Self::open_or_migrate(MigrationChoice::Inspect)).await
    }

    pub(crate) async fn migrate() -> Result<(), NookError> {
        Self::require_simple()?;
        if !Self::uses_isolated_layout() {
            return Ok(());
        }
        match GenerationLock::run(Self::open_or_migrate(MigrationChoice::Upgrade)).await? {
            SimpleVaultMigrationStatus::Ready => Ok(()),
            _ => Err(Self::failure()),
        }
    }

    async fn open_or_migrate(
        choice: MigrationChoice,
    ) -> Result<SimpleVaultMigrationStatus, NookError> {
        let target = NookDatabase::open_named_database(GenerationDatabase::CURRENT).await?;
        let state = Self::durable_state(&target).await?;
        match state {
            GenerationState::Active | GenerationState::Retained(_) => {
                return Ok(SimpleVaultMigrationStatus::Ready);
            }
            GenerationState::Retired => return Ok(SimpleVaultMigrationStatus::Retired),
            GenerationState::Empty | GenerationState::Staged => {}
        }
        let source = Self::baseline_reader().await?;
        Self::decide(&source, &target, state, choice).await
    }

    async fn decide(
        source: &NookDatabase,
        target: &NookDatabase,
        target_state: GenerationState,
        choice: MigrationChoice,
    ) -> Result<SimpleVaultMigrationStatus, NookError> {
        if let Some(locator) = Self::locator(source).await? {
            Self::activate(target, &locator).await?;
            return Ok(SimpleVaultMigrationStatus::Ready);
        }
        let original = Self::snapshot(source).await?;
        if original.is_empty() && target_state == GenerationState::Staged {
            // An explicit erase in the old release can remove the source after
            // staging. Never replace this surviving candidate with an empty copy.
            return Err(Self::failure());
        }
        match original.validate_migration() {
            Ok(()) => {}
            Err(VaultGenerationMigrationError::ProtectionRequired) => {
                return Ok(SimpleVaultMigrationStatus::DeviceProtectionRequired);
            }
            Err(VaultGenerationMigrationError::PendingOutbox) => {
                return Ok(SimpleVaultMigrationStatus::PendingOutbox);
            }
            Err(_) => return Err(Self::failure()),
        }
        if !original.is_empty() && matches!(choice, MigrationChoice::Inspect) {
            return Ok(SimpleVaultMigrationStatus::MigrationRequired);
        }
        Self::transfer(source, target, &original).await?;
        Ok(SimpleVaultMigrationStatus::Ready)
    }

    async fn locator(database: &NookDatabase) -> Result<Option<nook_core::Sha256Hex>, NookError> {
        let tx = database
            .transaction(&["projections"], TransactionMode::ReadOnly)
            .map_err(Self::database_error)?;
        let value = tx
            .store("projections")
            .map_err(Self::database_error)?
            .get(JsValue::from_str(COMMITTED_LOCATOR))
            .await
            .map_err(Self::database_error)?;
        let locator = value
            .map(|value| {
                nook_core::Sha256Hex::parse(&Self::text(&value)?).map_err(|_| Self::failure())
            })
            .transpose()?;
        Self::finish(tx).await?;
        Ok(locator)
    }

    async fn transfer(
        source: &NookDatabase,
        target: &NookDatabase,
        original: &VaultGenerationImage,
    ) -> Result<(), NookError> {
        // The native lock prevents two new releases from replacing each
        // other's stages. Old writers are fenced separately by publish_source.
        let locator = Self::seal(target, original).await?;
        Self::publish_source(source, original, &locator).await?;
        // Loss of power after publish_source is recovered from this exact
        // committed locator. No normal writer may open a merely staged target.
        Self::activate(target, &locator).await
    }

    async fn seal(
        target: &NookDatabase,
        original: &VaultGenerationImage,
    ) -> Result<nook_core::Sha256Hex, NookError> {
        let candidate = original.migrate().map_err(|_| Self::failure())?;
        Self::stage(target, candidate).await?;
        let reopened = Self::snapshot(target).await?;
        candidate.verify(&reopened).map_err(|_| Self::failure())?;
        Ok(reopened.fingerprint())
    }

    async fn publish_source(
        source: &NookDatabase,
        original: &VaultGenerationImage,
        locator: &nook_core::Sha256Hex,
    ) -> Result<(), NookError> {
        // All reads and the single publication write are native requests in
        // one transaction over the entire source. No cross-database await.
        let tx = source
            .transaction(
                &VaultGenerationStore::ALL.map(VaultGenerationStore::as_str),
                TransactionMode::ReadWrite,
            )
            .map_err(Self::database_error)?;
        let result = async {
            original
                .verify(&Self::read(&tx).await?)
                .map_err(|_| Self::failure())?;
            tx.store("projections")
                .map_err(Self::database_error)?
                .add(
                    &JsValue::from_str(locator.as_str()),
                    Some(&JsValue::from_str(COMMITTED_LOCATOR)),
                )
                .await
                .map_err(Self::database_error)?;
            Ok(())
        }
        .await;
        Self::finish_write(tx, result).await
    }

    async fn require_empty(tx: &Transaction) -> Result<(), NookError> {
        for store in VaultGenerationStore::ALL {
            if tx
                .store(store.as_str())
                .map_err(Self::database_error)?
                .count(None)
                .await
                .map_err(Self::database_error)?
                != 0
            {
                return Err(Self::failure());
            }
        }
        Ok(())
    }

    async fn snapshot(database: &NookDatabase) -> Result<VaultGenerationImage, NookError> {
        let transaction = database
            .transaction(
                &VaultGenerationStore::ALL.map(VaultGenerationStore::as_str),
                TransactionMode::ReadOnly,
            )
            .map_err(Self::database_error)?;
        let image = Self::read(&transaction).await?;
        Self::finish(transaction).await?;
        Ok(image)
    }

    async fn read(transaction: &Transaction) -> Result<VaultGenerationImage, NookError> {
        let mut stores = BTreeMap::new();
        for store in VaultGenerationStore::ALL {
            let records = transaction
                .store(store.as_str())
                .map_err(Self::database_error)?;
            let keys = records
                .get_all_keys(None, None)
                .await
                .map_err(Self::database_error)?;
            let values = records
                .get_all(None, None)
                .await
                .map_err(Self::database_error)?;
            if keys.len() != values.len() {
                return Err(Self::failure());
            }
            let rows = Self::decode_rows(keys.into_iter().zip(values).collect())?;
            stores.insert(store, rows);
        }
        VaultGenerationImage::from_stores(stores).map_err(|_| Self::failure())
    }

    fn decode_rows(
        entries: Vec<(JsValue, JsValue)>,
    ) -> Result<Vec<(String, VaultGenerationValue)>, NookError> {
        let mut rows = Vec::with_capacity(entries.len());
        for (key, value) in entries {
            let key = Self::text(&key)?;
            let value = if value.is_string() {
                VaultGenerationValue::Text(Self::text(&value)?)
            } else if value.is_instance_of::<Uint8Array>() {
                VaultGenerationValue::Bytes(value.unchecked_into::<Uint8Array>().to_vec())
            } else if Array::is_array(&value) {
                let strings = Array::from(&value)
                    .iter()
                    .map(|item| Self::text(&item))
                    .collect::<Result<Vec<_>, _>>()?;
                VaultGenerationValue::TextList(strings)
            } else {
                return Err(Self::failure());
            };
            rows.push((key, value));
        }
        Ok(rows)
    }

    /// JS strings may contain lone UTF-16 surrogates. A lossy UTF-8
    /// conversion would make two distinct persisted values compare equal.
    fn text(value: &JsValue) -> Result<String, NookError> {
        let text = value.as_string().ok_or_else(Self::failure)?;
        if JsValue::from_str(&text) != *value {
            return Err(Self::failure());
        }
        Ok(text)
    }

    async fn stage(database: &NookDatabase, image: &VaultGenerationImage) -> Result<(), NookError> {
        let tx = database
            .transaction(&ALL_STORES, TransactionMode::ReadWrite)
            .map_err(Self::database_error)?;
        let result = Self::write_candidate(&tx, image).await;
        Self::finish_write(tx, result).await
    }

    async fn write_candidate(
        tx: &Transaction,
        image: &VaultGenerationImage,
    ) -> Result<(), NookError> {
        match Self::state(tx).await? {
            GenerationState::Active | GenerationState::Retained(_) | GenerationState::Retired => {
                return Err(Self::failure());
            }
            GenerationState::Staged => {}
            GenerationState::Empty => Self::require_empty(tx).await?,
        }
        for name in VaultGenerationStore::ALL {
            let store = tx.store(name.as_str()).map_err(Self::database_error)?;
            store.clear().await.map_err(Self::database_error)?;
            for (key, row) in image.rows(name) {
                let value = match row {
                    VaultGenerationValue::Text(text) => JsValue::from_str(text),
                    VaultGenerationValue::Bytes(bytes) => Uint8Array::from(bytes.as_slice()).into(),
                    VaultGenerationValue::TextList(strings) => strings
                        .iter()
                        .map(|s| JsValue::from_str(s))
                        .collect::<Array>()
                        .into(),
                };
                store
                    .add(&value, Some(&JsValue::from_str(key)))
                    .await
                    .map_err(Self::database_error)?;
            }
        }
        Self::set_state(tx, STAGED).await
    }

    async fn activate(
        database: &NookDatabase,
        locator: &nook_core::Sha256Hex,
    ) -> Result<(), NookError> {
        let tx = database
            .transaction(&ALL_STORES, TransactionMode::ReadWrite)
            .map_err(Self::database_error)?;
        let result = async {
            if Self::state(&tx).await? != GenerationState::Staged {
                return Err(Self::failure());
            }
            let reopened = Self::read(&tx).await?;
            if reopened.fingerprint() != *locator {
                return Err(Self::failure());
            }
            Self::set_state(&tx, ACTIVE).await
        }
        .await;
        Self::finish_write(tx, result).await
    }

    async fn set_state(transaction: &Transaction, state: &str) -> Result<(), NookError> {
        transaction
            .store(CONTROL)
            .map_err(Self::database_error)?
            .put(&JsValue::from_str(state), Some(&JsValue::from_str(STATE)))
            .await
            .map_err(Self::database_error)?;
        Ok(())
    }

    async fn finish_write(tx: Transaction, result: Result<(), NookError>) -> Result<(), NookError> {
        if let Err(error) = result {
            tx.abort().await.map_err(Self::database_error)?;
            return Err(error);
        }
        Self::finish(tx).await
    }

    async fn finish(tx: Transaction) -> Result<(), NookError> {
        if tx
            .done()
            .await
            .map_err(Self::database_error)?
            .is_committed()
        {
            Ok(())
        } else {
            Err(Self::failure())
        }
    }

    /// Only visit formats the running release knows by permanent name.
    /// Successfully committed predecessors count toward retention. Empty or
    /// partially staged destinations cannot displace a usable predecessor.
    async fn expired_generations() -> Result<Vec<String>, NookError> {
        Self::require_simple()?;
        if !Self::uses_isolated_layout() {
            return Ok(Vec::new());
        }
        let active = Self::open_active().await?;
        if Self::durable_state(&active).await? != GenerationState::Active {
            return Ok(Vec::new());
        }
        let mut older = Vec::new();
        for &generation in GenerationDatabase::MANAGED {
            if generation.name() == GenerationDatabase::CURRENT.name() {
                break;
            }
            older.push(NookDatabase::open_named_database(generation).await?);
        }
        Self::expired_from(&older).await
    }

    async fn expired_from(older: &[NookDatabase]) -> Result<Vec<String>, NookError> {
        let mut committed = Vec::new();
        for db in older {
            if let GenerationState::Retained(Some(seal)) = Self::durable_state(db).await? {
                committed.push((db, seal));
            }
        }
        let mut eligible = Vec::new();
        for (db, seal) in nook_core::VaultGenerationRetention::expired_predecessors(&committed) {
            if Self::snapshot(db).await?.fingerprint() == *seal {
                eligible.push(db.name());
            }
        }
        Ok(eligible)
    }

    pub(crate) async fn can_clean() -> Result<bool, NookError> {
        Ok(!Self::expired_generations().await?.is_empty())
    }

    pub(crate) async fn clean() -> Result<(), NookError> {
        if !Self::uses_isolated_layout() {
            return Ok(());
        }
        GenerationLock::run(Self::clean_under_lock()).await
    }

    async fn clean_under_lock() -> Result<(), NookError> {
        for generation in Self::expired_generations().await? {
            retirement::GenerationRetirement::exclusive(&generation).await?;
        }
        Ok(())
    }

    /// Explicit erase includes staged copies from a cancelled upgrade.
    pub(crate) async fn clear_browser_vaults() -> Result<(), NookError> {
        if !ConfiguredVaultApplication::simple_configured() || !Self::uses_isolated_layout() {
            return NookDatabase::clear_vault_db().await;
        }
        GenerationLock::run(Self::wipe_under_lock()).await
    }

    async fn wipe_under_lock() -> Result<(), NookError> {
        let names = iter::once(GenerationDatabase::Baseline.name()).chain(
            GenerationDatabase::MANAGED
                .iter()
                .map(|database| database.name()),
        );
        Self::delete_all(names).await
    }

    async fn delete_all<'a>(names: impl Iterator<Item = &'a str>) -> Result<(), NookError> {
        // Explicit erase must also work when a stored layout is too old or
        // damaged to open. Attempt every known name, including staged copies.
        let mut failed = false;
        for name in names {
            if rexie::Rexie::delete(name).await.is_err() {
                failed = true;
            }
        }
        if failed {
            return Err(NookError::IndexedDb(
                "Could not erase every vault generation".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests;
