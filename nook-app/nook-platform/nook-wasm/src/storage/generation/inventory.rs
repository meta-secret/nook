//! Explicit, read-only inspection. The normal vault opener initializes storage
//! and is intentionally never called here.
use super::{
    COMMITTED_LOCATOR, CONTROL, GenerationConnection, GenerationDatabase, GenerationState,
    PRODUCT_STORES, STATE,
};
use crate::storage::BrowserStoreFailure;
use crate::storage::keyring::{KEYRING_DIRECTORY_KEY, LOCAL_KEY_STORE_KEY};
use futures_util::{
    future::{Either, select},
    pin_mut,
};
use gloo_timers::future::TimeoutFuture;
use idb::{Database, Event, Factory, KeyRange, Query, Request, Transaction, TransactionMode};
use js_sys::{Array, Error, JsString, Promise};
use nook_core::simple_release::compatibility::{
    SimpleKeyringEvidence, SimpleKeyringHeader, SimpleLocalContents, SimpleLocalGeneration,
    SimpleLocalInventory, SimpleLocalMigration, SimpleLocalState,
};
use nook_core::{Sha256Hex, VaultGenerationFormat};
use std::future::Future;
use wasm_bindgen::{JsCast, prelude::wasm_bindgen};
use wasm_bindgen_futures::JsFuture;

mod local_key_store;
mod outbox;
use local_key_store::LocalKeyStoreReader;
use outbox::OutboxInspection;

#[wasm_bindgen]
extern "C" {
    type DatabaseInfo;
    #[wasm_bindgen(method, getter, catch)]
    fn name(this: &DatabaseInfo) -> Result<Option<JsString>, Error>;
    #[wasm_bindgen(catch, js_namespace = indexedDB, js_name = databases)]
    fn list_databases() -> Result<Promise<Array<DatabaseInfo>>, Error>;
}

mod error;
use error::InventoryError;

struct Observed {
    group: SimpleLocalGeneration,
    source_locator: bool,
}

pub(crate) struct DeviceInventory;

impl DeviceInventory {
    const FORMATS: [VaultGenerationFormat; 2] = [
        VaultGenerationFormat::Baseline,
        VaultGenerationFormat::Isolated,
    ];

    pub(crate) async fn inspect() -> SimpleLocalInventory {
        if !crate::ConfiguredVaultApplication::can_inspect_simple_copies() {
            return SimpleLocalInventory::Unavailable;
        }
        Self::inspect_names(
            Self::FORMATS
                .map(GenerationDatabase::from)
                .map(GenerationConnection::from),
            Self::names().await,
        )
        .await
    }

    async fn inspect_names(
        known: [GenerationConnection<'_>; 2],
        listed: Result<Vec<JsString>, InventoryError>,
    ) -> SimpleLocalInventory {
        let Ok(list) = listed else {
            return SimpleLocalInventory::Unavailable;
        };
        // This build cannot assess an unrecognized Nook-owned generation.
        if list.iter().any(|item| {
            item.starts_with("nook_simple_generation_", 0) && !known.iter().any(|name| name == item)
        }) {
            return SimpleLocalInventory::Unavailable;
        }
        let mut observed = Vec::new();
        for (format, name) in Self::FORMATS.into_iter().zip(known) {
            let group = if list.iter().any(|item| name == *item) {
                name.inspect_existing(format)
                    .await
                    .unwrap_or_else(|_| Observed::from(format))
            } else {
                Self::absent(format, SimpleLocalState::Missing)
            };
            observed.push(group);
        }
        if let [baseline, isolated] = observed.as_mut_slice()
            && baseline.source_locator
        {
            if baseline.group.state == SimpleLocalState::Active
                && isolated.group.state == SimpleLocalState::Active
            {
                baseline.group.state = SimpleLocalState::Retained;
            } else if matches!(
                isolated.group.state,
                SimpleLocalState::Missing | SimpleLocalState::Empty
            ) {
                baseline.group.migration = SimpleLocalMigration::Blocked;
            }
        }
        SimpleLocalInventory::Observed {
            generations: observed.into_iter().map(|item| item.group).collect(),
        }
    }

    async fn names() -> Result<Vec<JsString>, InventoryError> {
        let list =
            JsFuture::from(list_databases().map_err(|_exception| InventoryError::Enumeration)?);
        pin_mut!(list);
        let list = match select(list, TimeoutFuture::new(3000)).await {
            Either::Left((result, _)) => {
                result.map_err(|_exception| InventoryError::EnumerationRejected)?
            }
            Either::Right(_) => return Err(InventoryError::EnumerationTimeout),
        };
        if !Array::is_array(&list) {
            return Err(InventoryError::InvalidListing);
        }
        // Never export or log database names, including other same-origin apps.
        list.iter()
            .map(|info| {
                info.name()
                    .map_err(|_exception| InventoryError::DatabaseName)?
                    .ok_or(InventoryError::DatabaseName)
            })
            .collect()
    }

    fn absent(format: VaultGenerationFormat, state: SimpleLocalState) -> Observed {
        Observed {
            group: SimpleLocalGeneration {
                format,
                state,
                contents: SimpleLocalContents::None,
                keyring: SimpleKeyringHeader::Absent,
                keyring_evidence: SimpleKeyringEvidence::Absent,
                migration: SimpleLocalMigration::Unknown,
            },
            source_locator: false,
        }
    }
}

impl From<nook_core::VaultGenerationFormatV1> for Observed {
    fn from(format: VaultGenerationFormat) -> Self {
        Self {
            group: SimpleLocalGeneration {
                format,
                state: SimpleLocalState::Unknown,
                contents: SimpleLocalContents::Unknown,
                keyring: SimpleKeyringHeader::Unknown,
                keyring_evidence: SimpleKeyringEvidence::Unchecked,
                migration: SimpleLocalMigration::Unknown,
            },
            source_locator: false,
        }
    }
}

impl GenerationConnection<'_> {
    async fn inspect_existing(
        self,
        format: VaultGenerationFormat,
    ) -> Result<Observed, InventoryError> {
        let db = DeviceInventory::open_existing(self.name).await?;
        let result = DeviceInventory::read(&db, format, 3000).await;
        db.close();
        result
    }
}

impl DeviceInventory {
    async fn open_existing(name: &str) -> Result<Database, InventoryError> {
        use std::{cell::Cell, rc::Rc};

        let mut request = Factory::new()
            .map_err(|source| InventoryError::Open(source.into()))?
            .open(name, None)
            .map_err(|source| InventoryError::Open(source.into()))?;
        let upgrade = Rc::new(Cell::new(Ok(())));
        let status = Rc::clone(&upgrade);
        request.on_upgrade_needed(move |event| {
            // Enumeration is a snapshot. If another tab deleted this database,
            // abort the native creation transaction synchronously, including on timeout.
            let aborted = event
                .target()
                .and_then(|request| request.transaction().ok_or(idb::Error::TransactionNotFound))
                .and_then(Transaction::abort);
            if let Err(source) = aborted {
                status.set(Err(BrowserStoreFailure::from(source)));
                wasm_bindgen::throw_str("Cannot inspect missing database");
            }
        });
        let (sender, receiver) = flume::bounded(1);
        // Native IDB opens cannot be cancelled. Drain a delayed success and
        // immediately close it if the waiting inspection has timed out.
        wasm_bindgen_futures::spawn_local(async move {
            let result = request.await;
            let result = match (upgrade.replace(Ok(())), result) {
                (Ok(()), result) => result.map_err(|source| InventoryError::Open(source.into())),
                (Err(failure), Err(source)) => Err(InventoryError::Upgrade {
                    failure,
                    completion: source.into(),
                }),
                (Err(failure), Ok(db)) => {
                    db.close();
                    Err(InventoryError::Open(failure))
                }
            };
            if let Err(flume::TrySendError::Disconnected(Ok(db))) = sender.try_send(result) {
                db.close();
            }
        });
        let wait = receiver.recv_async();
        pin_mut!(wait);
        match select(wait, TimeoutFuture::new(3000)).await {
            Either::Left((Ok(result), _)) => result,
            Either::Left((Err(source), _)) => Err(InventoryError::Interrupted(source)),
            Either::Right(_) => Err(InventoryError::OpenTimeout),
        }
    }

    async fn read(
        db: &Database,
        format: VaultGenerationFormat,
        timeout_ms: u32,
    ) -> Result<Observed, InventoryError> {
        let mut names = db.store_names();
        names.sort();
        let managed = format != VaultGenerationFormat::Baseline;
        let version = db
            .version()
            .map_err(|source| InventoryError::ReadSchema(source.into()))?;
        let tombstone = managed && version == 2 && names.as_slice() == [CONTROL];
        let mut expected = PRODUCT_STORES.to_vec();
        if managed {
            expected.push(CONTROL);
        }
        expected.sort_unstable();
        if tombstone {
            expected = vec![CONTROL];
        }
        if (managed && version != 1 && !tombstone)
            || (!managed && !(1..=2).contains(&version))
            || names != expected
        {
            return Err(InventoryError::UnsupportedSchema);
        }
        let tx = db
            .transaction(&expected, TransactionMode::ReadOnly)
            .map_err(|source| InventoryError::StartTransaction(source.into()))?;
        for &name in &expected {
            let store = tx
                .object_store(name)
                .map_err(|source| InventoryError::ReadSchema(source.into()))?;
            if store
                .key_path()
                .map_err(|source| InventoryError::ReadSchema(source.into()))?
                .is_some()
                || store.auto_increment()
                || !store.index_names().is_empty()
            {
                return Err(InventoryError::UnsupportedSchema);
            }
        }
        let abort = tx
            .object_store(expected.first().ok_or(InventoryError::UnsupportedSchema)?)
            .map_err(|source| InventoryError::ReadSchema(source.into()))?
            .transaction();
        Self::bounded_read(abort, timeout_ms, async move {
            if tombstone {
                let stored = Self::marker(&tx, CONTROL, STATE)
                    .await?
                    .ok_or(InventoryError::InvalidState)?;
                Self::finish(tx).await?;
                let GenerationState::Retired = GenerationState::try_from(stored.as_str())
                    .map_err(|source| InventoryError::DecodeState(Box::new(source)))?
                else {
                    return Err(InventoryError::InvalidState);
                };
                return Ok(Self::absent(format, SimpleLocalState::Retired));
            }
            Self::read_contents(tx, format).await
        })
        .await
    }

    /// If another tab holds the writer transaction, abort only this read. Its
    /// pending native request callbacks stay alive until the browser settles them.
    async fn bounded_read(
        abort: Transaction,
        timeout_ms: u32,
        read: impl Future<Output = Result<Observed, InventoryError>> + 'static,
    ) -> Result<Observed, InventoryError> {
        let (sender, receiver) = flume::bounded(1);
        wasm_bindgen_futures::spawn_local(async move {
            let _result = sender.try_send(read.await);
        });
        let wait = receiver.recv_async();
        pin_mut!(wait);
        let failure = match select(wait, TimeoutFuture::new(timeout_ms)).await {
            Either::Left((Ok(result), _)) => return result,
            Either::Left((Err(source), _)) => InventoryError::Interrupted(source),
            Either::Right(_) => InventoryError::ReadTimeout,
        };
        match abort.abort() {
            Ok(_) => Err(failure),
            Err(source) => Err(InventoryError::Rollback {
                primary: Box::new(failure),
                abort: source.into(),
            }),
        }
    }

    async fn read_contents(
        tx: Transaction,
        format: VaultGenerationFormat,
    ) -> Result<Observed, InventoryError> {
        let managed = format != VaultGenerationFormat::Baseline;
        let mut state = SimpleLocalState::Active;
        if managed {
            state = match Self::marker(&tx, CONTROL, STATE).await?.as_deref() {
                None if Self::count(&tx, CONTROL, None).await? == 0 => SimpleLocalState::Empty,
                Some(stored) => match GenerationState::try_from(stored)
                    .map_err(|source| InventoryError::DecodeState(Box::new(source)))?
                {
                    GenerationState::Active => SimpleLocalState::Active,
                    GenerationState::Staged => SimpleLocalState::Staged,
                    GenerationState::Retained(_) => SimpleLocalState::Retained,
                    GenerationState::Empty | GenerationState::Retired => {
                        return Err(InventoryError::InvalidState);
                    }
                },
                None => return Err(InventoryError::InvalidState),
            };
        }
        if state == SimpleLocalState::Staged {
            let mut result = Observed::from(format);
            result.group.state = state;
            Self::finish(tx).await?;
            return Ok(result);
        }
        let mut rows = 0_u64;
        for store in PRODUCT_STORES {
            rows += u64::from(Self::count(&tx, store, None).await?);
        }
        let baseline_locator = if managed {
            false
        } else {
            Self::marker(&tx, "projections", COMMITTED_LOCATOR)
                .await?
                .map(|hash| Sha256Hex::parse(&hash).map_err(InventoryError::InvalidLocator))
                .transpose()?
                .is_some()
        };
        if !managed && baseline_locator {
            rows = rows.saturating_sub(1);
        }
        if state == SimpleLocalState::Empty && rows != 0 {
            return Err(InventoryError::InvalidState);
        }
        if !managed && rows == 0 {
            state = SimpleLocalState::Empty;
        }
        // Count matching keys without ever materializing store IDs or vault YAML.
        let vault = Self::has_prefix(&tx, "vault", "vault:", "vault;", true).await?;
        let keyring = Self::keyring(&tx).await?;
        let keyring_evidence = Self::keyring_evidence(&tx, keyring).await?;
        let contents = match (vault, keyring != SimpleKeyringHeader::Absent, rows) {
            (true, true, _) => SimpleLocalContents::VaultAndKeyring,
            (true, false, _) => SimpleLocalContents::Vault,
            (false, true, _) => SimpleLocalContents::Keyring,
            (false, false, 0) => SimpleLocalContents::None,
            (false, false, _) => SimpleLocalContents::Other,
        };
        let migration = OutboxInspection::inspect(&tx).await;
        Self::finish(tx).await?;
        Ok(Observed {
            group: SimpleLocalGeneration {
                format,
                state,
                contents,
                keyring,
                keyring_evidence,
                migration,
            },
            source_locator: baseline_locator,
        })
    }

    async fn keyring_evidence(
        tx: &Transaction,
        keyring: SimpleKeyringHeader,
    ) -> Result<SimpleKeyringEvidence, InventoryError> {
        if keyring != SimpleKeyringHeader::Absent {
            return Ok(SimpleKeyringEvidence::Unchecked);
        }
        if Self::has_prefix(tx, "events", "identity_event:", "identity_event;", true).await? {
            return Ok(SimpleKeyringEvidence::ControlLog);
        }
        let directory = Query::Key(JsString::from(KEYRING_DIRECTORY_KEY).into());
        if Self::count(tx, "vault", Some(directory)).await? != 0 {
            Ok(SimpleKeyringEvidence::Directory)
        } else {
            Ok(SimpleKeyringEvidence::Absent)
        }
    }

    async fn keyring(tx: &Transaction) -> Result<SimpleKeyringHeader, InventoryError> {
        let store = tx
            .object_store("vault")
            .map_err(|source| InventoryError::ReadSchema(source.into()))?;
        if store
            .count(Some(Query::Key(JsString::from(LOCAL_KEY_STORE_KEY).into())))
            .map_err(|source| InventoryError::Count(source.into()))?
            .await
            .map_err(|source| InventoryError::Count(source.into()))?
            == 0
        {
            return Ok(SimpleKeyringHeader::Absent);
        }
        let value = store
            .get(Query::Key(JsString::from(LOCAL_KEY_STORE_KEY).into()))
            .map_err(|source| InventoryError::ReadRecord(source.into()))?
            .await
            .map_err(|source| InventoryError::ReadRecord(source.into()))?;
        Ok(match value {
            None => SimpleKeyringHeader::Unknown,
            Some(value) => value
                .dyn_ref::<JsString>()
                .map_or(SimpleKeyringHeader::Unknown, LocalKeyStoreReader::inspect),
        })
    }

    async fn marker(
        tx: &Transaction,
        store: &str,
        key: &str,
    ) -> Result<Option<String>, InventoryError> {
        if Self::count(tx, store, Some(Query::Key(JsString::from(key).into()))).await? == 0 {
            return Ok(None);
        }
        let value = tx
            .object_store(store)
            .map_err(|source| InventoryError::ReadSchema(source.into()))?
            .get(Query::Key(JsString::from(key).into()))
            .map_err(|source| InventoryError::ReadRecord(source.into()))?
            .await
            .map_err(|source| InventoryError::ReadRecord(source.into()))?;
        let text = value
            .ok_or(InventoryError::InvalidMarker)?
            .dyn_into::<JsString>()
            .map_err(|_value| InventoryError::MarkerType)?;
        if text.length() > 128 {
            return Err(InventoryError::InvalidMarker);
        }
        Ok(Some(String::from(&text)))
    }

    async fn has_prefix(
        tx: &Transaction,
        store: &str,
        start: &str,
        end: &str,
        require_suffix: bool,
    ) -> Result<bool, InventoryError> {
        let range = KeyRange::bound(
            &JsString::from(start),
            &JsString::from(end),
            Some(require_suffix),
            Some(true),
        )
        .map_err(|source| InventoryError::KeyRange(source.into()))?;
        Ok(Self::count(tx, store, Some(range.into())).await? != 0)
    }

    async fn count(
        tx: &Transaction,
        store: &str,
        query: Option<Query>,
    ) -> Result<u32, InventoryError> {
        tx.object_store(store)
            .map_err(|source| InventoryError::ReadSchema(source.into()))?
            .count(query)
            .map_err(|source| InventoryError::Count(source.into()))?
            .await
            .map_err(|source| InventoryError::Count(source.into()))
    }

    async fn finish(tx: Transaction) -> Result<(), InventoryError> {
        if tx
            .await
            .map_err(|source| InventoryError::FinishTransaction(source.into()))?
            .is_committed()
        {
            Ok(())
        } else {
            Err(InventoryError::Aborted)
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use nook_auth2::LocalKeyStoreVersions;
    use nook_core::{CompactToken, LocalKeyStore};
    use rexie::{ObjectStore, Rexie};
    use wasm_bindgen_test::wasm_bindgen_test;

    pub(super) struct Fixture;

    impl Fixture {
        pub(super) fn name() -> anyhow::Result<String> {
            Ok(format!("inventory-test-{}", CompactToken::generate()?))
        }
        pub(super) async fn db(name: &str, managed: bool) -> anyhow::Result<Rexie> {
            let mut builder = Rexie::builder(name).version(if managed { 1 } else { 2 });
            for store in PRODUCT_STORES {
                builder = builder.add_object_store(ObjectStore::new(store));
            }
            if managed {
                builder = builder.add_object_store(ObjectStore::new(CONTROL));
            }
            Ok(builder.build().await?)
        }
        pub(super) async fn put(
            db: &Rexie,
            store: &str,
            key: &str,
            text: &str,
        ) -> anyhow::Result<()> {
            let tx = db.transaction(&[store], rexie::TransactionMode::ReadWrite)?;
            tx.store(store)?
                .put(&JsString::from(text), Some(&JsString::from(key)))
                .await?;
            assert!(tx.done().await?.is_committed());
            Ok(())
        }
        pub(super) async fn observe(
            baseline: &str,
            isolated: &str,
        ) -> anyhow::Result<Vec<SimpleLocalGeneration>> {
            let names = [baseline, isolated].map(GenerationConnection::from);
            let result =
                DeviceInventory::inspect_names(names, DeviceInventory::names().await).await;
            match result {
                SimpleLocalInventory::Observed { generations } => Ok(generations),
                SimpleLocalInventory::Unavailable => anyhow::bail!("inspector was unavailable"),
            }
        }
        async fn has(name: &str) -> anyhow::Result<bool> {
            Ok(DeviceInventory::names()
                .await?
                .iter()
                .any(|known| known == &JsString::from(name)))
        }
    }

    #[wasm_bindgen_test]
    async fn missing_databases_are_not_created_even_if_deleted_after_enumeration()
    -> anyhow::Result<()> {
        let base = Fixture::name()?;
        let later = Fixture::name()?;
        let empty = Fixture::observe(&base, &later).await?;
        assert!(empty.iter().all(|g| g.state == SimpleLocalState::Missing));
        assert!(!Fixture::has(&base).await? && !Fixture::has(&later).await?);
        let db = Fixture::db(&base, false).await?;
        db.close();
        let stale = DeviceInventory::names().await;
        Rexie::delete(&base).await?;
        let names = [base.as_str(), later.as_str()].map(GenerationConnection::from);
        let result = DeviceInventory::inspect_names(names, stale).await;
        let SimpleLocalInventory::Observed { generations } = result else {
            anyhow::bail!("expected per-database result");
        };
        assert_eq!(
            generations.first().map(|g| g.state),
            Some(SimpleLocalState::Unknown)
        );
        assert!(!Fixture::has(&base).await?);
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn locked_original_stage_and_activated_copy_report_only_formats() -> anyhow::Result<()> {
        let keyring = serde_json::to_string(&LocalKeyStoreVersions::from(LocalKeyStore::empty()))?;
        let base = Fixture::name()?;
        let later = Fixture::name()?;
        let original = Fixture::db(&base, false).await?;
        let target = Fixture::db(&later, true).await?;
        Fixture::put(
            &original,
            "vault",
            "vault:PRIVATE-STORE-ID",
            "PRIVATE VAULT YAML",
        )
        .await?;
        Fixture::put(&original, "vault", LOCAL_KEY_STORE_KEY, &keyring).await?;
        Fixture::put(&target, CONTROL, STATE, "staged").await?;
        let observed = Fixture::observe(&base, &later).await?;
        let [active, stage] = observed.as_slice() else {
            anyhow::bail!("expected both formats");
        };
        assert_eq!(
            (active.state, active.contents, active.keyring),
            (
                SimpleLocalState::Active,
                SimpleLocalContents::VaultAndKeyring,
                SimpleKeyringHeader::V2
            )
        );
        assert_eq!(stage.state, SimpleLocalState::Staged);
        assert_eq!(active.migration, SimpleLocalMigration::NoKnownBlocker);
        let public = serde_json::to_string(&observed)?;
        assert!(
            !public.contains("PRIVATE")
                && !public.contains("identityId")
                && !public.contains("signingSeed")
        );
        Fixture::put(
            &original,
            "projections",
            COMMITTED_LOCATOR,
            &"11".repeat(32),
        )
        .await?;
        Fixture::put(&target, CONTROL, STATE, "active").await?;
        Fixture::put(
            &target,
            "vault",
            "vault:PRIVATE-STORE-ID",
            "independent edit",
        )
        .await?;
        let observed = Fixture::observe(&base, &later).await?;
        let [old, new] = observed.as_slice() else {
            anyhow::bail!("expected both formats");
        };
        assert_eq!(
            (old.state, new.state),
            (SimpleLocalState::Retained, SimpleLocalState::Active)
        );
        for (db, value) in [
            (&original, "PRIVATE VAULT YAML"),
            (&target, "independent edit"),
        ] {
            let tx = db.transaction(&["vault"], rexie::TransactionMode::ReadOnly)?;
            assert_eq!(
                tx.store("vault")?
                    .get(JsString::from("vault:PRIVATE-STORE-ID").into())
                    .await?
                    .and_then(|s| s.as_string())
                    .as_deref(),
                Some(value)
            );
            assert!(tx.done().await?.is_committed());
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn control_records_without_an_envelope_are_distinct_from_an_empty_generation()
    -> anyhow::Result<()> {
        let base = Fixture::name()?;
        let later = Fixture::name()?;
        let original = Fixture::db(&base, false).await?;
        let target = Fixture::db(&later, true).await?;
        Fixture::put(
            &original,
            "vault",
            KEYRING_DIRECTORY_KEY,
            "PRIVATE DIRECTORY",
        )
        .await?;
        Fixture::put(
            &target,
            CONTROL,
            STATE,
            &format!("retained:{}", "a".repeat(64)),
        )
        .await?;
        Fixture::put(
            &target,
            "events",
            "identity_event:PRIVATE-ID:PRIVATE-EVENT",
            "PRIVATE CONTROL EVENT",
        )
        .await?;
        let observed = Fixture::observe(&base, &later).await?;
        let [old, retained] = observed.as_slice() else {
            anyhow::bail!("expected both formats")
        };
        assert_eq!(old.keyring_evidence, SimpleKeyringEvidence::Directory);
        assert_eq!(retained.state, SimpleLocalState::Retained);
        assert_eq!(retained.keyring_evidence, SimpleKeyringEvidence::ControlLog);
        assert_eq!(retained.keyring, SimpleKeyringHeader::Absent);
        assert!(!serde_json::to_string(&observed)?.contains("PRIVATE"));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn busy_writer_survives_timeout_of_readonly_inspection() -> anyhow::Result<()> {
        use std::{cell::Cell, rc::Rc};
        let name = Fixture::name()?;
        let schema = Fixture::db(&name, false).await?;
        let db = DeviceInventory::open_existing(&name).await?;
        let writer = db.transaction(&["vault"], TransactionMode::ReadWrite)?;
        let vault = writer.object_store("vault")?;
        let first = vault.count(None)?;
        let release = Rc::new(Cell::new(false));
        let running = Rc::clone(&release);
        let (completed, result) = flume::bounded(1);
        wasm_bindgen_futures::spawn_local(async move {
            let write = async {
                first.await?;
                while !running.get() {
                    vault.count(None)?.await?;
                }
                vault
                    .put(&JsString::from("saved"), Some(&JsString::from("editor")))?
                    .await?;
                writer.await
            }
            .await;
            let _sent = completed.try_send(write);
        });
        let inspection = DeviceInventory::read(&db, VaultGenerationFormat::Baseline, 25).await;
        release.set(true);
        assert!(matches!(inspection, Err(InventoryError::ReadTimeout)));
        assert!(result.recv_async().await??.is_committed());
        let tx = schema.transaction(&["vault"], rexie::TransactionMode::ReadOnly)?;
        assert_eq!(
            tx.store("vault")?
                .get(JsString::from("editor").into())
                .await?
                .and_then(|v| v.as_string())
                .as_deref(),
            Some("saved")
        );
        assert!(tx.done().await?.is_committed());
        db.close();
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn interrupted_real_upgrade_preserves_archived_origin_and_staged_destination()
    -> anyhow::Result<()> {
        use crate::storage::NookDatabase;
        use crate::storage::generation::{
            SimpleGeneration,
            route::{GenerationCopy, GenerationRoute},
        };
        use std::rc::Rc;
        const YAML: &str =
            include_str!("../../../../nook-core/fixtures/nook-projection.example.yaml");
        let base = Fixture::name()?;
        let later = Fixture::name()?;
        let source = NookDatabase {
            connection: Rc::new(Fixture::db(&base, false).await?),
        };
        let target = NookDatabase {
            connection: Rc::new(Fixture::db(&later, true).await?),
        };
        Fixture::put(&source, "vault", "vault:store_SMypl8K0w9Y", YAML).await?;
        let image = SimpleGeneration::snapshot(&source).await?;
        let route = GenerationRoute::between(
            VaultGenerationFormat::Baseline,
            VaultGenerationFormat::Isolated,
        )?;
        let sealed = route
            .seal(GenerationCopy {
                source: &source,
                target: &target,
                original: &image,
            })
            .await?;
        Fixture::put(&source, "vault", "active_vault_id", "concurrent edit").await?;
        assert!(sealed.publish().await.is_err());
        let before = SimpleGeneration::snapshot(&source).await?;
        let stage = SimpleGeneration::snapshot(&target).await?;
        let observed = Fixture::observe(&base, &later).await?;
        let [old, new] = observed.as_slice() else {
            anyhow::bail!("missing observed formats");
        };
        assert_eq!(
            (old.state, new.state),
            (SimpleLocalState::Active, SimpleLocalState::Staged)
        );
        before.verify(&SimpleGeneration::snapshot(&source).await?)?;
        stage.verify(&SimpleGeneration::snapshot(&target).await?)?;
        assert!(route.locator(&source).await?.is_none());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn unknown_namespaces_and_malformed_markers_never_prove_a_known_format()
    -> anyhow::Result<()> {
        let base = Fixture::name()?;
        let later = Fixture::name()?;
        let names = [base.as_str(), later.as_str()];
        let failed = Err(InventoryError::Enumeration);
        let result =
            DeviceInventory::inspect_names(names.map(GenerationConnection::from), failed).await;
        assert!(matches!(result, SimpleLocalInventory::Unavailable));
        let result = DeviceInventory::inspect_names(
            names.map(GenerationConnection::from),
            Ok(vec![JsString::from("nook_simple_generation_205")]),
        )
        .await;
        assert!(matches!(result, SimpleLocalInventory::Unavailable));
        let db = Fixture::db(&base, false).await?;
        let target = Fixture::db(&later, true).await?;
        Fixture::put(&db, "projections", COMMITTED_LOCATOR, "bogus").await?;
        Fixture::put(&target, "vault", "vault:lost-state", "private").await?;
        let observed = Fixture::observe(&base, &later).await?;
        assert!(
            observed
                .iter()
                .all(|g| g.state == SimpleLocalState::Unknown)
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn local_key_store_header_requires_supported_outer_and_inner_protection_tags()
    -> anyhow::Result<()> {
        let current = serde_json::to_string(&LocalKeyStoreVersions::from(LocalKeyStore::empty()))?;
        assert_eq!(
            LocalKeyStoreReader::inspect(&JsString::from(current.as_str())),
            SimpleKeyringHeader::V2
        );
        for (data, expected) in [
            (
                r#" {"data":{"entries":[{"version":3}]},"version":"V2"}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"data":{"entries":[{"identityId":"a","appId":"b","wrappedAppKey":{"version":"V1","data":{"protection":"passkey-derived"}},"signingSeedEnvelope":"opaque"}]},"version":"V2"}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"data":{"entries":[{"identityId":"a","appId":"b","wrappedAppKey":{"version":"V2","data":{"protection":"passkey-derived"}},"signingSeedEnvelope":"opaque"}]},"version":"V2"}"#,
                SimpleKeyringHeader::V2,
            ),
            (
                r#"{"data":{"entries":[{"identityId":"a","appId":"b","wrappedAppKey":{"version":"V3","data":{"protection":"word-pin"}},"signingSeedEnvelope":"opaque"}]},"version":"V2"}"#,
                SimpleKeyringHeader::V2,
            ),
            (
                r#"{"data":{"entries":[{"identityId":"a","appId":"b","wrappedAppKey":{"version":"V3","data":{"protection":"passkey-derived"}},"signingSeedEnvelope":"opaque"}]},"version":"V2"}"#,
                SimpleKeyringHeader::V2,
            ),
            (
                r#"{"data":{"entries":[{"identityId":"a","appId":"b","wrappedAppKey":{"version":"V2","data":{"protection":"word-pin"}},"signingSeedEnvelope":"opaque"}]},"version":"V2"}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"data":{"entries":[{"identityId":"a","appId":"b","wrappedAppKey":{"version":"V3","data":{"protection":"device-passphrase"}},"signingSeedEnvelope":"opaque"}]},"version":"V2"}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"data":{"entries":[{"identityId":"a","appId":"b","wrappedAppKey":{"version":"V3","data":{"protection":"pin"}},"signingSeedEnvelope":"opaque"}]},"version":"V2"}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V2","data":{"entries":[["a","b",{"version":"V2","data":{"protection":"passkey-derived"}},"opaque"]]}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V2","data":{"entries":[{"identityId":"a","appId":"b","wrappedAppKey":["V2",{"protection":"passkey-derived"}],"signingSeedEnvelope":"opaque"}]}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V2","data":{"entries":[{"identityId":"a","appId":"b","wrappedAppKey":{"version":"V2","data":["passkey-derived"]},"signingSeedEnvelope":"opaque"}]}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V2","data":{"entries":[{"identityId":"a","appId":"b","wrappedAppKey":{"version":"V2","data":{"protection":{"passkey-derived":null}}},"signingSeedEnvelope":"opaque"}]}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":1,"entries":[{"wrappedAppKey":{"protection":"pin"}}]}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":1,"entries":[]}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (r#"[1,[]]"#, SimpleKeyringHeader::Unknown),
            (r#"["V2",{"entries":[]}]"#, SimpleKeyringHeader::Unknown),
            (
                r#"{"version":"V1","data":{"entries":[]}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V3","data":{"entries":[]}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":{"V2":null},"data":{"entries":[]}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V2","data":[[]]}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V2","data":{}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V2","data":{"entries":[],"entries":[]}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V2","data":{"entries":[]},"entries":[]}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V2","version":1,"entries":[]}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":"V2","data":{"entries":[]}}[]"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":2,"data":{"entries":[]}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":2,"entries":[]}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":0,"entries":[]}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":2,"entries":[],"extra":true}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":2,"entries":[]}[]"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":3,"entries":[]}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"entries":[{"version":3}],"version":1}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":1,"entries":{}}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (
                r#"{"version":1,"version":2,"entries":[]}"#,
                SimpleKeyringHeader::Unknown,
            ),
            (r#"{"entries":[]}"#, SimpleKeyringHeader::Unknown),
        ] {
            assert_eq!(
                LocalKeyStoreReader::inspect(&JsString::from(data)),
                expected
            );
        }
        let text = "x".repeat(4 * 1024 * 1024 + 1);
        assert_eq!(
            LocalKeyStoreReader::inspect(&JsString::from(text.as_str())),
            SimpleKeyringHeader::Unknown
        );
        Ok(())
    }
}
