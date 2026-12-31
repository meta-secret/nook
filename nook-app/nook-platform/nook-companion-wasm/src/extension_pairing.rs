//! WASM pairing-storage boundary delegates to the portable pairing-state domain.

use nook_companion_core::ExtensionConnectScope;
use nook_companion_core::ExtensionPairingVaultType;
use nook_companion_core::StoreId;
use nook_companion_core::{
    ExtensionPairingState, ExtensionReadySetup, PairingDirectory, StoredExtensionPairingGrant,
};
use tsify::Tsify;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_pairing_grant_storage_key(vault_store_id: &str) -> Result<String, JsError> {
    let store_id =
        StoreId::parse(vault_store_id).map_err(|error| JsError::new(&error.to_string()))?;
    Ok(StoredExtensionPairingGrant::storage_key_for(&store_id))
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_pairing_setup_storage_key() -> String {
    nook_companion_core::EXTENSION_SETUP_KEY.to_owned()
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_vault_access_scope()
-> Result<tsify::Ts<nook_companion_core::ExtensionConnectScope>, wasm_bindgen::JsError> {
    let result = { ExtensionConnectScope::VaultAccess };
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_password_filling_scope()
-> Result<tsify::Ts<nook_companion_core::ExtensionConnectScope>, wasm_bindgen::JsError> {
    let result = { ExtensionConnectScope::PasswordFilling };
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_passkey_management_scope()
-> Result<tsify::Ts<nook_companion_core::ExtensionConnectScope>, wasm_bindgen::JsError> {
    let result = { ExtensionConnectScope::PasskeyManagement };
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_sync_provider_credentials_scope()
-> Result<tsify::Ts<nook_companion_core::ExtensionConnectScope>, wasm_bindgen::JsError> {
    let result = { ExtensionConnectScope::SyncProviderCredentials };
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn is_extension_connect_scope(value: &str) -> bool {
    ExtensionConnectScope::try_from(value).is_ok()
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn admit_extension_pairing_vault_type(
    value: &str,
) -> Result<tsify::Ts<nook_companion_core::ExtensionPairingVaultType>, wasm_bindgen::JsError> {
    let result = ExtensionPairingVaultType::try_from(value)
        .map_err(|error| JsError::new(&error.to_string()))?;
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn create_extension_pairing_state(
    input: &tsify::Ts<nook_companion_core::CreateExtensionPairingStateInput>,
) -> Result<tsify::Ts<nook_companion_core::ExtensionPairingState>, wasm_bindgen::JsError> {
    let input = input
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;

    let result =
        ExtensionPairingState::try_from(input).map_err(|error| JsError::new(&error.to_string()))?;
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn refresh_extension_pairing_grant(
    input: &tsify::Ts<nook_companion_core::RefreshExtensionPairingGrantInput>,
) -> Result<tsify::Ts<nook_companion_core::ExtensionPairingState>, wasm_bindgen::JsError> {
    let input = input
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;

    let result =
        ExtensionPairingState::try_from(input).map_err(|error| JsError::new(&error.to_string()))?;
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

/// The storage entries for a keyring the web app added the extension to.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_keyring_storage_items(
    keyring: &tsify::Ts<nook_companion_core::StoredExtensionKeyring>,
) -> Result<tsify::Ts<ExtensionPairingState>, JsError> {
    let keyring = keyring
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;
    let state = ExtensionPairingState::try_from(keyring)
        .map_err(|error| JsError::new(&error.to_string()))?;
    Tsify::into_ts(&state).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

/// Every keyring the extension joined, the latest approval first.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_pairing_keyrings(
    state: &tsify::Ts<ExtensionPairingState>,
) -> Result<Vec<tsify::Ts<nook_companion_core::StoredExtensionKeyring>>, JsError> {
    let state = state
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;
    let state =
        PairingDirectory::try_from(&state).map_err(|error| JsError::new(&error.to_string()))?;
    state
        .keyrings()
        .iter()
        .copied()
        .map(Tsify::into_ts)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| JsError::new("Typed WASM output could not be encoded."))
}

/// What the extension is connected to: nothing, a keyring with no vault
/// yet, or a vault that is set up.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_vault_connection(
    state: &tsify::Ts<ExtensionPairingState>,
) -> Result<tsify::Ts<nook_companion_core::ExtensionVaultConnection>, JsError> {
    let state = state
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;
    let state =
        PairingDirectory::try_from(&state).map_err(|error| JsError::new(&error.to_string()))?;
    Tsify::into_ts(&state.vault_connection())
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn ordered_extension_pairing_grants(
    state: &tsify::Ts<nook_companion_core::ExtensionPairingState>,
) -> Result<Vec<tsify::Ts<nook_companion_core::StoredExtensionPairingGrant>>, wasm_bindgen::JsError>
{
    let state = state
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;
    let state =
        PairingDirectory::try_from(&state).map_err(|error| JsError::new(&error.to_string()))?;
    let result = { state.ordered_grants() };
    result
        .iter()
        .copied()
        .map(Tsify::into_ts)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| JsError::new("Typed WASM output could not be encoded."))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn selected_extension_pairing_grant(
    state: &tsify::Ts<nook_companion_core::ExtensionPairingState>,
) -> Result<tsify::Ts<nook_companion_core::SelectedExtensionPairingGrant>, wasm_bindgen::JsError> {
    let state = state
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;
    let state =
        PairingDirectory::try_from(&state).map_err(|error| JsError::new(&error.to_string()))?;
    let result = { state.selected_grant() };
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn first_extension_pairing_grant(
    state: &tsify::Ts<nook_companion_core::ExtensionPairingState>,
) -> Result<tsify::Ts<nook_companion_core::SelectedExtensionPairingGrant>, wasm_bindgen::JsError> {
    let state = state
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;
    let state =
        PairingDirectory::try_from(&state).map_err(|error| JsError::new(&error.to_string()))?;
    let result = { state.first_grant() };
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_setup_after_pairing_grant_removal(
    input: &tsify::Ts<nook_companion_core::ExtensionPairingGrantRemovalInput>,
) -> Result<tsify::Ts<nook_companion_core::ExtensionSetupAfterRemoval>, wasm_bindgen::JsError> {
    let input = input
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;
    let result = {
        PairingDirectory::try_from(&input.state)
            .map_err(|error| JsError::new(&error.to_string()))?
            .setup_after_removal(&input.removed_vault_store_id)
    };
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn select_default_extension_pairing_vault(
    input: &tsify::Ts<nook_companion_core::ExtensionDefaultVaultSelectionInput>,
) -> Result<tsify::Ts<nook_companion_core::ExtensionPairingState>, wasm_bindgen::JsError> {
    let input = input
        .to_rust()
        .map_err(|_| JsError::new("Typed WASM value could not be converted."))?;
    let result = PairingDirectory::try_from(&input.state)
        .map_err(|error| JsError::new(&error.to_string()))?
        .select_default_vault(&input.vault_store_id)
        .map_err(|error| JsError::new(&error.to_string()))?;
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn is_stored_extension_pairing_grant_json(value: &str) -> bool {
    StoredExtensionPairingGrant::try_from(value).is_ok()
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn is_extension_ready_setup_json(value: &str) -> bool {
    ExtensionReadySetup::try_from(value).is_ok()
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_stored_extension_pairing_grant_json(
    value: &str,
) -> Result<tsify::Ts<StoredExtensionPairingGrant>, wasm_bindgen::JsError> {
    let result = StoredExtensionPairingGrant::try_from(value)
        .map_err(|error| JsError::new(&error.to_string()))?;
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_extension_ready_setup_json(
    value: &str,
) -> Result<tsify::Ts<ExtensionReadySetup>, wasm_bindgen::JsError> {
    let result =
        ExtensionReadySetup::try_from(value).map_err(|error| JsError::new(&error.to_string()))?;
    Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM value could not be converted."))
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use nook_companion_core::ExtensionConnectScope;
    use nook_companion_core::ExtensionPairingApprovalEpochMilliseconds;
    use nook_companion_core::ExtensionPairingRecord;
    use nook_companion_core::ExtensionPairingVaultType;
    use nook_companion_core::ExtensionSetupAfterRemoval;
    use nook_companion_core::ExtensionVaultConnection;
    use nook_companion_core::SelectedExtensionPairingGrant;
    use nook_companion_core::StoreId;
    use nook_companion_core::StoredExtensionKeyring;

    struct PairingFixture;

    impl PairingFixture {
        fn joined_keyring() -> StoredExtensionKeyring {
            StoredExtensionKeyring {
                keyring_id: "identity-personal".to_owned(),
                keyring_label: "Personal".to_owned(),
                device_id: "device-test".to_owned(),
                device_public_key: "age1test".to_owned(),
                device_signing_public_key: "signing-test".to_owned(),
                device_label: "Nook Extension".to_owned(),
                approved_at: ExtensionPairingApprovalEpochMilliseconds::MINIMUM,
                scopes: vec![ExtensionConnectScope::VaultAccess],
            }
        }

        fn approval() -> nook_companion_core::ExtensionPairingGrantApproval {
            nook_companion_core::ExtensionPairingGrantApproval {
                vault_type: ExtensionPairingVaultType::Simple,
                device_id: "device-test".to_owned(),
                device_public_key: "age1test".to_owned(),
                device_signing_public_key: "signing-test".to_owned(),
                device_label: "Nook Extension".to_owned(),
                vault_store_id: StoreId::before_genesis_placeholder(),
                vault_name: "Personal".to_owned(),
                keyring_label: "Personal keyring".to_owned(),
                approved_at: ExtensionPairingApprovalEpochMilliseconds::MINIMUM,
                scopes: vec![ExtensionConnectScope::PasswordFilling],
                sync_provider_count: 1.into(),
            }
        }

        fn imported_event_log(event_count: u32) -> nook_companion_core::ImportedExtensionEventLog {
            nook_companion_core::ImportedExtensionEventLog {
                vault_store_id: StoreId::before_genesis_placeholder(),
                event_count: event_count.into(),
                heads: vec![format!("event-{event_count}")],
                access_granted: true,
            }
        }
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn joined_keyring_round_trips_before_its_first_vault() -> Result<(), JsError> {
        let joined = PairingFixture::joined_keyring();
        let state = extension_keyring_storage_items(&joined.into_ts()?)?;
        let keyrings = extension_pairing_keyrings(&state)?;
        let [stored] = keyrings.as_slice() else {
            return Err(JsError::new("Expected one joined keyring."));
        };
        assert_eq!(stored.to_rust()?, joined);
        assert_eq!(
            extension_vault_connection(&state)?.to_rust()?,
            ExtensionVaultConnection::KeyringWithoutVault
        );
        Ok(())
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn keyring_stored_under_another_identity_cannot_establish_a_connection() -> Result<(), JsError>
    {
        use nook_companion_core::ExtensionPairingEntry;

        let state = ExtensionPairingState {
            entries: vec![ExtensionPairingEntry {
                key: StoredExtensionKeyring::storage_key_for("identity-work"),
                record: ExtensionPairingRecord::Keyring(PairingFixture::joined_keyring()),
            }],
        };
        assert!(extension_vault_connection(&state.into_ts()?).is_err());
        Ok(())
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn admission_rejects_vault_types_outside_the_companion_vocabulary() -> Result<(), JsError> {
        assert_eq!(
            admit_extension_pairing_vault_type("simple")?.to_rust()?,
            ExtensionPairingVaultType::Simple
        );
        assert!(admit_extension_pairing_vault_type("sentinel").is_err());
        assert!(admit_extension_pairing_vault_type("external-value").is_err());
        Ok(())
    }
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn typed_pairing_exports_preserve_state_across_round_trip_and_rejection() -> Result<(), JsError>
    {
        use nook_companion_core::{
            CreateExtensionPairingStateInput, ExtensionPairingGrantRemovalInput,
            RefreshExtensionPairingGrantInput,
        };
        use tsify::{Ts, Tsify};
        use wasm_bindgen::JsValue;
        let input = CreateExtensionPairingStateInput {
            grant: PairingFixture::approval(),
            imported: PairingFixture::imported_event_log(2),
            observed_at: "2026-09-05T00:00:01.000Z".to_owned(),
        };
        let state = create_extension_pairing_state(&input.into_ts()?)?;
        let original = state.to_rust()?;
        let grant = ordered_extension_pairing_grants(&state)?
            .into_iter()
            .next()
            .ok_or_else(|| JsError::new("created pairing state has no grant"))?
            .to_rust()?;
        assert_eq!(grant.event_count, 2.into());
        assert_eq!(
            first_extension_pairing_grant(&state)?.to_rust()?,
            SelectedExtensionPairingGrant::Selected {
                grant: Box::new(grant.clone())
            }
        );
        assert_eq!(
            selected_extension_pairing_grant(&state)?.to_rust()?,
            SelectedExtensionPairingGrant::Selected {
                grant: Box::new(grant.clone())
            }
        );
        let grant_json = serde_json::to_string(&grant)?;
        assert!(is_stored_extension_pairing_grant_json(&grant_json));
        assert!(!is_stored_extension_pairing_grant_json("{}"));
        assert_eq!(
            decode_stored_extension_pairing_grant_json(&grant_json)?.to_rust()?,
            grant
        );
        let setup = original
            .entries
            .iter()
            .find_map(|entry| match &entry.record {
                ExtensionPairingRecord::Setup(setup) => Some(setup.clone()),
                ExtensionPairingRecord::Grant(_) | ExtensionPairingRecord::Keyring(_) => None,
            })
            .ok_or_else(|| JsError::new("created pairing state has no setup"))?;
        let setup_json = serde_json::to_string(&setup)?;
        assert!(is_extension_ready_setup_json(&setup_json));
        assert_eq!(
            decode_extension_ready_setup_json(&setup_json)?.to_rust()?,
            setup
        );
        let refreshed = refresh_extension_pairing_grant(
            &RefreshExtensionPairingGrantInput {
                grant,
                imported: PairingFixture::imported_event_log(4),
                observed_at: "2026-09-05T00:00:04.000Z".to_owned(),
                select: true,
            }
            .into_ts()?,
        )?;
        let refreshed_grant = ordered_extension_pairing_grants(&refreshed)?
            .into_iter()
            .next()
            .ok_or_else(|| JsError::new("refreshed pairing state has no grant"))?
            .to_rust()?;
        assert_eq!(refreshed_grant.event_count, 4.into());
        assert_eq!(
            extension_setup_after_pairing_grant_removal(
                &ExtensionPairingGrantRemovalInput {
                    state: refreshed.to_rust()?,
                    removed_vault_store_id: StoreId::before_genesis_placeholder(),
                }
                .into_ts()?
            )?
            .to_rust()?,
            ExtensionSetupAfterRemoval::NoPairedVault
        );
        assert!(
            create_extension_pairing_state(&Ts::new_unchecked(JsValue::from_str("invalid")))
                .is_err()
        );
        assert!(
            refresh_extension_pairing_grant(&Ts::new_unchecked(JsValue::from_str("invalid")))
                .is_err()
        );
        assert!(
            ordered_extension_pairing_grants(&Ts::new_unchecked(JsValue::from_str("invalid")))
                .is_err()
        );
        assert!(
            selected_extension_pairing_grant(&Ts::new_unchecked(JsValue::from_str("invalid")))
                .is_err()
        );
        assert!(
            first_extension_pairing_grant(&Ts::new_unchecked(JsValue::from_str("invalid")))
                .is_err()
        );
        assert!(
            extension_setup_after_pairing_grant_removal(&Ts::new_unchecked(JsValue::from_str(
                "invalid"
            )))
            .is_err()
        );
        assert!(decode_stored_extension_pairing_grant_json("{}").is_err());
        assert!(decode_extension_ready_setup_json("{}").is_err());
        assert_eq!(state.to_rust()?, original);
        Ok(())
    }
}
