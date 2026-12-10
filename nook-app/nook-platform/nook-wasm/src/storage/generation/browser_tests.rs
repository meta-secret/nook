//! Actual browser transactions are required to exercise IDB snapshot lifetime.
use super::*;
use nook_core::CompactToken;
use rexie::{ObjectStore, Rexie};
use std::rc::Rc;
use wasm_bindgen_test::wasm_bindgen_test;

pub(super) struct BrowserFixture;

impl BrowserFixture {
    fn route() -> Result<GenerationRoute<'static, VaultGenerationFormat>, NookError> {
        GenerationRoute::between(
            VaultGenerationFormat::Baseline,
            VaultGenerationFormat::Isolated,
        )
    }

    pub(super) async fn database() -> anyhow::Result<NookDatabase> {
        let name = format!("nook-generation-test-{}", CompactToken::generate()?);
        let mut builder = Rexie::builder(&name).version(1);
        for name in ALL_STORES {
            builder = builder.add_object_store(ObjectStore::new(name));
        }
        Ok(NookDatabase {
            connection: Rc::new(builder.build().await?),
        })
    }

    pub(super) async fn put(db: &NookDatabase, key: &str, value: &str) -> anyhow::Result<()> {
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
    BrowserFixture::route()?
        .transfer(&source, &candidate, &original)
        .await?;
    assert!(SimpleGeneration::durable_state(&candidate).await? == GenerationState::Active);
    original.verify(&SimpleGeneration::snapshot(&candidate).await?)?;
    let committed_source = SimpleGeneration::snapshot(&source).await?;
    assert_eq!(
        BrowserFixture::route()?.locator(&source).await?,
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
async fn stale_source_and_interrupted_stage_cannot_activate_or_erase_edits() -> anyhow::Result<()> {
    let source = BrowserFixture::database().await?;
    let candidate = BrowserFixture::database().await?;
    BrowserFixture::put(&source, "active_vault_id", "before").await?;
    let original = SimpleGeneration::snapshot(&source).await?;
    let locator = BrowserFixture::route()?.seal(&candidate, &original).await?;
    BrowserFixture::put(&source, "active_vault_id", "after").await?;
    assert!(
        BrowserFixture::route()?
            .publish_source(&source, &original, &locator)
            .await
            .is_err()
    );
    assert!(BrowserFixture::route()?.locator(&source).await?.is_none());
    assert!(SimpleGeneration::durable_state(&candidate).await? == GenerationState::Staged);
    let latest = SimpleGeneration::snapshot(&source).await?;
    assert!(
        BrowserFixture::route()?
            .decide(
                &source,
                &candidate,
                GenerationState::Staged,
                MigrationChoice::Inspect
            )
            .await?
            == SimpleVaultMigrationStatus::MigrationRequired
    );
    BrowserFixture::route()?
        .transfer(&source, &candidate, &latest)
        .await?;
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
    let locator = BrowserFixture::route()?.seal(&candidate, &original).await?;
    BrowserFixture::route()?
        .publish_source(&source, &original, &locator)
        .await?;
    // Simulate process loss before target activation, followed by an old
    // release saving a new edit after the commit point.
    BrowserFixture::put(&source, "active_vault_id", "later").await?;
    let saved = SimpleGeneration::snapshot(&source).await?;
    assert!(
        BrowserFixture::route()?
            .decide(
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
    let locator = BrowserFixture::route()?.seal(&candidate, &original).await?;
    BrowserFixture::route()?
        .publish_source(&source, &original, &locator)
        .await?;
    BrowserFixture::put(&candidate, "changed", "value").await?;
    assert!(
        BrowserFixture::route()?
            .decide(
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
async fn empty_source_with_uncommitted_stage_cannot_overwrite_surviving_copy() -> anyhow::Result<()>
{
    let source = BrowserFixture::database().await?;
    let candidate = BrowserFixture::database().await?;
    BrowserFixture::put(&source, "active_vault_id", "survives").await?;
    let original = SimpleGeneration::snapshot(&source).await?;
    BrowserFixture::route()?.seal(&candidate, &original).await?;
    let tx = source.transaction(&["vault"], TransactionMode::ReadWrite)?;
    tx.store("vault")?.clear().await?;
    SimpleGeneration::finish(tx).await?;
    assert!(
        BrowserFixture::route()?
            .decide(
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
    let (a, b) = futures_util::join!(
        BrowserStorageLock::VaultGeneration.run(wait),
        BrowserStorageLock::VaultGeneration.run(next)
    );
    a?;
    b?;
    assert_eq!(*trace.borrow(), ["first lock", "first done", "second lock"]);
    Ok(())
}

impl BrowserFixture {
    async fn retain(db: &NookDatabase) -> anyhow::Result<()> {
        let tx = db.transaction(&ALL_STORES, TransactionMode::ReadWrite)?;
        let seal = SimpleGeneration::read(&tx).await?.fingerprint();
        SimpleGeneration::set_state(&tx, &GenerationState::Retained(Some(seal))).await?;
        SimpleGeneration::finish(tx).await?;
        Ok(())
    }

    async fn mark(db: &NookDatabase, state: &GenerationState) -> anyhow::Result<()> {
        let tx = db.transaction(&[CONTROL], TransactionMode::ReadWrite)?;
        SimpleGeneration::set_state(&tx, state).await?;
        SimpleGeneration::finish(tx).await?;
        Ok(())
    }
}

#[wasm_bindgen_test]
async fn exclusive_cleanup_fences_old_writers_and_keeps_two_predecessors() -> anyhow::Result<()> {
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
    BrowserFixture::mark(&staged, &GenerationState::Staged).await?;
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
async fn stored_control_values_and_structured_clone_types_round_trip() -> anyhow::Result<()> {
    let db = BrowserFixture::database().await?;
    let mut stores = VaultGenerationStore::ALL
        .into_iter()
        .map(|store| (store, Vec::new()))
        .collect::<BTreeMap<_, _>>();
    stores.insert(
        VaultGenerationStore::ProviderReceipts,
        vec![
            ("text".into(), VaultGenerationValue::Text("π".into())),
            ("bytes".into(), VaultGenerationValue::Bytes(vec![0, 255])),
            (
                "list".into(),
                VaultGenerationValue::TextList(vec!["one".into(), "two".into()]),
            ),
        ],
    );
    let image = VaultGenerationImage::from_stores(stores)?;
    assert!(SimpleGeneration::durable_state(&db).await? == GenerationState::Empty);
    SimpleGeneration::stage(&db, &image, "fixture").await?;
    image.verify(&SimpleGeneration::snapshot(&db).await?)?;
    let tx = db.transaction(
        &[VaultGenerationStore::ProviderReceipts.as_str()],
        TransactionMode::ReadOnly,
    )?;
    let store = tx.store(VaultGenerationStore::ProviderReceipts.as_str())?;
    for (key, kind) in [
        ("text", "string"),
        ("bytes", "Uint8Array"),
        ("list", "Array<string>"),
    ] {
        let value = store
            .get(JsString::from(key).into())
            .await?
            .ok_or_else(SimpleGeneration::failure)?;
        let actual = if value.is_string() {
            "string"
        } else if value.is_instance_of::<Uint8Array>() {
            "Uint8Array"
        } else if value
            .dyn_ref::<Array>()
            .is_some_and(|a| a.iter().all(|s| s.is_string()))
        {
            "Array<string>"
        } else {
            "unknown"
        };
        assert_eq!(actual, kind);
    }
    SimpleGeneration::finish(tx).await?;
    let seal = image.fingerprint();
    let sealed = format!("retained:{seal}");
    for (state, raw) in [
        (GenerationState::Staged, "staged"),
        (GenerationState::Active, "active"),
        (GenerationState::Retained(None), "retained"),
        (GenerationState::Retained(Some(seal)), sealed.as_str()),
        (GenerationState::Retired, "retired"),
    ] {
        BrowserFixture::mark(&db, &state).await?;
        let tx = db.transaction(&[CONTROL], TransactionMode::ReadOnly)?;
        let persisted = tx.store(CONTROL)?.get(JsString::from(STATE).into()).await?;
        assert_eq!(persisted.and_then(|s| s.as_string()).as_deref(), Some(raw));
        assert!(SimpleGeneration::state(&tx).await? == state);
        SimpleGeneration::finish(tx).await?;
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
async fn independent_local_edit_disqualifies_retirement_even_without_outbox() -> anyhow::Result<()>
{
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
    BrowserFixture::mark(&db, &GenerationState::Retained(None)).await?;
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
