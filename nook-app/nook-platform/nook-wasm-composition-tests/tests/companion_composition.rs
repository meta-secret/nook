use nook_companion_core::ExtensionConnectScope;

#[test]
fn core_extension_scope_values_roundtrip_for_both_wasm_crates() {
    for scope in [
        ExtensionConnectScope::VaultAccess,
        ExtensionConnectScope::PasswordFilling,
        ExtensionConnectScope::PasskeyManagement,
        ExtensionConnectScope::SyncProviderCredentials,
    ] {
        assert_eq!(ExtensionConnectScope::parse(scope.as_str()), Ok(scope));
    }
}

#[test]
fn both_wasm_crates_reject_unknown_extension_scope() {
    assert!(!nook_wasm::is_extension_connect_scope("unknown"));
    assert!(!nook_companion_wasm::is_extension_connect_scope("unknown"));
    assert!(nook_wasm::is_extension_connect_scope(
        ExtensionConnectScope::VaultAccess.as_str()
    ));
}
