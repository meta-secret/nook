//! Retiring a working generation requires a versionchange transaction. It
//! closes old open handles and orders their last writes before our inspection.
use super::{
    CONTROL, GenerationState, PRODUCT_STORES, STATE, SimpleGeneration, VaultGenerationImage,
    VaultGenerationStore, state::GenerationControlRow,
};
use crate::NookError;
use crate::storage::{StorageError, error::StoreOperation};
use idb::{Event, Factory, Query, Request};
use js_sys::JsString;
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

pub(super) struct GenerationRetirement;

impl GenerationRetirement {
    pub(super) fn error(source: idb::Error) -> NookError {
        StoreOperation::GenerationRetire.failed(source)
    }

    fn abort(tx: idb::Transaction, status: Result<(), NookError>) -> Result<(), NookError> {
        match (status, tx.abort()) {
            (result, Ok(_)) => result,
            (Ok(()), Err(source)) => Err(Self::error(source)),
            (Err(primary), Err(abort)) => Err(primary.rollback_failed(abort.into())),
        }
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
        let upgrade = Rc::new(Cell::new(Ok(())));
        let status = Rc::clone(&upgrade);
        request.on_upgrade_needed(move |event| {
            // Both the target and versionchange transaction are guaranteed by
            // IndexedDB for an upgradeneeded event. The native request cannot
            // be cancelled when blocked, so explicitly abort its eventual upgrade.
            let request = match event.target() {
                Ok(request) => request,
                Err(source) => {
                    status.set(Err(Self::error(source)));
                    wasm_bindgen::throw_str("Missing IndexedDB versionchange transaction");
                }
            };
            let Some(tx) = request.transaction() else {
                wasm_bindgen::throw_str("Missing IndexedDB versionchange transaction");
            };
            if cancelled.get() {
                status.set(Self::abort(tx, Ok(())));
                return;
            }
            match event.old_version() {
                Ok(1) => {}
                other => {
                    status.set(Self::abort(tx, other.map(|_| ()).map_err(Self::error)));
                    return;
                }
            }
            let status = Rc::clone(&status);
            wasm_bindgen_futures::spawn_local(async move {
                if let Err(primary) = Self::clear_retained(&tx).await {
                    status.set(Self::abort(tx, Err(primary)));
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
            let result = match (upgrade.replace(Ok(())), result) {
                (Ok(()), result) | (result, Ok(())) => result,
                (Err(primary), Err(completion)) => Err(StorageError::Completion {
                    primary: Box::new(primary),
                    completion: Box::new(completion),
                }
                .into()),
            };
            let _sent = finished.try_send(result);
        });
        completion
            .recv_async()
            .await
            .map_err(StorageError::RetirementResult)?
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
        match GenerationState::try_from(raw.as_str())? {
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
        let GenerationState::Retained(seal) = GenerationState::try_from(state.as_str())? else {
            return Err(SimpleGeneration::failure());
        };
        let mut stores = BTreeMap::new();
        for name in PRODUCT_STORES {
            let kind = name
                .parse::<VaultGenerationStore>()
                .map_err(StorageError::GenerationStore)?;
            let store = tx.object_store(name).map_err(Self::error)?;
            let keys = store
                .get_all_keys(None, None)
                .map_err(Self::error)?
                .await
                .map_err(Self::error)?;
            let keys = SimpleGeneration::migration_keys(kind, &keys.into_iter().collect())?;
            let values = store
                .get_all(None, None)
                .map_err(Self::error)?
                .await
                .map_err(Self::error)?;
            let rows = SimpleGeneration::decode_rows(keys, &values.into_iter().collect())?;
            stores.insert(kind, rows);
        }
        let image = VaultGenerationImage::try_from(stores).map_err(StorageError::Migration)?;
        SimpleGeneration::validate_image(&image)?;
        if image.fingerprint() != seal {
            // A pinned release changed the retained copy after cutover. Keep
            // it even if no pending provider upload records that local change.
            return Err(SimpleGeneration::failure());
        }
        // Removing the product stores additionally prevents an old already-
        // running app from reacquiring a handle that can write after retirement.
        let db = tx.database();
        for name in PRODUCT_STORES {
            db.delete_object_store(name).map_err(Self::error)?;
        }
        GenerationControlRow::try_from(&GenerationState::Retired)?
            .write_upgrade(&control)
            .await
    }
}
