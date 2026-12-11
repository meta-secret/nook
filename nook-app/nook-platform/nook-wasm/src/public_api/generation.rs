#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]
use crate::storage::generation::SimpleGeneration;
use crate::{TypedOutput, storage::generation::inventory::DeviceInventory};
use nook_core::simple_release::compatibility::SimpleLocalInventory;
use wasm_bindgen::prelude::wasm_bindgen;
use crate::NookError;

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
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn simple_vault_migration_status() -> Result<SimpleVaultMigrationStatus, crate::NookRejection> {
    SimpleGeneration::status().await.map_err(Into::into)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn migrate_simple_vault_generation() -> Result<(), crate::NookRejection> {
    SimpleGeneration::migrate().await.map_err(Into::into)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn simple_vault_can_clean_generations() -> Result<bool, crate::NookRejection> {
    SimpleGeneration::can_clean().await.map_err(Into::into)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn clean_simple_vault_generations() -> Result<(), crate::NookRejection> {
    SimpleGeneration::clean().await.map_err(Into::into)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn inspect_simple_local_formats() -> Result<tsify::Ts<SimpleLocalInventory>,crate::NookRejection> {
    Ok(DeviceInventory::inspect().await.encode()?)
}
