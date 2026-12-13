//! `IndexedDB` persistence for verified Sentinel genesis deliveries.
//!
//! This adapter owns the recipient-bound delivery catalog and its resumable
//! finalization marker. Verification remains in `nook-core`; this module only
//! persists the identifiers and encrypted delivery JSON returned by that
//! verified boundary.

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StoredSentinelShareDelivery {
    NotDelivered,
    Delivered(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SentinelFinalizationJournal {
    NotPending,
    Pending(String),
}

use crate::manager::{PendingSentinelGenesisFinalization, StoredSentinelGenesisDelivery};
use crate::storage::indexed_db::StoredStringRecord;
use crate::{IdbPutStringRequest, NookDatabase, NookError};
use rexie::TransactionMode;
use serde::{Deserialize, Serialize};

const SENTINEL_GENESIS_SHARE_CATALOG_KEY: &str = "sentinel_genesis_share_catalog";
pub(crate) const SENTINEL_GENESIS_FINALIZATION_PENDING_KEY: &str =
    "sentinel_genesis_finalization_pending";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SentinelGenesisShareCatalogEntry {
    pub store_id: String,
    pub device_id: String,
    pub delivery_json: String,
}

impl SentinelGenesisShareCatalogEntry {
    fn validate_for_storage(&self) -> Result<(), NookError> {
        StoredSentinelGenesisDelivery::validate_for_storage(
            &self.store_id,
            &self.device_id,
            &self.delivery_json,
        )
    }
}

impl NookDatabase {
    pub(in crate::storage) fn is_sentinel_row(key: &str) -> bool {
        matches!(
            key,
            SENTINEL_GENESIS_SHARE_CATALOG_KEY | SENTINEL_GENESIS_FINALIZATION_PENDING_KEY
        ) || key.starts_with("sentinel_genesis_share:")
    }

    pub(in crate::storage) fn validate_sentinel_row(key: &str, raw: &str) -> Result<(), NookError> {
        if key == SENTINEL_GENESIS_SHARE_CATALOG_KEY {
            let entries = serde_json::from_str::<Vec<SentinelGenesisShareCatalogEntry>>(raw)
                .map_err(|_| NookError::invariant("Invalid Sentinel delivery catalog"))?;
            for entry in entries {
                entry.validate_for_storage()?;
            }
        } else if key == SENTINEL_GENESIS_FINALIZATION_PENDING_KEY {
            PendingSentinelGenesisFinalization::validate_for_storage(raw)?;
        } else if let Some(scope) = key.strip_prefix("sentinel_genesis_share:") {
            let (store_id, device_id) = scope
                .split_once(':')
                .ok_or_else(|| NookError::invariant("Invalid Sentinel delivery scope"))?;
            StoredSentinelGenesisDelivery::validate_for_storage(store_id, device_id, raw)?;
        }
        Ok(())
    }
}

/// Named values required by `NookDatabase::sentinel_genesis_share_key`.
#[derive(Clone, Copy)]
pub(crate) struct SentinelDbSentinelGenesisShareKey<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) device_id: &'a str,
}

/// Named values required by `NookDatabase::save_sentinel_genesis_share_delivery`.
pub(crate) struct SentinelDbSaveSentinelGenesisShareDelivery<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) device_id: &'a str,
    pub(crate) delivery_json: &'a str,
}

/// Named values required by `NookDatabase::load_sentinel_genesis_share_delivery`.
pub(crate) struct SentinelDbLoadSentinelGenesisShareDelivery<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) device_id: &'a str,
}

impl NookDatabase {
    fn sentinel_genesis_share_key(request: SentinelDbSentinelGenesisShareKey<'_>) -> String {
        let SentinelDbSentinelGenesisShareKey {
            store_id,
            device_id,
        } = request;
        format!("sentinel_genesis_share:{store_id}:{device_id}")
    }
}

/// Persist an already verified, recipient-bound Sentinel share delivery.
impl NookDatabase {
    pub(crate) async fn save_sentinel_genesis_share_delivery(
        request: SentinelDbSaveSentinelGenesisShareDelivery<'_>,
    ) -> Result<(), NookError> {
        let SentinelDbSaveSentinelGenesisShareDelivery {
            store_id,
            device_id,
            delivery_json,
        } = request;
        if store_id.trim().is_empty()
            || device_id.trim().is_empty()
            || delivery_json.trim().is_empty()
        {
            return Err(NookError::Database(
                "Refusing to persist an incomplete Sentinel genesis share delivery.".to_owned(),
            ));
        }
        StoredSentinelGenesisDelivery::validate_for_storage(store_id, device_id, delivery_json)?;
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|e| NookError::IndexedDb(format!("Transaction error: {e:?}")))?;
        let store = transaction
            .store("vault")
            .map_err(|e| NookError::IndexedDb(format!("Store error: {e:?}")))?;
        let catalog_key = serde_wasm_bindgen::to_value(SENTINEL_GENESIS_SHARE_CATALOG_KEY)
            .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
        let raw_catalog = store
            .get(catalog_key.clone())
            .await
            .map_err(|e| NookError::IndexedDb(format!("Get error: {e:?}")))?;
        let mut catalog = match raw_catalog {
            Some(value) if !value.is_null() && !value.is_undefined() => {
                let json: String = serde_wasm_bindgen::from_value(value)
                    .map_err(|e| NookError::IndexedDb(format!("Deserialization error: {e:?}")))?;
                serde_json::from_str::<Vec<SentinelGenesisShareCatalogEntry>>(&json).map_err(
                    |e| NookError::IndexedDb(format!("Sentinel share catalog parse error: {e}")),
                )?
            }
            _ => Vec::new(),
        };
        catalog.retain(|entry| entry.store_id != store_id || entry.device_id != device_id);
        for entry in &catalog {
            entry.validate_for_storage()?;
        }
        catalog.push(SentinelGenesisShareCatalogEntry {
            store_id: store_id.to_owned(),
            device_id: device_id.to_owned(),
            delivery_json: delivery_json.to_owned(),
        });
        let delivery_key = serde_wasm_bindgen::to_value(&NookDatabase::sentinel_genesis_share_key(
            SentinelDbSentinelGenesisShareKey {
                store_id,
                device_id,
            },
        ))
        .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
        let delivery_value = serde_wasm_bindgen::to_value(delivery_json)
            .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
        store
            .put(&delivery_value, Some(&delivery_key))
            .await
            .map_err(|e| NookError::IndexedDb(format!("Put error: {e:?}")))?;
        let catalog_json = serde_json::to_string(&catalog).map_err(|e| {
            NookError::IndexedDb(format!("Sentinel share catalog serialize error: {e}"))
        })?;
        let catalog_value = serde_wasm_bindgen::to_value(&catalog_json)
            .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
        store
            .put(&catalog_value, Some(&catalog_key))
            .await
            .map_err(|e| NookError::IndexedDb(format!("Put error: {e:?}")))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|e| NookError::IndexedDb(format!("Transaction done error: {e:?}")))?;
        Ok(())
    }
}

impl NookDatabase {
    pub(crate) async fn load_sentinel_genesis_share_delivery(
        request: SentinelDbLoadSentinelGenesisShareDelivery<'_>,
    ) -> Result<StoredSentinelShareDelivery, NookError> {
        let SentinelDbLoadSentinelGenesisShareDelivery {
            store_id,
            device_id,
        } = request;
        if store_id.trim().is_empty() || device_id.trim().is_empty() {
            return Ok(StoredSentinelShareDelivery::NotDelivered);
        }
        Ok(
            match NookDatabase::idb_get_string(&NookDatabase::sentinel_genesis_share_key(
                SentinelDbSentinelGenesisShareKey {
                    store_id,
                    device_id,
                },
            ))
            .await?
            {
                StoredStringRecord::MissingKey => StoredSentinelShareDelivery::NotDelivered,
                StoredStringRecord::Stored(raw) => StoredSentinelShareDelivery::Delivered(raw),
            },
        )
    }
}

impl NookDatabase {
    pub(crate) async fn list_sentinel_genesis_share_deliveries(
        device_id: &str,
    ) -> Result<Vec<SentinelGenesisShareCatalogEntry>, NookError> {
        if device_id.trim().is_empty() {
            return Ok(Vec::new());
        }
        let StoredStringRecord::Stored(json) =
            NookDatabase::idb_get_string(SENTINEL_GENESIS_SHARE_CATALOG_KEY).await?
        else {
            return Ok(Vec::new());
        };
        let mut entries: Vec<SentinelGenesisShareCatalogEntry> = serde_json::from_str(&json)
            .map_err(|e| {
                NookError::IndexedDb(format!("Sentinel share catalog parse error: {e}"))
            })?;
        entries.retain(|entry| entry.device_id == device_id);
        entries.sort_by(|left, right| left.store_id.cmp(&right.store_id));
        Ok(entries)
    }
}

impl NookDatabase {
    pub(crate) async fn save_sentinel_genesis_finalization_pending(
        pending_json: &str,
    ) -> Result<(), NookError> {
        if pending_json.trim().is_empty() {
            return Err(NookError::Database(
                "Refusing to persist an empty Sentinel finalization plan.".to_owned(),
            ));
        }
        PendingSentinelGenesisFinalization::validate_for_storage(pending_json)?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: SENTINEL_GENESIS_FINALIZATION_PENDING_KEY,
            value: pending_json,
        })
        .await
    }
}

impl NookDatabase {
    pub(crate) async fn load_sentinel_genesis_finalization_pending()
    -> Result<SentinelFinalizationJournal, NookError> {
        Ok(
            match NookDatabase::idb_get_string(SENTINEL_GENESIS_FINALIZATION_PENDING_KEY).await? {
                StoredStringRecord::MissingKey => SentinelFinalizationJournal::NotPending,
                StoredStringRecord::Stored(raw) => SentinelFinalizationJournal::Pending(raw),
            },
        )
    }
}

impl NookDatabase {
    pub(crate) async fn clear_sentinel_genesis_finalization_pending() -> Result<(), NookError> {
        NookDatabase::idb_delete_key(SENTINEL_GENESIS_FINALIZATION_PENDING_KEY).await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use rexie::Rexie;
    use wasm_bindgen_test::*;

    use super::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn verified_sentinel_genesis_share_delivery_round_trips() -> anyhow::Result<()> {
        let _ = Rexie::delete("nook_db").await;
        let (store, device, delivery) = StoredSentinelGenesisDelivery::fixture()?;
        let (store_id, device_id, payload) = (store.as_str(), device.as_str(), delivery.as_str());
        NookDatabase::save_sentinel_genesis_share_delivery(
            SentinelDbSaveSentinelGenesisShareDelivery {
                store_id,
                device_id,
                delivery_json: payload,
            },
        )
        .await?;

        assert_eq!(
            NookDatabase::load_sentinel_genesis_share_delivery(
                SentinelDbLoadSentinelGenesisShareDelivery {
                    store_id,
                    device_id: device_id
                }
            )
            .await?,
            StoredSentinelShareDelivery::Delivered((payload).to_owned())
        );
        assert_eq!(
            NookDatabase::list_sentinel_genesis_share_deliveries(device_id).await?,
            vec![SentinelGenesisShareCatalogEntry {
                store_id: store_id.to_owned(),
                device_id: device_id.to_owned(),
                delivery_json: payload.to_owned(),
            }]
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn sentinel_storage_rejects_empty_inputs_without_writes() -> Result<(), crate::NookError>
    {
        let _ = Rexie::delete("nook_db").await;
        assert!(
            NookDatabase::save_sentinel_genesis_share_delivery(
                SentinelDbSaveSentinelGenesisShareDelivery {
                    store_id: "",
                    device_id: "device",
                    delivery_json: "payload"
                }
            )
            .await
            .is_err()
        );
        assert!(matches!(
            NookDatabase::load_sentinel_genesis_share_delivery(
                SentinelDbLoadSentinelGenesisShareDelivery {
                    store_id: "",
                    device_id: "device"
                }
            )
            .await?,
            StoredSentinelShareDelivery::NotDelivered
        ));
        assert!(
            NookDatabase::list_sentinel_genesis_share_deliveries("")
                .await?
                .is_empty()
        );
        assert!(
            NookDatabase::save_sentinel_genesis_finalization_pending(" ")
                .await
                .is_err()
        );
        assert!(matches!(
            NookDatabase::load_sentinel_genesis_finalization_pending().await?,
            SentinelFinalizationJournal::NotPending
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn sentinel_catalog_replaces_same_identity_and_filters_devices() -> anyhow::Result<()> {
        let _ = Rexie::delete("nook_db").await;
        let first = StoredSentinelGenesisDelivery::fixture()?;
        let other = StoredSentinelGenesisDelivery::fixture()?;
        for (store_id, device_id, delivery_json) in [&first, &other, &first] {
            NookDatabase::save_sentinel_genesis_share_delivery(
                SentinelDbSaveSentinelGenesisShareDelivery {
                    store_id,
                    device_id,
                    delivery_json,
                },
            )
            .await?;
        }
        assert!(
            NookDatabase::save_sentinel_genesis_share_delivery(
                SentinelDbSaveSentinelGenesisShareDelivery {
                    store_id: &first.0,
                    device_id: &first.1,
                    delivery_json: "plaintext"
                }
            )
            .await
            .is_err()
        );
        assert_eq!(
            NookDatabase::list_sentinel_genesis_share_deliveries(&first.1).await?,
            vec![SentinelGenesisShareCatalogEntry {
                store_id: first.0,
                device_id: first.1,
                delivery_json: first.2
            }]
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn finalization_pending_round_trip_can_be_cleared() -> anyhow::Result<()> {
        let _ = Rexie::delete("nook_db").await;
        let pending = PendingSentinelGenesisFinalization::fixture()?;
        NookDatabase::save_sentinel_genesis_finalization_pending(&pending).await?;
        assert_eq!(
            NookDatabase::load_sentinel_genesis_finalization_pending().await?,
            SentinelFinalizationJournal::Pending(pending)
        );
        NookDatabase::clear_sentinel_genesis_finalization_pending().await?;
        assert!(matches!(
            NookDatabase::load_sentinel_genesis_finalization_pending().await?,
            SentinelFinalizationJournal::NotPending
        ));
        Ok(())
    }
}
