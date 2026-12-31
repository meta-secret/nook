//! Imported event-log evidence admitted before a pairing grant is refreshed.

use super::{
    CreateExtensionPairingStateInput, EXTENSION_SETUP_KEY, ExtensionEventCount,
    ExtensionPairingEntry, ExtensionPairingGrantApproval, ExtensionPairingRecord,
    ExtensionPairingState, ExtensionPairingStateError, ExtensionReadySetup, PairingSelection,
    RefreshExtensionPairingGrantInput, StoredExtensionPairingGrant,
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

/// Only an approved, nonempty log can contribute heads to a pairing.
struct GrantedEventLog {
    event_count: ExtensionEventCount,
    heads: Vec<String>,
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

impl TryFrom<&ImportedExtensionEventLog> for ImportedExtensionAccess {
    type Error = ImportedExtensionEventLogError;

    fn try_from(wire: &ImportedExtensionEventLog) -> Result<Self, Self::Error> {
        match wire {
            ImportedExtensionEventLog {
                access_granted: false,
                ..
            } => Ok(Self::Denied),
            ImportedExtensionEventLog {
                access_granted: true,
                event_count,
                heads,
                ..
            } => {
                event_count.check_granted_heads(heads.len())?;
                Ok(Self::Granted)
            }
        }
    }
}

impl ImportedExtensionEventLog {
    /// The status wire also reports denied imports, including empty ones.
    pub fn admit(self) -> Result<Self, ImportedExtensionEventLogError> {
        ImportedExtensionAccess::try_from(&self)?;
        Ok(self)
    }

    fn for_vault(self, expected: &StoreId) -> Result<GrantedEventLog, ExtensionPairingStateError> {
        if self.vault_store_id != *expected {
            return Err(ExtensionPairingStateError::ImportedVaultMismatch);
        }
        match ImportedExtensionAccess::try_from(&self)
            .map_err(|_| ExtensionPairingStateError::InvalidGrant)?
        {
            ImportedExtensionAccess::Denied => {
                Err(ExtensionPairingStateError::ImportedAccessDenied)
            }
            ImportedExtensionAccess::Granted => Ok(GrantedEventLog {
                event_count: self.event_count,
                heads: self.heads,
            }),
        }
    }
}

impl From<StoredExtensionPairingGrant> for ExtensionPairingGrantApproval {
    fn from(grant: StoredExtensionPairingGrant) -> Self {
        Self {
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
        }
    }
}

struct GrantedPairingImport {
    grant: ExtensionPairingGrantApproval,
    log: GrantedEventLog,
    observed_at: String,
}

impl TryFrom<CreateExtensionPairingStateInput> for GrantedPairingImport {
    type Error = ExtensionPairingStateError;

    fn try_from(input: CreateExtensionPairingStateInput) -> Result<Self, Self::Error> {
        let CreateExtensionPairingStateInput {
            grant,
            imported,
            observed_at,
        } = input;
        match grant.keyring_label.trim() {
            "" => Err(ExtensionPairingStateError::InvalidGrant),
            _ => Ok(Self {
                log: imported.for_vault(&grant.vault_store_id)?,
                grant,
                observed_at,
            }),
        }
    }
}

impl GrantedPairingImport {
    fn apply(
        self,
        selection: PairingSelection,
    ) -> Result<ExtensionPairingState, ExtensionPairingStateError> {
        let Self {
            grant,
            log,
            observed_at,
        } = self;
        let stored = StoredExtensionPairingGrant {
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
            event_count: log.event_count,
            event_log_heads: log.heads,
            last_local_sync_at: observed_at,
        };
        let key = StoredExtensionPairingGrant::storage_key_for(&stored.vault_store_id);
        let mut entries = Vec::new();
        match selection {
            PairingSelection::Select => {
                let setup = ExtensionReadySetup::from(&stored);
                entries.push(ExtensionPairingEntry {
                    key,
                    record: ExtensionPairingRecord::Grant(stored),
                });
                entries.push(ExtensionPairingEntry {
                    key: EXTENSION_SETUP_KEY.to_owned(),
                    record: ExtensionPairingRecord::Setup(setup),
                });
            }
            PairingSelection::KeepCurrent => {
                entries.push(ExtensionPairingEntry {
                    key,
                    record: ExtensionPairingRecord::Grant(stored),
                });
            }
        }
        let state = ExtensionPairingState { entries };
        state.validate()?;
        Ok(state)
    }
}

impl TryFrom<CreateExtensionPairingStateInput> for ExtensionPairingState {
    type Error = ExtensionPairingStateError;

    fn try_from(input: CreateExtensionPairingStateInput) -> Result<Self, Self::Error> {
        GrantedPairingImport::try_from(input)?.apply(PairingSelection::Select)
    }
}

impl TryFrom<RefreshExtensionPairingGrantInput> for ExtensionPairingState {
    type Error = ExtensionPairingStateError;

    fn try_from(input: RefreshExtensionPairingGrantInput) -> Result<Self, Self::Error> {
        let RefreshExtensionPairingGrantInput {
            grant,
            imported,
            observed_at,
            select,
        } = input;
        GrantedPairingImport::try_from(CreateExtensionPairingStateInput {
            grant: grant.into(),
            imported,
            observed_at,
        })?
        .apply(select.into())
    }
}

#[derive(Debug, Clone, Copy, thiserror::Error)]
#[error("imported extension event-log evidence is inconsistent")]
pub struct ImportedExtensionEventLogError;
