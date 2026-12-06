#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]
use crate::storage::generation::SimpleGeneration;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SimpleVaultMigrationStatus {
    Ready,
    MigrationRequired,
    DeviceProtectionRequired,
    Retired,
    PendingOutbox,
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn simple_vault_migration_status() -> Result<SimpleVaultMigrationStatus, JsError> {
    SimpleGeneration::status().await.map_err(Into::into)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn migrate_simple_vault_generation() -> Result<(), JsError> {
    SimpleGeneration::migrate().await.map_err(Into::into)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn simple_vault_can_clean_generations() -> Result<bool, JsError> {
    SimpleGeneration::can_clean().await.map_err(Into::into)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn clean_simple_vault_generations() -> Result<(), JsError> {
    SimpleGeneration::clean().await.map_err(Into::into)
}
