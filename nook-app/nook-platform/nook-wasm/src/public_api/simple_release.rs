use crate::storage::generation::SimpleGeneration;
use crate::{TypedInput, TypedOutput};
use nook_core::SimpleVaultSchema;
use nook_core::simple_release::compatibility::{
    SimpleCompatibilityKinds, SimpleCompatibilityReport, SimpleKeyringSchema, SimpleLocalInventory,
    SimpleReleaseCapabilities,
};
use nook_core::simple_release::{SimpleReleaseKinds, SimpleReleaseSwitcher};
use wasm_bindgen::prelude::wasm_bindgen;
use crate::NookError;

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn simple_release_switcher(build_json: &str, catalog_json: &str, mount: &str) -> Result<tsify::Ts<SimpleReleaseSwitcher>, NookError> {
    Ok(SimpleReleaseSwitcher::read(build_json, catalog_json, mount).encode()?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn simple_release_kinds() -> Result<tsify::Ts<SimpleReleaseKinds>, NookError> {
    Ok(SimpleReleaseKinds::default().encode()?)
}

/// Persisted format lineage of this exact compiled storage adapter.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn simple_vault_format_lineage() -> Result<tsify::Ts<nook_core::VaultGenerationLineage>, NookError> {
    Ok(SimpleGeneration::native_format().lineage().encode()?)
}

/// Semantic schema and wire version of this build's protected keyring writer.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn simple_keyring_schema() -> Result<tsify::Ts<SimpleKeyringSchema>, NookError> {
    Ok(SimpleKeyringSchema::compiled().encode()?)
}

/// Format identity and independently declared semantic version of this compiled storage writer.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn simple_vault_schema() -> Result<tsify::Ts<SimpleVaultSchema>, NookError> {
    Ok(SimpleGeneration::native_format().schema()?.encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn simple_release_capabilities() -> Result<tsify::Ts<SimpleReleaseCapabilities>, NookError> {
    Ok(SimpleReleaseCapabilities::compiled(SimpleGeneration::native_format()).encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn simple_release_compatibility(
    catalog_json: &str,
    inventory: &tsify::Ts<SimpleLocalInventory>,
) -> Result<tsify::Ts<SimpleCompatibilityReport>, NookError> {
    Ok(SimpleCompatibilityReport::read(catalog_json, inventory.decode()?).encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn simple_compatibility_kinds() -> Result<tsify::Ts<SimpleCompatibilityKinds>, NookError> {
    Ok(SimpleCompatibilityKinds::default().encode()?)
}
