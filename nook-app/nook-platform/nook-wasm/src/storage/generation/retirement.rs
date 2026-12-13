//! Retiring a working generation requires a versionchange transaction. It
//! closes old open handles and orders their last writes before our inspection.
use super::{
    CONTROL, GenerationState, STATE, SimpleGeneration, VaultGenerationImage, VaultGenerationStore,
};
use crate::NookError;
use idb::{Event, Factory, Query, Request};
use js_sys::JsString;
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

pub(super) struct GenerationRetirement;

impl GenerationRetirement {
    fn error(_: idb::Error) -> NookError {
        NookError::IndexedDb("Could not retire the vault generation".into())
    }

    pub(super) async fn exclusive(name: &str) -> Result<(), NookError> {
        let mut request = Factory::new()
            .map_err(Self::error)?
            .open(name, Some(2))
            .map_err(Self::error)?;
        let (finished, completion) = flume::bounded(1);
        let blocked = Rc::new(Cell::new(false));
        let cancelled = Rc::clone(&blocked);
        let blocked_result = finished.clone();
        request.on_blocked(move |_| {
            blocked.set(true);
            let _sent = blocked_result.try_send(Err(NookError::IndexedDb(
                "Close the other vault release before cleaning up this generation".into(),
            )));
        });
        request.on_upgrade_needed(move |event| {
            // Both the target and versionchange transaction are guaranteed by
            // IndexedDB for an upgradeneeded event. The native request cannot
            // be cancelled when blocked, so explicitly abort its eventual upgrade.
            let Some(tx) = event
                .target()
                .ok()
                .and_then(|request| request.transaction())
            else {
                // IndexedDB aborts an upgrade if its event handler throws.
                wasm_bindgen::throw_str("Missing IndexedDB versionchange transaction");
            };
            if cancelled.get() || event.old_version().ok() != Some(1) {
                drop(tx.abort());
                return;
            }
            wasm_bindgen_futures::spawn_local(async move {
                if Self::clear_retained(&tx).await.is_err() {
                    drop(tx.abort());
                }
            });
        });
        // Keep the native request callbacks alive even if blocked is reported
        // before a different tab releases its connection.
        wasm_bindgen_futures::spawn_local(async move {
            let result = match request.await {
                Ok(db) => {
                    let result = Self::verify_retired(&db).await;
                    db.close();
                    result
                }
                Err(error) => Err(Self::error(error)),
            };
            let _sent = finished.try_send(result);
        });
        completion
            .recv_async()
            .await
            .map_err(|_| SimpleGeneration::failure())?
    }

    async fn verify_retired(db: &idb::Database) -> Result<(), NookError> {
        let tx = db
            .transaction(&[CONTROL], idb::TransactionMode::ReadOnly)
            .map_err(Self::error)?;
        let state = tx
            .object_store(CONTROL)
            .map_err(Self::error)?
            .get(Query::Key(JsString::from(STATE).into()))
            .map_err(Self::error)?
            .await
            .map_err(Self::error)?;
        let raw = state
            .and_then(|s| s.as_string())
            .ok_or_else(SimpleGeneration::failure)?;
        match GenerationState::decode(&raw)? {
            GenerationState::Retired => Ok(()),
            GenerationState::Active
            | GenerationState::Staged
            | GenerationState::Empty
            | GenerationState::Retained(_) => Err(SimpleGeneration::failure()),
        }
    }

    async fn clear_retained(tx: &idb::Transaction) -> Result<(), NookError> {
        let control = tx.object_store(CONTROL).map_err(Self::error)?;
        let state = control
            .get(Query::Key(JsString::from(STATE).into()))
            .map_err(Self::error)?
            .await
            .map_err(Self::error)?;
        let state = state
            .and_then(|value| value.as_string())
            .ok_or_else(SimpleGeneration::failure)?;
        let GenerationState::Retained(seal) = GenerationState::decode(&state)? else {
            return Err(SimpleGeneration::failure());
        };
        let mut stores = BTreeMap::new();
        for name in VaultGenerationStore::ALL {
            let store = tx.object_store(name.as_str()).map_err(Self::error)?;
            let keys = store
                .get_all_keys(None, None)
                .map_err(Self::error)?
                .await
                .map_err(Self::error)?;
            SimpleGeneration::check_migration_keys(name, &keys)?;
            let values = store
                .get_all(None, None)
                .map_err(Self::error)?
                .await
                .map_err(Self::error)?;
            let rows = SimpleGeneration::decode_rows(
                &keys.into_iter().collect(),
                &values.into_iter().collect(),
            )?;
            stores.insert(name, rows);
        }
        let image =
            VaultGenerationImage::from_stores(stores).map_err(|_| SimpleGeneration::failure())?;
        image
            .validate_migration()
            .map_err(|_| SimpleGeneration::failure())?;
        SimpleGeneration::validate_pending_rows(&image)?;
        if image.fingerprint() != seal {
            // A pinned release changed the retained copy after cutover. Keep
            // it even if no pending provider upload records that local change.
            return Err(SimpleGeneration::failure());
        }
        // Removing the product stores additionally prevents an old already-
        // running app from reacquiring a handle that can write after retirement.
        let db = tx.database();
        for name in VaultGenerationStore::ALL {
            db.delete_object_store(name.as_str()).map_err(Self::error)?;
        }
        let retired = GenerationState::Retired
            .stored()
            .ok_or_else(SimpleGeneration::failure)?;
        control
            .put(
                &JsString::from(retired.as_str()),
                Some(&JsString::from(STATE)),
            )
            .map_err(Self::error)?
            .await
            .map_err(Self::error)?;
        Ok(())
    }
}
