//! Retire superseded singleton keys without fetching, parsing, or copying their values.
use super::generation::GenerationDatabase;
use crate::NookError;
use futures_util::lock::Mutex;
use idb::{Database, Event, Factory, Query, Request, TransactionMode};
use js_sys::{JsString, Object};
use nook_core::VaultGenerationStore;
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::JsValue;

thread_local! {
    // Coalesce concurrent cold opens. Warm access uses the normal connection cache.
    static CLEANED: Cell<bool> = const { Cell::new(false) };
    static CLEANUP: Rc<Mutex<()>> = Rc::new(Mutex::new(()));
}

pub(super) struct ObsoleteIdentity;

impl ObsoleteIdentity {
    pub(super) const KEYS: [&'static str; 5] = [
        "signing_seed",
        "device_identity_secret",
        "device_identity_wrapped",
        "device_id",
        "identity_record_v1",
    ];

    pub(super) fn check_key(key: &str) -> Result<(), NookError> {
        if Self::KEYS.contains(&key) {
            return Err(Self::rejected());
        }
        Ok(())
    }

    fn rejected() -> NookError {
        NookError::IndexedDb("Obsolete local identity key".into())
    }

    // An old tab may write after startup. Check in the same transaction as
    // the bulk read so a retired row never becomes part of an image.
    pub(super) fn check_migration_keys(
        store: VaultGenerationStore,
        keys: &[JsValue],
    ) -> Result<(), NookError> {
        if store == VaultGenerationStore::Vault {
            let obsolete = Self::KEYS.map(JsString::from);
            if keys
                .iter()
                .any(|key| obsolete.iter().any(|name| Object::is(key, name)))
            {
                return Err(Self::rejected());
            }
        }
        Ok(())
    }

    pub(super) async fn before_open() -> Result<(), NookError> {
        if CLEANED.get() {
            return Ok(());
        }
        let lock = CLEANUP.with(Rc::clone);
        let _guard = lock.lock().await;
        if !CLEANED.get() {
            Self::purge().await?;
            CLEANED.set(true);
        }
        Ok(())
    }

    pub(super) async fn before_upgrade() -> Result<(), NookError> {
        let lock = CLEANUP.with(Rc::clone);
        let _guard = lock.lock().await;
        CLEANED.set(false);
        Self::purge().await?;
        CLEANED.set(true);
        Ok(())
    }

    async fn purge() -> Result<(), NookError> {
        let mut failed = false;
        for database in [GenerationDatabase::Baseline, GenerationDatabase::IsolatedV2] {
            // A failure in either copy must not prevent cleanup in the other.
            failed |= Self::purge_existing(database.name()).await.is_err();
        }
        if failed {
            return Err(NookError::IndexedDb(
                "Cannot remove obsolete local identity keys".into(),
            ));
        }
        Ok(())
    }

    async fn purge_existing(name: &str) -> Result<(), ()> {
        let mut request = Factory::new()
            .map_err(|_| ())?
            .open(name, None)
            .map_err(|_| ())?;
        let missing = Rc::new(Cell::new(false));
        let aborted = Rc::clone(&missing);
        // An unversioned open only requests an upgrade when the database is
        // absent. Abort creation synchronously instead of leaving an empty copy.
        request.on_upgrade_needed(move |event| {
            aborted.set(
                event
                    .target()
                    .ok()
                    .and_then(|request| request.transaction())
                    .is_some_and(|tx| tx.abort().is_ok()),
            );
            if !aborted.get() {
                wasm_bindgen::throw_str("Cannot abort creation of a missing vault database");
            }
        });
        let db = match request.await {
            Ok(db) => db,
            Err(_) if missing.get() => return Ok(()),
            Err(_) => return Err(()),
        };
        let result = Self::delete_keys(&db).await;
        db.close();
        result
    }

    async fn delete_keys(db: &Database) -> Result<(), ()> {
        // A retired generation contains only its control store.
        if !db.store_names().iter().any(|name| name == "vault") {
            return Ok(());
        }
        let transaction = db
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|_| ())?;
        let store = transaction.object_store("vault").map_err(|_| ())?;
        for key in Self::KEYS {
            store
                .delete(Query::Key(JsString::from(key).into()))
                .map_err(|_| ())?
                .await
                .map_err(|_| ())?;
        }
        if !transaction.await.map_err(|_| ())?.is_committed() {
            return Err(());
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::identity_record::{IDENTITY_DIRECTORY_KEY, LOCAL_IDENTITY_KEYRING_KEY};
    use nook_core::CompactToken;
    use rexie::{ObjectStore, Rexie};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    async fn cleanup_erases_only_singletons_even_when_locked_or_unconfigured() -> anyhow::Result<()>
    {
        let name = format!("obsolete-identity-{}", CompactToken::generate()?);
        ObsoleteIdentity::purge_existing(&name)
            .await
            .map_err(|()| anyhow::anyhow!("missing database cleanup failed"))?;
        let db = Rexie::builder(&name)
            .version(1)
            .add_object_store(ObjectStore::new("vault"))
            .build()
            .await?;
        for retained in [
            &["vault:kept"][..],
            &[
                IDENTITY_DIRECTORY_KEY,
                LOCAL_IDENTITY_KEYRING_KEY,
                "vault:kept",
            ][..],
        ] {
            let tx = db.transaction(&["vault"], rexie::TransactionMode::ReadWrite)?;
            let store = tx.store("vault")?;
            for key in ObsoleteIdentity::KEYS
                .into_iter()
                .chain(retained.iter().copied())
            {
                // Non-string rows exercise deletion without decoding the stored value.
                store
                    .put(&JsValue::TRUE, Some(&JsString::from(key)))
                    .await?;
            }
            assert!(tx.done().await?.is_committed());
            for _ in 0..2 {
                ObsoleteIdentity::purge_existing(&name)
                    .await
                    .map_err(|()| anyhow::anyhow!("cleanup failed"))?;
            }
            let tx = db.transaction(&["vault"], rexie::TransactionMode::ReadOnly)?;
            let store = tx.store("vault")?;
            for key in ObsoleteIdentity::KEYS {
                assert!(!store.key_exists(key.into()).await?);
                assert!(ObsoleteIdentity::check_key(key).is_err());
                assert!(
                    ObsoleteIdentity::check_migration_keys(
                        VaultGenerationStore::Vault,
                        &[key.into()]
                    )
                    .is_err()
                );
            }
            for &key in retained {
                assert!(store.key_exists(key.into()).await?);
            }
            assert!(tx.done().await?.is_committed());
        }
        db.close();
        Rexie::delete(&name).await?;
        Ok(())
    }
}
