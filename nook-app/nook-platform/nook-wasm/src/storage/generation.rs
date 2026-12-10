//! Upgrade the Simple app's local storage layout without mutating signed events,
//! wrapped keys or existing browser vault rows. The v3.0.1 build reads its native layout.
use super::NookDatabase;
use crate::{ConfiguredVaultApplication, NookError, SimpleVaultMigrationStatus};
use js_sys::{Array, JsString, Object, Uint8Array};
use nook_core::{
    VaultGenerationFormat, VaultGenerationImage, VaultGenerationStore, VaultGenerationValue,
};
use rexie::{Transaction, TransactionMode};
use std::collections::BTreeMap;
use wasm_bindgen::JsCast;

pub(crate) mod inventory;
mod retirement;
mod route;
use super::browser_lock::BrowserStorageLock;
use route::GenerationRoute;

pub(super) const CONTROL: &str = "generation";
const STATE: &str = "state";
const SOURCE_DATABASE: &str = "source_database";
// Reserved projection metadata. Historical readers address their own named projection keys.
const COMMITTED_LOCATOR: &str = "simple_generation_2_committed_image_sha256";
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
    pub(super) fn for_format(format: VaultGenerationFormat) -> Self {
        match format {
            VaultGenerationFormat::Baseline => Self::BaselineInspection,
            VaultGenerationFormat::Isolated => Self::IsolatedV2,
        }
    }

    fn locator_key(self) -> Result<&'static str, NookError> {
        match self {
            Self::Baseline | Self::BaselineInspection => Err(SimpleGeneration::failure()),
            Self::IsolatedV2 => Ok(COMMITTED_LOCATOR),
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Baseline | Self::BaselineInspection => "nook_db",
            Self::IsolatedV2 => "nook_simple_generation_2",
        }
    }
}

#[derive(PartialEq, Eq)]
pub(crate) enum GenerationState {
    Empty,
    Staged,
    Active,
    Retained(Option<nook_core::Sha256Hex>),
    Retired,
}

impl nook_app_common::Versioned for GenerationState {
    const ID: &'static str = "browser-generation-state";
    const VERSION: &'static str = "1.0.0";
}

impl GenerationState {
    /// Existing `IndexedDB` rows store plain strings. An empty generation has no row.
    fn stored(&self) -> Option<String> {
        match self {
            Self::Empty => None,
            Self::Staged => Some("staged".to_owned()),
            Self::Active => Some("active".to_owned()),
            Self::Retained(None) => Some("retained".to_owned()),
            Self::Retained(Some(seal)) => Some(format!("retained:{seal}")),
            Self::Retired => Some("retired".to_owned()),
        }
    }
}

enum MigrationChoice {
    Inspect,
    Upgrade,
}

pub(crate) struct SimpleGeneration;

impl SimpleGeneration {
    pub(crate) const fn native_format() -> nook_core::VaultGenerationFormat {
        #[cfg(feature = "next-vault-generation")]
        const NATIVE_FORMAT: nook_core::VaultGenerationFormat =
            nook_core::VaultGenerationFormat::Isolated;
        #[cfg(not(feature = "next-vault-generation"))]
        const NATIVE_FORMAT: nook_core::VaultGenerationFormat =
            nook_core::VaultGenerationFormat::Baseline;
        NATIVE_FORMAT
    }

    pub(super) const fn uses_isolated_layout() -> bool {
        !matches!(Self::native_format(), VaultGenerationFormat::Baseline)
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
            .get(JsString::from(STATE).into())
            .await
            .map_err(Self::database_error)?;
        match value {
            None => Ok(GenerationState::Empty),
            Some(value) => match value.as_string().as_deref() {
                Some("active") => Ok(GenerationState::Active),
                Some("retired") => Ok(GenerationState::Retired),
                Some("staged") => Ok(GenerationState::Staged),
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
        // Missing control metadata is not evidence of a fresh database. Fail
        // closed if a supposedly empty generation still owns product rows or
        // publication metadata, before choosing an older source or restaging.
        if state == GenerationState::Empty {
            let tx = database
                .transaction(&ALL_STORES, TransactionMode::ReadOnly)
                .map_err(Self::database_error)?;
            Self::require_empty(&tx).await?;
            Self::finish(tx).await?;
        }
        match (database.version().map_err(Self::database_error)?, &state) {
            (1, _) | (2, GenerationState::Retired) => Ok(state),
            _ => Err(Self::failure()),
        }
    }

    pub(super) async fn open_active() -> Result<NookDatabase, NookError> {
        let database = NookDatabase::open_named_database(GenerationDatabase::for_format(
            Self::native_format(),
        ))
        .await?;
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
        BrowserStorageLock::VaultGeneration
            .run(Self::open_or_migrate(MigrationChoice::Inspect))
            .await
    }

    pub(crate) async fn migrate() -> Result<(), NookError> {
        Self::require_simple()?;
        if !Self::uses_isolated_layout() {
            return Ok(());
        }
        match BrowserStorageLock::VaultGeneration
            .run(Self::open_or_migrate(MigrationChoice::Upgrade))
            .await?
        {
            SimpleVaultMigrationStatus::Ready => Ok(()),
            _ => Err(Self::failure()),
        }
    }

    async fn open_or_migrate(
        choice: MigrationChoice,
    ) -> Result<SimpleVaultMigrationStatus, NookError> {
        let target = NookDatabase::open_named_database(GenerationDatabase::for_format(
            Self::native_format(),
        ))
        .await?;
        let state = Self::durable_state(&target).await?;
        match state {
            GenerationState::Active | GenerationState::Retained(_) => {
                return Ok(SimpleVaultMigrationStatus::Ready);
            }
            GenerationState::Retired => return Ok(SimpleVaultMigrationStatus::Retired),
            GenerationState::Staged
                if GenerationRoute::recover_staged(Self::native_format(), &target).await? =>
            {
                return Ok(SimpleVaultMigrationStatus::Ready);
            }
            GenerationState::Empty | GenerationState::Staged => {}
        }
        let (format, source) = GenerationRoute::source_for(Self::native_format()).await?;
        GenerationRoute::between(format, Self::native_format())?
            .decide(&source, &target, state, choice)
            .await
    }

    async fn require_empty(tx: &Transaction) -> Result<(), NookError> {
        for store in ALL_STORES {
            if tx
                .store(store)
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
            let rows =
                Self::decode_rows(&keys.into_iter().collect(), &values.into_iter().collect())?;
            stores.insert(store, rows);
        }
        VaultGenerationImage::from_stores(stores).map_err(|_| Self::failure())
    }

    fn decode_rows(
        keys: &Array,
        values: &Array,
    ) -> Result<Vec<(String, VaultGenerationValue)>, NookError> {
        if keys.length() != values.length() {
            return Err(Self::failure());
        }
        let mut rows = Vec::with_capacity(keys.length() as usize);
        for (key, value) in keys.iter().zip(values.iter()) {
            let key = key.dyn_into::<JsString>().map_err(|_| Self::failure())?;
            let key = Self::text(&key)?;
            let row = if let Some(text) = value.dyn_ref::<JsString>() {
                VaultGenerationValue::Text(Self::text(text)?)
            } else if let Some(bytes) = value.dyn_ref::<Uint8Array>() {
                VaultGenerationValue::Bytes(bytes.to_vec())
            } else if let Some(list) = value.dyn_ref::<Array>() {
                let strings = list
                    .iter()
                    .map(|item| {
                        let string = item.dyn_into::<JsString>().map_err(|_| Self::failure())?;
                        Self::text(&string)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                VaultGenerationValue::TextList(strings)
            } else {
                return Err(Self::failure());
            };
            rows.push((key, row));
        }
        Ok(rows)
    }

    /// JS strings may contain lone UTF-16 surrogates. A lossy UTF-8
    /// conversion would make two distinct persisted values compare equal.
    fn text(value: &JsString) -> Result<String, NookError> {
        let text = String::from(value);
        if !Object::is(value, &JsString::from(text.as_str())) {
            return Err(Self::failure());
        }
        Ok(text)
    }

    async fn stage(
        database: &NookDatabase,
        image: &VaultGenerationImage,
        source_database: &str,
    ) -> Result<(), NookError> {
        let tx = database
            .transaction(&ALL_STORES, TransactionMode::ReadWrite)
            .map_err(Self::database_error)?;
        let result = Self::write_candidate(&tx, image, source_database).await;
        Self::finish_write(tx, result).await
    }

    async fn write_candidate(
        tx: &Transaction,
        image: &VaultGenerationImage,
        source_database: &str,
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
                    VaultGenerationValue::Text(text) => JsString::from(text.as_str()).into(),
                    VaultGenerationValue::Bytes(bytes) => Uint8Array::from(bytes.as_slice()).into(),
                    VaultGenerationValue::TextList(strings) => strings
                        .iter()
                        .map(|s| JsString::from(s.as_str()))
                        .collect::<Array>()
                        .into(),
                };
                store
                    .add(&value, Some(&JsString::from(key)))
                    .await
                    .map_err(Self::database_error)?;
            }
        }
        tx.store(CONTROL)
            .map_err(Self::database_error)?
            .put(
                &JsString::from(source_database),
                Some(&JsString::from(SOURCE_DATABASE)),
            )
            .await
            .map_err(Self::database_error)?;
        Self::set_state(tx, &GenerationState::Staged).await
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
            Self::set_state(&tx, &GenerationState::Active).await
        }
        .await;
        Self::finish_write(tx, result).await
    }

    async fn set_state(
        transaction: &Transaction,
        state: &GenerationState,
    ) -> Result<(), NookError> {
        let stored = state.stored().ok_or_else(Self::failure)?;
        transaction
            .store(CONTROL)
            .map_err(Self::database_error)?
            .put(
                &JsString::from(stored.as_str()),
                Some(&JsString::from(STATE)),
            )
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
        let history = Self::native_format().lineage();
        for &format in history.formats() {
            if format != VaultGenerationFormat::Baseline && format != Self::native_format() {
                older.push(
                    NookDatabase::open_named_database(GenerationDatabase::for_format(format))
                        .await?,
                );
            }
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
        BrowserStorageLock::VaultGeneration
            .run(Self::clean_under_lock())
            .await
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
        BrowserStorageLock::VaultGeneration
            .run(Self::wipe_under_lock())
            .await
    }

    async fn wipe_under_lock() -> Result<(), NookError> {
        let history = Self::native_format().lineage();
        let names = history
            .formats()
            .iter()
            .map(|format| GenerationDatabase::for_format(*format).name());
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
pub(super) mod browser_tests;
