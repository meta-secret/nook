//! Inspect only the pending-work markers in this copy's read-only transaction.
use super::DeviceInventory;
use idb::{KeyRange, Transaction};
use js_sys::JsString;
use nook_core::VaultGenerationValue;
use nook_core::simple_release::compatibility::SimpleLocalMigration;
use wasm_bindgen::JsCast;

pub(super) struct OutboxInspection;

impl OutboxInspection {
    pub(super) async fn inspect(tx: &Transaction) -> SimpleLocalMigration {
        match DeviceInventory::has_prefix(tx, "outbox", "outbox:", "outbox;", false).await {
            Ok(true) => SimpleLocalMigration::Blocked,
            Err(_) => SimpleLocalMigration::Unknown,
            Ok(false) => Self::indices(tx)
                .await
                .unwrap_or(SimpleLocalMigration::Unknown),
        }
    }

    /// Read one index at a time, never its key or the queued events. Stop at
    /// the first blocker. A partial scan cannot establish an empty outbox.
    async fn indices(tx: &Transaction) -> Result<SimpleLocalMigration, idb::Error> {
        const MAX_INDICES: usize = 64;
        let range = KeyRange::bound(
            &JsString::from("outbox_index:"),
            &JsString::from("outbox_index;"),
            Some(false),
            Some(true),
        )?;
        let store = tx.object_store("outbox")?;
        let Some(mut cursor) = store.open_cursor(Some(range.into()), None)?.await? else {
            return Ok(SimpleLocalMigration::NoKnownBlocker);
        };
        for _ in 0..MAX_INDICES {
            let value = cursor.value()?;
            let Some(text) = value.dyn_ref::<JsString>() else {
                return Ok(SimpleLocalMigration::Unknown);
            };
            match Self::index(text) {
                SimpleLocalMigration::NoKnownBlocker => {}
                blocker @ (SimpleLocalMigration::Blocked | SimpleLocalMigration::Unknown) => {
                    return Ok(blocker);
                }
            }
            let Some(next) = cursor.next(None)?.await? else {
                return Ok(SimpleLocalMigration::NoKnownBlocker);
            };
            cursor = next;
        }
        Ok(SimpleLocalMigration::Unknown)
    }

    fn index(text: &JsString) -> SimpleLocalMigration {
        // An empty index serializes to two characters. Bound even whitespace
        // padding before copying any provider metadata into WASM memory.
        match text.length() {
            0..=128 => {
                SimpleLocalMigration::outbox_index(&VaultGenerationValue::Text(String::from(text)))
            }
            _ => SimpleLocalMigration::Unknown,
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::generation::inventory::tests::Fixture;
    use nook_core::simple_release::compatibility::{SimpleLocalContents, SimpleLocalState};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    async fn provider_indices_affect_migration_without_exposing_keys_or_hiding_the_vault()
    -> anyhow::Result<()> {
        use SimpleLocalMigration::{Blocked, NoKnownBlocker, Unknown};
        let base = Fixture::name()?;
        let later = Fixture::name()?;
        let db = Fixture::db(&base, false).await?;
        Fixture::put(&db, "vault", "vault:PRIVATE", "PRIVATE").await?;
        let empty = serde_json::to_string(&Vec::<String>::new())?;
        Fixture::put(&db, "outbox", "outbox_index:first", &empty).await?;
        let pending = serde_json::to_string(&["PRIVATE-EVENT"])?;
        let oversized = format!("{}{empty}", " ".repeat(129));
        for (index, expected) in [
            (pending.as_str(), Blocked),
            ("malformed", Unknown),
            (oversized.as_str(), Unknown),
            (empty.as_str(), NoKnownBlocker),
        ] {
            Fixture::put(&db, "outbox", "outbox_index:second-PRIVATE", index).await?;
            let observed = Fixture::observe(&base, &later).await?;
            let [source, _] = observed.as_slice() else {
                anyhow::bail!("expected both generations")
            };
            assert_eq!(source.migration, expected);
            assert_eq!(source.state, SimpleLocalState::Active);
            assert_eq!(source.contents, SimpleLocalContents::Vault);
            assert!(!serde_json::to_string(&observed)?.contains("PRIVATE"));
        }
        Fixture::put(&db, "outbox", "outbox:queued", "PRIVATE").await?;
        let observed = Fixture::observe(&base, &later).await?;
        assert!(matches!(observed.as_slice(), [source, _] if source.migration == Blocked));
        Ok(())
    }
}
