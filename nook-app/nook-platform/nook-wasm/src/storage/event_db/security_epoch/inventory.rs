//! One read-only snapshot of what is actually present, not just advertised in the index.
use super::{EventString, VaultEventPersistence};
use crate::storage::indexed_db::StoredStringRecord;
use crate::{NookDatabase, NookError};
use nook_core::{EventId, Sha256Hex};
use rexie::{KeyRange, TransactionMode};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct LocalInventory {
    pub(crate) bodies: BTreeMap<EventId, Sha256Hex>,
    pub(crate) index: Vec<EventId>,
    pub(crate) heads: Vec<EventId>,
    pub(crate) epoch: StoredStringRecord,
    pub(crate) coverage: InventoryCoverage,
}

#[derive(PartialEq, Eq)]
pub(crate) enum InventoryCoverage {
    Complete,
    Repair,
}

impl InventoryCoverage {
    /// A malformed or non-canonical index entry forces a repair pull, even
    /// when a trimmed value would name an otherwise valid local event.
    fn admit_ids(&mut self, raw: Vec<String>) -> Vec<EventId> {
        raw.into_iter()
            .filter_map(|value| {
                if value.trim() == value
                    && let Ok(id) = EventId::try_from(value)
                {
                    return Some(id);
                }
                *self = Self::Repair;
                None
            })
            .collect()
    }
}

impl LocalInventory {
    pub(crate) fn available(&self) -> BTreeSet<EventId> {
        self.bodies.keys().cloned().collect()
    }
}

impl VaultEventPersistence<'_> {
    fn body_range(&self, after: &str) -> Result<KeyRange, NookError> {
        let start = self.event_key("");
        let key = |text: &str| {
            serde_wasm_bindgen::to_value(text)
                .map_err(|_| NookError::IndexedDb("Unable to encode inventory key.".to_owned()))
        };
        KeyRange::bound(
            &key(after)?,
            &key(&format!("{start}\u{ffff}"))?,
            Some(true),
            None,
        )
        .map_err(|_| NookError::IndexedDb("Invalid event inventory range.".to_owned()))
    }

    pub(crate) async fn inventory(&self) -> Result<LocalInventory, NookError> {
        let db = NookDatabase::open_nook_database().await?;
        let failure =
            |_| NookError::IndexedDb("Unable to read the vault event inventory.".to_owned());
        let transaction = db
            .transaction(&["events", "projections"], TransactionMode::ReadOnly)
            .map_err(failure)?;
        let events = transaction.store("events").map_err(failure)?;
        let projections = transaction.store("projections").map_err(failure)?;
        let index = EventString {
            store: &events,
            key: &self.index_key(),
            context: "Event index",
        }
        .list()
        .await?;
        let heads = EventString {
            store: &projections,
            key: &self.heads_key(),
            context: "Event heads",
        }
        .list()
        .await?;
        let epoch = EventString {
            store: &projections,
            key: &NookDatabase::epoch_key(self.store_id),
            context: "Event epoch",
        }
        .read()
        .await?;
        // Keep keys and bodies in one transaction. Their key order is identical,
        // even when another tab appends events during this read.
        const PAGE: u32 = 32;
        let prefix = self.event_key("");
        let mut coverage = InventoryCoverage::Complete;
        let index = coverage.admit_ids(index);
        let heads = coverage.admit_ids(heads);
        let indexed: BTreeSet<_> = index.iter().collect();
        let mut bodies = BTreeMap::new();
        let mut after = prefix.clone();
        loop {
            let keys = events
                .get_all_keys(Some(self.body_range(&after)?), Some(PAGE))
                .await
                .map_err(failure)?;
            if keys.is_empty() {
                break;
            }
            let values = events
                .get_all(Some(self.body_range(&after)?), Some(PAGE))
                .await
                .map_err(failure)?;
            if keys.len() != values.len() {
                return Err(NookError::IndexedDb(
                    "Inconsistent event inventory page.".to_owned(),
                ));
            }
            let count = keys.len();
            for (key, value) in keys.into_iter().zip(values) {
                after = key
                    .as_string()
                    .ok_or_else(|| NookError::IndexedDb("Malformed event key.".to_owned()))?;
                let raw = after
                    .strip_prefix(&prefix)
                    .ok_or_else(|| NookError::IndexedDb("Unexpected event scope.".to_owned()))?;
                match (EventId::parse(raw), value.as_string()) {
                    (Ok(id), Some(bytes)) if raw.trim() == raw && indexed.contains(&id) => {
                        bodies.insert(id, Sha256Hex::from_bytes(bytes.as_bytes()));
                    }
                    _ => coverage = InventoryCoverage::Repair,
                }
            }
            if count < PAGE as usize {
                break;
            }
        }
        transaction.done().await.map_err(failure)?;
        if bodies.len() != index.len() {
            coverage = InventoryCoverage::Repair;
        }
        Ok(LocalInventory {
            bodies,
            index,
            heads,
            epoch,
            coverage,
        })
    }
}

impl EventString<'_> {
    async fn list(&self) -> Result<Vec<String>, NookError> {
        match self.read().await? {
            StoredStringRecord::MissingKey => Ok(Vec::new()),
            StoredStringRecord::Stored(json) => serde_json::from_str(&json)
                .map_err(|error| NookError::Serialization(error.to_string())),
        }
    }
}
