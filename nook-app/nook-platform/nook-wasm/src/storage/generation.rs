//! Upgrade the Simple app's local storage layout without mutating signed events,
//! wrapped keys or existing browser vault rows. The v3.0.1 build reads its native layout.
use super::NookDatabase;
use crate::{ConfiguredVaultApplication, NookError, SimpleVaultMigrationStatus};
use js_sys::{Array, JsString, Object, Uint8Array};
use nook_core::{
    VaultGenerationImage, VaultGenerationMigrationError, VaultGenerationStore, VaultGenerationValue,
};
use rexie::{Transaction, TransactionMode};
use std::collections::BTreeMap;
use std::iter;
use wasm_bindgen::JsCast;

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
        matches!(
            nook_core::VaultGenerationFormat::Baseline.open_with(Self::native_format()),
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
            .get(JsString::from(STATE).into())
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
            .get(JsString::from(COMMITTED_LOCATOR).into())
            .await
            .map_err(Self::database_error)?;
        let locator = value
            .map(|value| {
                let text = value.dyn_into::<JsString>().map_err(|_| Self::failure())?;
                nook_core::Sha256Hex::parse(&Self::text(&text)?).map_err(|_| Self::failure())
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
                    &JsString::from(locator.as_str()),
                    Some(&JsString::from(COMMITTED_LOCATOR)),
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
            .put(&JsString::from(state), Some(&JsString::from(STATE)))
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
mod browser_tests {
    //! Actual browser transactions are required to exercise IDB snapshot lifetime.
    use super::*;
    use nook_core::CompactToken;
    use rexie::{ObjectStore, Rexie};
    use std::rc::Rc;
    use wasm_bindgen_test::wasm_bindgen_test;

    struct BrowserFixture;

    impl BrowserFixture {
        async fn database() -> anyhow::Result<NookDatabase> {
            let name = format!("nook-generation-test-{}", CompactToken::generate()?);
            let mut builder = Rexie::builder(&name).version(1);
            for name in ALL_STORES {
                builder = builder.add_object_store(ObjectStore::new(name));
            }
            Ok(NookDatabase {
                connection: Rc::new(builder.build().await?),
            })
        }

        async fn put(db: &NookDatabase, key: &str, value: &str) -> anyhow::Result<()> {
            let tx = db.transaction(&["vault"], TransactionMode::ReadWrite)?;
            tx.store("vault")?
                .put(&JsString::from(value), Some(&JsString::from(key)))
                .await?;
            SimpleGeneration::finish(tx).await?;
            Ok(())
        }
    }

    #[wasm_bindgen_test]
    async fn activation_reopens_distinct_store_and_preserves_original() -> anyhow::Result<()> {
        let source = BrowserFixture::database().await?;
        let candidate = BrowserFixture::database().await?;
        BrowserFixture::put(&source, "vault_registry", r#"{"vaults":[]}"#).await?;
        let original = SimpleGeneration::snapshot(&source).await?;
        SimpleGeneration::transfer(&source, &candidate, &original).await?;
        assert!(SimpleGeneration::durable_state(&candidate).await? == GenerationState::Active);
        original.verify(&SimpleGeneration::snapshot(&candidate).await?)?;
        let committed_source = SimpleGeneration::snapshot(&source).await?;
        assert_eq!(
            SimpleGeneration::locator(&source).await?,
            Some(original.fingerprint())
        );
        let legacy_records: Vec<_> = committed_source.rows(VaultGenerationStore::Vault).collect();
        assert_eq!(legacy_records.len(), 1);
        assert!(
            matches!(legacy_records[0], ("vault_registry", VaultGenerationValue::Text(raw)) if raw == r#"{"vaults":[]}"#)
        );
        BrowserFixture::put(&candidate, "active_vault_id", "new-generation-edit").await?;
        committed_source.verify(&SimpleGeneration::snapshot(&source).await?)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn stale_source_and_interrupted_stage_cannot_activate_or_erase_edits()
    -> anyhow::Result<()> {
        let source = BrowserFixture::database().await?;
        let candidate = BrowserFixture::database().await?;
        BrowserFixture::put(&source, "active_vault_id", "before").await?;
        let original = SimpleGeneration::snapshot(&source).await?;
        let locator = SimpleGeneration::seal(&candidate, &original).await?;
        BrowserFixture::put(&source, "active_vault_id", "after").await?;
        assert!(
            SimpleGeneration::publish_source(&source, &original, &locator)
                .await
                .is_err()
        );
        assert!(SimpleGeneration::locator(&source).await?.is_none());
        assert!(SimpleGeneration::durable_state(&candidate).await? == GenerationState::Staged);
        let latest = SimpleGeneration::snapshot(&source).await?;
        assert!(
            SimpleGeneration::decide(
                &source,
                &candidate,
                GenerationState::Staged,
                MigrationChoice::Inspect
            )
            .await?
                == SimpleVaultMigrationStatus::MigrationRequired
        );
        SimpleGeneration::transfer(&source, &candidate, &latest).await?;
        latest.verify(&SimpleGeneration::snapshot(&candidate).await?)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn crash_after_source_commit_activates_exact_sealed_bytes_without_losing_new_old_client_edits()
    -> anyhow::Result<()> {
        let source = BrowserFixture::database().await?;
        let candidate = BrowserFixture::database().await?;
        BrowserFixture::put(&source, "active_vault_id", "first").await?;
        let original = SimpleGeneration::snapshot(&source).await?;
        let locator = SimpleGeneration::seal(&candidate, &original).await?;
        SimpleGeneration::publish_source(&source, &original, &locator).await?;
        // Simulate process loss before target activation, followed by an old
        // release saving a new edit after the commit point.
        BrowserFixture::put(&source, "active_vault_id", "later").await?;
        let saved = SimpleGeneration::snapshot(&source).await?;
        assert!(
            SimpleGeneration::decide(
                &source,
                &candidate,
                GenerationState::Staged,
                MigrationChoice::Inspect
            )
            .await?
                == SimpleVaultMigrationStatus::Ready
        );
        original.verify(&SimpleGeneration::snapshot(&candidate).await?)?;
        saved.verify(&SimpleGeneration::snapshot(&source).await?)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn candidate_modified_after_source_commit_can_never_be_activated() -> anyhow::Result<()> {
        let source = BrowserFixture::database().await?;
        let candidate = BrowserFixture::database().await?;
        let original = SimpleGeneration::snapshot(&source).await?;
        let locator = SimpleGeneration::seal(&candidate, &original).await?;
        SimpleGeneration::publish_source(&source, &original, &locator).await?;
        BrowserFixture::put(&candidate, "changed", "value").await?;
        assert!(
            SimpleGeneration::decide(
                &source,
                &candidate,
                GenerationState::Staged,
                MigrationChoice::Inspect
            )
            .await
            .is_err()
        );
        assert!(SimpleGeneration::durable_state(&candidate).await? == GenerationState::Staged);
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn empty_source_with_uncommitted_stage_cannot_overwrite_surviving_copy()
    -> anyhow::Result<()> {
        let source = BrowserFixture::database().await?;
        let candidate = BrowserFixture::database().await?;
        BrowserFixture::put(&source, "active_vault_id", "survives").await?;
        let original = SimpleGeneration::snapshot(&source).await?;
        SimpleGeneration::seal(&candidate, &original).await?;
        let tx = source.transaction(&["vault"], TransactionMode::ReadWrite)?;
        tx.store("vault")?.clear().await?;
        SimpleGeneration::finish(tx).await?;
        assert!(
            SimpleGeneration::decide(
                &source,
                &candidate,
                GenerationState::Staged,
                MigrationChoice::Inspect
            )
            .await
            .is_err()
        );
        original.verify(&SimpleGeneration::snapshot(&candidate).await?)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn concurrent_migrators_hold_one_browser_lock_until_their_operations_finish()
    -> anyhow::Result<()> {
        use std::cell::RefCell;
        let trace = Rc::new(RefCell::new(Vec::new()));
        let first = Rc::clone(&trace);
        let second = Rc::clone(&trace);
        let wait = async move {
            first.borrow_mut().push("first lock");
            gloo_timers::future::TimeoutFuture::new(10).await;
            first.borrow_mut().push("first done");
            Ok(())
        };
        let next = async move {
            second.borrow_mut().push("second lock");
            Ok(())
        };
        let (a, b) = futures_util::join!(GenerationLock::run(wait), GenerationLock::run(next));
        a?;
        b?;
        assert_eq!(*trace.borrow(), ["first lock", "first done", "second lock"]);
        Ok(())
    }

    impl BrowserFixture {
        async fn retain(db: &NookDatabase) -> anyhow::Result<()> {
            let tx = db.transaction(&ALL_STORES, TransactionMode::ReadWrite)?;
            let seal = SimpleGeneration::read(&tx).await?.fingerprint();
            SimpleGeneration::set_state(&tx, &format!("retained:{seal}")).await?;
            SimpleGeneration::finish(tx).await?;
            Ok(())
        }

        async fn mark(db: &NookDatabase, state: &str) -> anyhow::Result<()> {
            let tx = db.transaction(&[CONTROL], TransactionMode::ReadWrite)?;
            SimpleGeneration::set_state(&tx, state).await?;
            SimpleGeneration::finish(tx).await?;
            Ok(())
        }
    }

    #[wasm_bindgen_test]
    async fn exclusive_cleanup_fences_old_writers_and_keeps_two_predecessors() -> anyhow::Result<()>
    {
        let mut old = Vec::new();
        for _ in 0..4 {
            let db = BrowserFixture::database().await?;
            BrowserFixture::put(&db, "vault_registry", r#"{"vaults":[]}"#).await?;
            BrowserFixture::retain(&db).await?;
            old.push(db);
        }
        let names = SimpleGeneration::expired_from(&old).await?;
        assert_eq!(names, [old[0].name(), old[1].name()]);
        for name in &names {
            retirement::GenerationRetirement::exclusive(name).await?;
            let retired = Rexie::builder(name).build().await?;
            assert_eq!(retired.version()?, 2);
            assert_eq!(retired.store_names(), [CONTROL]);
            retired.close();
            assert!(Rexie::builder(name).version(1).build().await.is_err());
        }
        assert!(
            BrowserFixture::put(&old[0], "late", "must not be written")
                .await
                .is_err()
        );
        for retained in &old[2..] {
            assert!(matches!(
                SimpleGeneration::durable_state(retained).await?,
                GenerationState::Retained(Some(_))
            ));
            assert!(!SimpleGeneration::snapshot(retained).await?.is_empty());
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn pending_provider_edit_aborts_retirement_and_preserves_database_version()
    -> anyhow::Result<()> {
        let db = BrowserFixture::database().await?;
        let tx = db.transaction(&["outbox"], TransactionMode::ReadWrite)?;
        tx.store("outbox")?
            .put(
                &JsString::from("event"),
                Some(&JsString::from("outbox:provider:event")),
            )
            .await?;
        SimpleGeneration::finish(tx).await?;
        BrowserFixture::retain(&db).await?;
        let name = db.name();
        assert!(
            retirement::GenerationRetirement::exclusive(&name)
                .await
                .is_err()
        );
        let reopened = Rexie::builder(&name).version(1).build().await?;
        let tx = reopened.transaction(&["outbox"], TransactionMode::ReadOnly)?;
        assert_eq!(tx.store("outbox")?.count(None).await?, 1);
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn blocked_retirement_cannot_delete_after_reporting_failure() -> anyhow::Result<()> {
        let db = BrowserFixture::database().await?;
        BrowserFixture::retain(&db).await?;
        let name = db.name();
        // A raw old connection deliberately doesn't install Rexie's auto-close.
        let blocking = idb::Factory::new()?.open(&name, Some(1))?.await?;
        assert!(
            retirement::GenerationRetirement::exclusive(&name)
                .await
                .is_err()
        );
        blocking.close();
        let reopened = Rexie::builder(&name).version(1).build().await?;
        assert!(reopened.store_names().iter().any(|s| s == "vault"));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn full_wipe_clears_legacy_staged_and_retired_databases() -> anyhow::Result<()> {
        let legacy = BrowserFixture::database().await?;
        let staged = BrowserFixture::database().await?;
        let retired = BrowserFixture::database().await?;
        BrowserFixture::put(&legacy, "device_id", "legacy").await?;
        BrowserFixture::mark(&staged, "staged").await?;
        BrowserFixture::retain(&retired).await?;
        let names = [legacy.name(), staged.name(), retired.name()];
        retirement::GenerationRetirement::exclusive(&names[2]).await?;
        SimpleGeneration::delete_all(names.iter().map(String::as_str)).await?;
        for name in &names {
            let fresh = Rexie::builder(name).version(1).build().await?;
            assert!(fresh.store_names().is_empty());
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn rejects_nonroundtripping_dom_strings_in_keys_values_and_lists() {
        let lone = JsString::from_char_code(&[0xD800]);
        let ordinary = Array::of1(&JsString::from("text"));
        let invalid = Array::of1(&lone);
        let invalid_list = Array::of1(&invalid);
        for (keys, values) in [
            (&invalid, &ordinary),
            (&ordinary, &invalid),
            (&ordinary, &invalid_list),
        ] {
            assert!(SimpleGeneration::decode_rows(keys, values).is_err());
        }
    }

    #[wasm_bindgen_test]
    async fn independent_local_edit_disqualifies_retirement_even_without_outbox()
    -> anyhow::Result<()> {
        let db = BrowserFixture::database().await?;
        BrowserFixture::retain(&db).await?;
        BrowserFixture::put(&db, "active_vault_id", "independent edit").await?;
        let before = SimpleGeneration::snapshot(&db).await?;
        let name = db.name();
        assert!(
            retirement::GenerationRetirement::exclusive(&name)
                .await
                .is_err()
        );
        let reopened = NookDatabase {
            connection: Rc::new(Rexie::builder(&name).version(1).build().await?),
        };
        before.verify(&SimpleGeneration::snapshot(&reopened).await?)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn a_retained_generation_without_a_seal_is_never_deleted() -> anyhow::Result<()> {
        let db = BrowserFixture::database().await?;
        BrowserFixture::mark(&db, "retained").await?;
        let name = db.name();
        assert!(
            retirement::GenerationRetirement::exclusive(&name)
                .await
                .is_err()
        );
        let reopened = Rexie::builder(&name).version(1).build().await?;
        assert!(reopened.store_names().iter().any(|s| s == "vault"));
        Ok(())
    }
}
