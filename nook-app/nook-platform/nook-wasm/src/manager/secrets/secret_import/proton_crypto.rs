//! The core reader admits the packet envelope before this browser operation.
//! Only authenticated bytes return to the core JSON parser.
use js_sys::Uint8Array;
use nook_core::{
    ProtonPassDecryptor, ProtonPassImportError, ProtonPassMessage, ProtonPassPlaintext,
};
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

pub(super) struct ProtonPassCrypto;

// Load the bundled crypto provider only for an admitted encrypted export.
// OpenPGP.js requires a JS string. Keep that immutable copy local to the
// decrypt call, and erase the mutable inputs on all completion paths.
#[wasm_bindgen(inline_js = r#"
export async function decryptProtonExport(encrypted, password) {
    try {
        const { readMessage, decrypt } = await import('openpgp');
        const config = {
            allowUnauthenticatedMessages: false,
            allowUnauthenticatedStream: false,
            ignoreMalformedPackets: false,
            ignoreUnsupportedPackets: false,
            maxDecompressedMessageSize: 64 * 1024 * 1024,
        };
        const message = await readMessage({ binaryMessage: encrypted, config });
        const { data } = await decrypt({
            message,
            passwords: [new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(password)],
            format: 'binary',
            config,
        });
        return data;
    } finally {
        password.fill(0);
        encrypted.fill(0);
    }
}
"#)]
extern "C" {
    #[wasm_bindgen(catch, js_name = decryptProtonExport)]
    async fn decrypt_proton_export(
        encrypted: Uint8Array,
        password: Uint8Array,
    ) -> Result<Uint8Array, js_sys::Error>;
}

impl ProtonPassDecryptor for ProtonPassCrypto {
    async fn decrypt(
        &self,
        encrypted: ProtonPassMessage<'_>,
        password: &str,
    ) -> Result<ProtonPassPlaintext, ProtonPassImportError> {
        let bytes = decrypt_proton_export(
            Uint8Array::from(encrypted.as_bytes()),
            Uint8Array::from(password.as_bytes()),
        )
        .await
        .map_err(|_| ProtonPassImportError::InvalidPassword)?;
        let plaintext = Zeroizing::new(bytes.to_vec());
        bytes.fill(0, 0, bytes.length());
        Ok(ProtonPassPlaintext::from_bytes(plaintext))
    }
}
