use nook_auth2::MemberLabelState;
use nook_auth2::{
    AgeArmoredCiphertext, AppKey, KeyringDirectory, KeyringVaultDekEpoch,
    KeyringVaultDekEpochUpdate, KeyringVaultDekReconciliation, StoreId, VaultKeys,
};
use nook_auth2::{
    DirectoryOwnedVaultOpening, DirectoryVaultImport, KeyringCreation, KeyringVaultKeyOpening,
};

fn envelopes_for(
    app_key: &AppKey,
    keys: &VaultKeys,
) -> anyhow::Result<(AgeArmoredCiphertext, AgeArmoredCiphertext)> {
    Ok((
        app_key
            .public_key()
            .seal_bytes(keys.secrets_key.as_str().as_bytes())?,
        app_key
            .public_key()
            .seal_bytes(keys.members_key.as_str().as_bytes())?,
    ))
}

#[test]
fn imported_vault_reuses_keyring_that_owns_app_key() -> anyhow::Result<()> {
    let app_key = AppKey::generate()?;
    let mut directory = KeyringDirectory::empty();
    let resolved_keyring = directory.create_keyring(KeyringCreation {
        label: "Personal",
        app_key: &app_key,
        member_label: MemberLabelState::Unnamed,
    })?;
    directory = resolved_keyring.directory;
    let keyring_id = resolved_keyring.keyring_id;
    let first_store = StoreId::generate()?;
    let opened_keyring =
        directory.open_or_generate_vault_dek_for_keyring(DirectoryOwnedVaultOpening {
            keyring_id: &keyring_id,
            vault: KeyringVaultKeyOpening {
                app_key: &app_key,
                store_id: first_store.clone(),
            },
        })?;
    directory = opened_keyring.directory;
    let imported_store = StoreId::generate()?;
    let imported_keys = VaultKeys::generate()?;
    let (secrets_envelope, members_envelope) = envelopes_for(&app_key, &imported_keys)?;

    let resolved_keyring = directory.import_vault(DirectoryVaultImport {
        app_key: &app_key,
        store_id: imported_store.clone(),
        reconciliation: KeyringVaultDekReconciliation {
            secrets_envelope,
            members_envelope,
            epoch_update: KeyringVaultDekEpochUpdate::Observe {
                key_epoch: KeyringVaultDekEpoch::Known {
                    key_epoch: nook_auth2::KeyringVaultEventId::parse(&format!(
                        "sha256u:{}",
                        "e".repeat(43)
                    ))?,
                    checkpoint: nook_auth2::KeyringVaultEventId::parse(&format!(
                        "sha256u:{}",
                        "f".repeat(43)
                    ))?,
                },
                checkpoint_ancestors: Vec::new(),
            },
            authorized_auth_ids: vec![app_key.auth_id()],
        },
    })?;
    directory = resolved_keyring.directory;
    let imported_keyring = resolved_keyring.keyring_id;

    assert_eq!(imported_keyring, keyring_id);
    assert_eq!(directory.keyrings().len(), 1);
    assert!(directory.selected()?.owns_vault(&first_store));
    assert_eq!(
        directory.open_vault_dek_for_keyring(DirectoryOwnedVaultOpening {
            keyring_id: &keyring_id,
            vault: KeyringVaultKeyOpening {
                app_key: &app_key,
                store_id: imported_store
            }
        })?,
        imported_keys
    );
    Ok(())
}
