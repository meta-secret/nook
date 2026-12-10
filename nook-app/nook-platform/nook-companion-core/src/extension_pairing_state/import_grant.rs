//! Destination authority for an extension-initiated cloud import.

use super::{
    ExtensionConnectScope, ExtensionPairingApprovalEpochMilliseconds, ExtensionPairingState,
    ExtensionPairingStateError, PairingGrantObservation,
};
use nook_auth2::{AppId, DevicePublicKey, DeviceSigningPublicKey, StoreId};

/// The approval and device keys that must remain current throughout an import.
#[derive(Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct BitwardenImportGrant {
    pub vault_store_id: StoreId,
    pub device_id: AppId,
    pub device_public_key: DevicePublicKey,
    pub device_signing_public_key: DeviceSigningPublicKey,
    pub approved_at: ExtensionPairingApprovalEpochMilliseconds,
}

impl BitwardenImportGrant {
    pub fn resolve(
        state: &ExtensionPairingState,
        store: &StoreId,
    ) -> Result<Self, ExtensionPairingStateError> {
        state.validate()?;
        let PairingGrantObservation::Stored(grant) = state.grant(store) else {
            return Err(ExtensionPairingStateError::VaultNotPaired);
        };
        if !grant.scopes.contains(&ExtensionConnectScope::VaultAccess) {
            return Err(ExtensionPairingStateError::ImportedAccessDenied);
        }
        Ok(Self {
            vault_store_id: grant.vault_store_id.clone(),
            device_id: AppId::try_from(grant.device_id.clone())
                .map_err(|_| ExtensionPairingStateError::InvalidGrant)?,
            device_public_key: DevicePublicKey::try_from(grant.device_public_key.clone())
                .map_err(|_| ExtensionPairingStateError::InvalidGrant)?,
            device_signing_public_key: DeviceSigningPublicKey::try_from(
                grant.device_signing_public_key.clone(),
            )
            .map_err(|_| ExtensionPairingStateError::InvalidGrant)?,
            approved_at: grant.approved_at,
        })
    }

    pub fn revalidate(
        &self,
        state: &ExtensionPairingState,
    ) -> Result<(), ExtensionPairingStateError> {
        match Self::resolve(state, &self.vault_store_id)? {
            current if current == *self => Ok(()),
            _ => Err(ExtensionPairingStateError::ImportedAccessDenied),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extension_pairing_state::tests::Fixture;
    use crate::{ExtensionPairingEntry, ExtensionPairingRecord, StoredExtensionPairingGrant};
    use nook_auth2::AppKey;
    use nook_event_log::SigningIdentity;

    fn state(grant: StoredExtensionPairingGrant) -> ExtensionPairingState {
        ExtensionPairingState {
            entries: vec![ExtensionPairingEntry {
                key: StoredExtensionPairingGrant::storage_key_for(&grant.vault_store_id),
                record: ExtensionPairingRecord::Grant(grant),
            }],
        }
    }

    #[test]
    fn network_wait_cannot_outlive_removal_replacement_or_loss_of_vault_scope() -> anyhow::Result<()>
    {
        let mut record = Fixture::grant();
        let device = AppKey::generate()?;
        let signer = SigningIdentity::from_seed_hex_stored(&"24".repeat(32))?;
        record.device_id = device.app_id().to_string();
        record.device_public_key = device.public_key().as_str().to_owned();
        record.device_signing_public_key = signer.public_key().as_str().to_owned();
        record.scopes = vec![ExtensionConnectScope::VaultAccess];
        let destination = record.vault_store_id.clone();
        let initial = state(record.clone());
        let grant = BitwardenImportGrant::resolve(&initial, &destination)?;
        grant.revalidate(&initial)?;
        assert_eq!(
            grant.revalidate(&ExtensionPairingState::default()),
            Err(ExtensionPairingStateError::VaultNotPaired)
        );
        assert!(BitwardenImportGrant::resolve(&initial, &Fixture::other_store()).is_err());
        let mut changed = record.clone();
        changed.approved_at = Fixture::approved_at("1753488000000")?;
        assert_eq!(
            grant.revalidate(&state(changed)),
            Err(ExtensionPairingStateError::ImportedAccessDenied)
        );
        record.scopes = vec![ExtensionConnectScope::PasswordFilling];
        assert_eq!(
            grant.revalidate(&state(record)),
            Err(ExtensionPairingStateError::ImportedAccessDenied)
        );
        Ok(())
    }
}
