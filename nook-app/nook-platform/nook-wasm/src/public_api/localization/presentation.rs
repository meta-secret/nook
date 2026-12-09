use nook_i18n::VaultCountMessage;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        raw_numeric_public_api,
        reason = "FFI boundary: count passed as a JavaScript number"
    )
)]
pub fn vault_count_message_key(message: VaultCountMessage, count: u32) -> String {
    message.translation_key(count).to_owned()
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn sentinel_terminal_phase_label(text: &str) -> String {
    text.to_uppercase()
}
