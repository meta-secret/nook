#[test]
fn both_wasm_crates_reject_unknown_extension_scope() {
    for scope in [
        "vault-access",
        "password-filling",
        "passkey-management",
        "sync-provider-credentials",
    ] {
        assert!(nook_wasm::is_extension_connect_scope(scope));
        assert!(nook_companion_wasm::is_extension_connect_scope(scope));
    }
    assert!(!nook_wasm::is_extension_connect_scope("unknown"));
    assert!(!nook_companion_wasm::is_extension_connect_scope("unknown"));
}
