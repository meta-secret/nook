//! Current row names in the browser vault store. Other stores have separate formats.
use super::{KeyringDirectoryV1, StoreId, VaultGenerationImage, VaultGenerationMigrationError};
use crate::{AppId, EventId, SECRET_SEARCH_CATALOG_BUCKET_COUNT, Sha256Hex};

impl VaultGenerationImage {
    /// Check the physical key before reading a value for copying or replacement.
    /// Payload validation and identity binding still apply to admitted rows.
    pub fn validate_vault_key(key: &str) -> Result<(), VaultGenerationMigrationError> {
        let store = |id: &str| StoreId::parse(id).is_ok_and(|parsed| parsed.as_str() == id);
        let known = match key {
            KeyringDirectoryV1::STORAGE_KEY
            | "local_identity_keyring_v1"
            | "retired_app_ids_v1"
            | "device_access_profile"
            | "active_vault_id"
            | "vault_registry"
            | "pending_new_local_vault"
            | "event_log:mode"
            | "pending_simple_genesis_v1"
            | "pending_local_identity_recovery_cleanup_v1"
            | "sentinel_genesis_share_catalog"
            | "sentinel_genesis_finalization_pending" => true,
            _ => match key.split_once(':') {
                Some(("vault" | "pending_identity_reconciliation_v2", id)) => store(id),
                Some(("device_access_profile", id)) => AppId::is_valid(id),
                Some(("sentinel_genesis_share", scope)) => scope
                    .split_once(':')
                    .is_some_and(|(id, app)| store(id) && AppId::is_valid(app)),
                Some(("secret_search_v2", scope)) => {
                    scope.split_once(':').is_some_and(|(id, bucket)| {
                        store(id)
                            && bucket.len() == 2
                            && bucket.bytes().all(|b| b.is_ascii_digit())
                            && bucket
                                .parse::<u8>()
                                .is_ok_and(|n| n < SECRET_SEARCH_CATALOG_BUCKET_COUNT)
                    })
                }
                Some(("companion-pairing-activation", scope)) => match scope.split_once(':') {
                    Some(("gate", id)) => store(id),
                    Some((digest, row))
                        if Sha256Hex::parse(digest).is_ok_and(|id| id.as_str() == digest) =>
                    {
                        row == "providers"
                            || row.strip_prefix("event:").is_some_and(|event| {
                                EventId::parse(event).is_ok_and(|id| id.as_str() == event)
                            })
                    }
                    _ => false,
                },
                _ => false,
            },
        };
        if known {
            Ok(())
        } else {
            Err(VaultGenerationMigrationError::InvalidRecord)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_current_physical_names_and_exact_scopes_are_admitted() {
        let digest = Sha256Hex::from_bytes(b"candidate");
        for key in [
            "identity_directory_v1",
            "local_identity_keyring_v1",
            "retired_app_ids_v1",
            "device_access_profile",
            "device_access_profile:0123456789abcdef",
            "active_vault_id",
            "vault_registry",
            "pending_new_local_vault",
            "event_log:mode",
            "pending_simple_genesis_v1",
            "pending_local_identity_recovery_cleanup_v1",
            "pending_identity_reconciliation_v2:store_requestvlt1",
            "sentinel_genesis_share_catalog",
            "sentinel_genesis_finalization_pending",
            "sentinel_genesis_share:store_requestvlt1:0123456789abcdef",
            "vault:store_requestvlt1",
            "secret_search_v2:store_requestvlt1:02",
            "companion-pairing-activation:gate:store_requestvlt1",
            &format!("companion-pairing-activation:{digest}:providers"),
            &format!(
                "companion-pairing-activation:{digest}:event:sha256u:4qqou7VpmiFgS3pZvRqFNfS7M6nHIh9N5Je-rDX84Xo"
            ),
        ] {
            assert!(VaultGenerationImage::validate_vault_key(key).is_ok());
        }
        for key in [
            "unknown",
            "vault_registry:other",
            "event_log:other",
            "vault:",
            "vault:store_requestvlt1 ",
            "device_access_profile: 0123456789abcdef",
            "pending_identity_reconciliation_v2:",
            "sentinel_genesis_share:store_requestvlt1",
            "secret_search_v2:store_requestvlt1:64",
            "secret_search_v2:store_requestvlt1:2",
            "companion-pairing-activation:unknown:providers",
            &format!("companion-pairing-activation:{digest}:unknown"),
        ] {
            assert!(matches!(
                VaultGenerationImage::validate_vault_key(key),
                Err(VaultGenerationMigrationError::InvalidRecord)
            ));
        }
    }
}
