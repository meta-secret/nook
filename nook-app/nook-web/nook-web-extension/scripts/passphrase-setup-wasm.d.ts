// Bun treats the query as a separate instance of the generated module.
declare module '*nook_wasm.js?passphrase-setup' {
  export {
    default,
    configure_vault_application,
    decode_device_passphrase_setup_response,
    NookVaultManager,
  } from '$app-wasm'
}
