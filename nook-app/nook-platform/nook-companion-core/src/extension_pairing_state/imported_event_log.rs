//! Imported event-log evidence admitted before a pairing grant is refreshed.

use super::{
    ExtensionEventCount, ExtensionPairingGrantApproval, ExtensionPairingStateError,
    StoredExtensionPairingGrant,
};
use nook_auth2::StoreId;
use nook_event_log::EventId;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ImportedExtensionEventLog {
    pub vault_store_id: StoreId,
    pub event_count: ExtensionEventCount,
    pub heads: Vec<String>,
    pub access_granted: bool,
}

/// A manager projection uses only the heads of its admitted graph. The
/// extension can still read older imported receipts with opaque text heads.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionEventLogProjection {
    pub vault_store_id: StoreId,
    pub event_count: ExtensionEventCount,
    pub heads: Vec<EventId>,
    pub access_granted: bool,
}

#[derive(Serialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "ImportedExtensionEventLog")]
pub struct ImportedExtensionEventLogReceipt(ExtensionEventLogProjection);

impl ExtensionEventCount {
    fn check_granted_heads(self, count: usize) -> Result<(), ImportedExtensionEventLogError> {
        if self.is_zero() || count == 0 {
            return Err(ImportedExtensionEventLogError);
        }
        Ok(())
    }
}

impl TryFrom<ExtensionEventLogProjection> for ImportedExtensionEventLogReceipt {
    type Error = ImportedExtensionEventLogError;

    fn try_from(projection: ExtensionEventLogProjection) -> Result<Self, Self::Error> {
        if projection.access_granted {
            projection
                .event_count
                .check_granted_heads(projection.heads.len())?;
        }
        Ok(Self(projection))
    }
}

enum ImportedExtensionAccess {
    Denied,
    Granted,
}

impl From<bool> for ImportedExtensionAccess {
    fn from(granted: bool) -> Self {
        if granted { Self::Granted } else { Self::Denied }
    }
}

impl ImportedExtensionEventLog {
    pub fn admit(self) -> Result<Self, ImportedExtensionEventLogError> {
        if matches!(
            ImportedExtensionAccess::from(self.access_granted),
            ImportedExtensionAccess::Granted
        ) {
            self.event_count.check_granted_heads(self.heads.len())?;
        }
        Ok(self)
    }
}

impl StoredExtensionPairingGrant {
    pub(super) fn from_import(
        grant: ExtensionPairingGrantApproval,
        imported: ImportedExtensionEventLog,
        observed_at: String,
    ) -> Result<Self, ExtensionPairingStateError> {
        if grant.keyring_label.trim().is_empty() {
            return Err(ExtensionPairingStateError::InvalidGrant);
        }
        if imported.vault_store_id != grant.vault_store_id {
            return Err(ExtensionPairingStateError::ImportedVaultMismatch);
        }
        if matches!(
            ImportedExtensionAccess::from(imported.access_granted),
            ImportedExtensionAccess::Denied
        ) {
            return Err(ExtensionPairingStateError::ImportedAccessDenied);
        }
        Ok(Self {
            vault_type: grant.vault_type,
            device_id: grant.device_id,
            device_public_key: grant.device_public_key,
            device_signing_public_key: grant.device_signing_public_key,
            device_label: grant.device_label,
            vault_store_id: grant.vault_store_id,
            vault_name: grant.vault_name,
            keyring_label: grant.keyring_label,
            approved_at: grant.approved_at,
            scopes: grant.scopes,
            sync_provider_count: grant.sync_provider_count,
            event_count: imported.event_count,
            event_log_heads: imported.heads,
            last_local_sync_at: observed_at,
        })
    }
}

#[derive(Debug, Clone, Copy, thiserror::Error)]
#[error("imported extension event-log evidence is inconsistent")]
pub struct ImportedExtensionEventLogError;
