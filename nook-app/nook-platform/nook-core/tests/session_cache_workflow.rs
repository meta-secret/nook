//! Regression tests for vault crypto restore after session state is dropped (bf04223).

use nook_auth2::{GenesisMembersRecordsRequest, VaultMember};
use nook_core::{VaultError, VaultStoreIdentityRef, VaultVersionWrite};

use nook_core::{
    AppKey, StoreId, VaultCrypto, VaultKeys, VaultProjectionCache, VaultRecordSet, VaultResult,
};

fn genesis_projection_yaml(
    keys: &VaultKeys,
    identity: &AppKey,
) -> VaultResult<nook_core::StoredVaultYaml> {
    let mut records = vec![identity.auth_record(&keys.secrets_key, &keys.members_key)?];
    records.extend(VaultMember::genesis_members_records(
        GenesisMembersRecordsRequest {
            identity,
            members_key: &keys.members_key,
            enrolled_at: "2026-06-28T00:00:00Z",
        },
    )?);
    let store_id = StoreId::generate()?;
    VaultRecordSet::serialize_yaml_with_store(
        &records,
        VaultStoreIdentityRef::Assigned(store_id.as_str()),
        VaultVersionWrite::Initial,
    )
    .map_err(VaultError::from)
}

#[test]
fn session_survives_provider_switch_simulation() -> VaultResult<()> {
    let keys = VaultKeys::generate()?;
    let identity = AppKey::generate()?;
    let yaml = genesis_projection_yaml(&keys, &identity)?;

    // Active session with crypto initialized.
    let crypto = VaultCrypto::new(&keys.secrets_key)?;
    crypto.encrypt_value("probe")?;

    // Provider sync / prepare_storage drops in-memory crypto but keeps YAML cache.
    drop(crypto);

    // Re-hydrate keys from projection cache (ensure_vault_crypto_from_cache path).
    let restored = VaultProjectionCache::from(&yaml)
        .bind(nook_core::ProjectionCacheScope::Unselected)?
        .unlock(&identity)?;
    assert!(
        restored.eq(&keys),
        "the projection cache restored different vault keys"
    );

    let restored_crypto = VaultCrypto::new(&restored.secrets_key)?;
    restored_crypto.encrypt_value("after-sync")?;
    Ok(())
}
