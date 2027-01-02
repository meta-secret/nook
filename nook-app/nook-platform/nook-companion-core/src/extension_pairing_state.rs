#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

//! Typed extension pairing records shared by browser storage and policy.

mod approval_timestamp;
mod authority;
mod default_vault;
mod imported_event_log;
mod joined_keyring;
mod value_types;

pub use approval_timestamp::*;
pub use authority::*;
pub use default_vault::*;
pub use imported_event_log::*;
pub use joined_keyring::*;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
pub use value_types::*;

use crate::{ExtensionEventCount, ExtensionSyncProviderCount};
use nook_auth2::JsonInputError;
use serde::{Deserialize, Serialize};
use std::num::ParseIntError;
use tsify::Tsify;

pub const EXTENSION_SETUP_KEY: &str = "nook:extension-setup";
pub const EXTENSION_GRANT_KEY_PREFIX: &str = "nook:extension-pairing-grant:";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum ExtensionReadySetupStatus {
    Ready,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct StoredExtensionPairingGrant {
    pub vault_type: ExtensionPairingVaultType,
    pub device_id: String,
    pub device_public_key: String,
    pub device_signing_public_key: String,
    pub device_label: String,
    pub vault_store_id: StoreId,
    pub vault_name: String,
    /// The name of the keyring that owns this vault.
    #[serde(rename = "identityLabel")]
    pub keyring_label: String,
    pub approved_at: ExtensionPairingApprovalEpochMilliseconds,
    pub scopes: Vec<ExtensionConnectScope>,
    pub sync_provider_count: ExtensionSyncProviderCount,
    pub event_count: ExtensionEventCount,
    pub event_log_heads: Vec<String>,
    pub last_local_sync_at: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPairingGrantApproval {
    pub vault_type: ExtensionPairingVaultType,
    pub device_id: String,
    pub device_public_key: String,
    pub device_signing_public_key: String,
    pub device_label: String,
    pub vault_store_id: StoreId,
    pub vault_name: String,
    /// The name of the keyring that owns this vault.
    pub keyring_label: String,
    pub approved_at: ExtensionPairingApprovalEpochMilliseconds,
    pub scopes: Vec<ExtensionConnectScope>,
    pub sync_provider_count: ExtensionSyncProviderCount,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct CreateExtensionPairingStateInput {
    pub grant: ExtensionPairingGrantApproval,
    pub imported: ImportedExtensionEventLog,
    pub observed_at: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct RefreshExtensionPairingGrantInput {
    pub grant: StoredExtensionPairingGrant,
    pub imported: ImportedExtensionEventLog,
    pub observed_at: String,
    // Existing browser wire field; convert at admission until its boundary migration.
    pub select: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPairingGrantRemovalInput {
    pub state: ExtensionPairingState,
    pub removed_vault_store_id: StoreId,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionReadySetup {
    pub status: ExtensionReadySetupStatus,
    pub device_label: String,
    pub paired_vaults: Vec<String>,
    pub selected_vault_store_id: StoreId,
    pub selected_vault_name: String,
    pub sync_provider_count: ExtensionSyncProviderCount,
    pub event_count: ExtensionEventCount,
    pub event_log_heads: Vec<String>,
    pub last_local_sync_at: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(untagged)]
pub enum ExtensionPairingRecord {
    Grant(StoredExtensionPairingGrant),
    Setup(ExtensionReadySetup),
    Keyring(StoredExtensionKeyring),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPairingEntry {
    pub key: String,
    pub record: ExtensionPairingRecord,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPairingState {
    pub entries: Vec<ExtensionPairingEntry>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SelectedExtensionPairingGrant {
    NotSelected,
    Selected {
        grant: Box<StoredExtensionPairingGrant>,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ExtensionSetupAfterRemoval {
    NoPairedVault,
    Ready { setup: ExtensionReadySetup },
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExtensionPairingStateError {
    #[error("extension pairing record used an unsupported storage key")]
    UnsupportedKey,
    #[error("extension pairing grant is incomplete or inconsistent")]
    InvalidGrant,
    #[error("extension pairing grant is incomplete or inconsistent")]
    #[non_exhaustive]
    GrantStoreId(#[source] nook_auth2::ValidationError),
    #[error("extension pairing grant is incomplete or inconsistent")]
    ApprovalTime(#[from] ParseIntError),
    #[error("extension pairing grant is incomplete or inconsistent")]
    ImportedLog(#[from] ImportedExtensionEventLogError),
    #[error("extension pairing setup is incomplete or inconsistent")]
    InvalidSetup,
    #[error("joined keyring record is incomplete or inconsistent")]
    InvalidKeyring,
    #[error("imported event log does not match the approved vault")]
    ImportedVaultMismatch,
    #[error("imported event log does not grant this extension access")]
    ImportedAccessDenied,
    #[error("the extension is not paired with that vault")]
    VaultNotPaired,
}

impl ExtensionPairingRecord {
    pub fn validate_for_key(&self, key: &str) -> Result<(), ExtensionPairingStateError> {
        match self {
            Self::Grant(grant) => {
                let Some(vault_store_id) = key.strip_prefix(EXTENSION_GRANT_KEY_PREFIX) else {
                    return Err(ExtensionPairingStateError::UnsupportedKey);
                };
                let requested = StoreId::try_from(vault_store_id.to_owned())
                    .map_err(ExtensionPairingStateError::GrantStoreId)?;
                grant.validate_for_store(&requested)?;
            }
            Self::Setup(setup) => {
                if key != EXTENSION_SETUP_KEY
                    || setup.device_label.trim().is_empty()
                    || setup.paired_vaults.is_empty()
                    || setup
                        .paired_vaults
                        .iter()
                        .any(|vault| vault.trim().is_empty())
                    || setup.selected_vault_name.trim().is_empty()
                    || setup.event_count.is_zero()
                    || setup.event_log_heads.is_empty()
                    || setup
                        .event_log_heads
                        .iter()
                        .any(|head| head.trim().is_empty())
                    || setup.last_local_sync_at.trim().is_empty()
                {
                    return Err(ExtensionPairingStateError::InvalidSetup);
                }
            }
            Self::Keyring(keyring) => keyring.validate_for_key(key)?,
        }
        Ok(())
    }
}

impl ExtensionPairingState {
    pub fn validate(&self) -> Result<(), ExtensionPairingStateError> {
        let mut keys = HashSet::with_capacity(self.entries.len());
        for entry in &self.entries {
            if !keys.insert(entry.key.as_str()) {
                return Err(ExtensionPairingStateError::UnsupportedKey);
            }
            entry.record.validate_for_key(&entry.key)?;
        }
        Ok(())
    }
}

impl From<HashMap<String, ExtensionPairingRecord>> for ExtensionPairingState {
    fn from(entries: HashMap<String, ExtensionPairingRecord>) -> Self {
        Self {
            entries: entries
                .into_iter()
                .map(|(key, record)| ExtensionPairingEntry { key, record })
                .collect(),
        }
    }
}

/// A storage snapshot checked for key uniqueness and record consistency.
/// It grants no permission to access a vault or reveal a credential.
#[derive(Debug)]
pub struct PairingDirectory<'a> {
    setup: PairingSetupObservation<'a>,
    grants: Vec<&'a StoredExtensionPairingGrant>,
    keyrings: Vec<&'a StoredExtensionKeyring>,
}

impl<'a> TryFrom<&'a ExtensionPairingState> for PairingDirectory<'a> {
    type Error = ExtensionPairingStateError;

    fn try_from(state: &'a ExtensionPairingState) -> Result<Self, Self::Error> {
        state.validate()?;
        let mut setup = PairingSetupObservation::NotConfigured;
        let mut grants = Vec::new();
        let mut keyrings = Vec::new();
        for entry in &state.entries {
            match &entry.record {
                ExtensionPairingRecord::Setup(record) => {
                    setup = PairingSetupObservation::Ready(record);
                }
                ExtensionPairingRecord::Grant(grant) => grants.push(grant),
                ExtensionPairingRecord::Keyring(keyring) => keyrings.push(keyring),
            }
        }
        grants.sort_by_key(|grant| GrantPriority {
            selection: setup.priority(&grant.vault_store_id),
            approval: Reverse(grant.approved_at),
        });
        keyrings.sort_by_key(|keyring| Reverse(keyring.approved_at));
        Ok(Self {
            setup,
            grants,
            keyrings,
        })
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct GrantPriority {
    selection: SelectionPriority,
    approval: Reverse<ExtensionPairingApprovalEpochMilliseconds>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SelectionPriority {
    Default,
    Other,
}

impl PairingSetupObservation<'_> {
    fn priority(&self, store_id: &StoreId) -> SelectionPriority {
        match self {
            Self::Ready(setup) if &setup.selected_vault_store_id == store_id => {
                SelectionPriority::Default
            }
            Self::Ready(_) | Self::NotConfigured => SelectionPriority::Other,
        }
    }
}

impl PairingDirectory<'_> {
    #[must_use]
    pub fn ordered_grants(&self) -> &[&StoredExtensionPairingGrant] {
        &self.grants
    }

    #[must_use]
    pub fn selected_grant(&self) -> SelectedExtensionPairingGrant {
        match self.setup {
            PairingSetupObservation::NotConfigured => SelectedExtensionPairingGrant::NotSelected,
            PairingSetupObservation::Ready(setup) => {
                self.grant(&setup.selected_vault_store_id).into()
            }
        }
    }

    #[must_use]
    pub fn first_grant(&self) -> SelectedExtensionPairingGrant {
        match self.grants.first() {
            Some(grant) => SelectedExtensionPairingGrant::Selected {
                grant: Box::new((*grant).clone()),
            },
            None => SelectedExtensionPairingGrant::NotSelected,
        }
    }

    #[must_use]
    pub fn setup_after_removal(&self, removed: &StoreId) -> ExtensionSetupAfterRemoval {
        match self.setup {
            PairingSetupObservation::Ready(setup) if &setup.selected_vault_store_id != removed => {
                return ExtensionSetupAfterRemoval::Ready {
                    setup: setup.clone(),
                };
            }
            PairingSetupObservation::Ready(_) | PairingSetupObservation::NotConfigured => {}
        }
        match self
            .grants
            .iter()
            .copied()
            .find(|grant| &grant.vault_store_id != removed)
        {
            Some(grant) => ExtensionSetupAfterRemoval::Ready {
                setup: ExtensionReadySetup::from(grant),
            },
            None => ExtensionSetupAfterRemoval::NoPairedVault,
        }
    }

    fn grant(&self, vault_store_id: &StoreId) -> PairingGrantObservation<'_> {
        match self
            .grants
            .iter()
            .copied()
            .find(|grant| &grant.vault_store_id == vault_store_id)
        {
            Some(grant) => PairingGrantObservation::Stored(grant),
            None => PairingGrantObservation::NotStored,
        }
    }
}

impl From<PairingGrantObservation<'_>> for SelectedExtensionPairingGrant {
    fn from(observation: PairingGrantObservation<'_>) -> Self {
        match observation {
            PairingGrantObservation::NotStored => Self::NotSelected,
            PairingGrantObservation::Stored(grant) => Self::Selected {
                grant: Box::new(grant.clone()),
            },
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PairingSetupObservation<'a> {
    NotConfigured,
    Ready(&'a ExtensionReadySetup),
}
#[derive(Debug, PartialEq, Eq)]
enum PairingGrantObservation<'a> {
    NotStored,
    Stored(&'a StoredExtensionPairingGrant),
}

#[derive(Clone, Copy)]
enum PairingSelection {
    Select,
    KeepCurrent,
}

impl StoredExtensionPairingGrant {
    fn validate_for_store(&self, requested: &StoreId) -> Result<(), ExtensionPairingStateError> {
        if &self.vault_store_id != requested {
            return Err(ExtensionPairingStateError::InvalidGrant);
        }
        self.validate_metadata()
    }

    fn validate_metadata(&self) -> Result<(), ExtensionPairingStateError> {
        if self.device_id.trim().is_empty()
            || self.device_public_key.trim().is_empty()
            || self.device_signing_public_key.trim().is_empty()
            || self.device_label.trim().is_empty()
            || self.vault_name.trim().is_empty()
            || self.keyring_label.trim().is_empty()
            || self.scopes.is_empty()
            || self.event_count.is_zero()
            || self.event_log_heads.is_empty()
            || self
                .event_log_heads
                .iter()
                .any(|head| head.trim().is_empty())
            || self.last_local_sync_at.trim().is_empty()
        {
            return Err(ExtensionPairingStateError::InvalidGrant);
        }
        Ok(())
    }

    #[must_use]
    pub fn storage_key_for(vault_store_id: &StoreId) -> String {
        format!("{EXTENSION_GRANT_KEY_PREFIX}{vault_store_id}")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PairingRecordDecodeError {
    #[error("extension pairing grant is incomplete or inconsistent")]
    Grant(#[source] JsonInputError),
    #[error("extension pairing setup is incomplete or inconsistent")]
    Setup(#[source] JsonInputError),
    #[error("{0}")]
    State(#[from] ExtensionPairingStateError),
}

impl TryFrom<&str> for StoredExtensionPairingGrant {
    type Error = PairingRecordDecodeError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let grant = serde_json::from_str::<Self>(value)
            .map_err(|error| PairingRecordDecodeError::Grant(error.into()))?;
        grant.validate_metadata()?;
        Ok(grant)
    }
}

impl From<&StoredExtensionPairingGrant> for ExtensionReadySetup {
    fn from(grant: &StoredExtensionPairingGrant) -> Self {
        ExtensionReadySetup {
            status: ExtensionReadySetupStatus::Ready,
            device_label: grant.device_label.clone(),
            paired_vaults: vec![grant.vault_name.clone()],
            selected_vault_store_id: grant.vault_store_id.clone(),
            selected_vault_name: grant.vault_name.clone(),
            sync_provider_count: grant.sync_provider_count,
            event_count: grant.event_count,
            event_log_heads: grant.event_log_heads.clone(),
            last_local_sync_at: grant.last_local_sync_at.clone(),
        }
    }
}

impl TryFrom<&str> for ExtensionReadySetup {
    type Error = PairingRecordDecodeError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let setup = serde_json::from_str::<Self>(value)
            .map_err(|error| PairingRecordDecodeError::Setup(error.into()))?;
        ExtensionPairingRecord::Setup(setup.clone()).validate_for_key(EXTENSION_SETUP_KEY)?;
        Ok(setup)
    }
}

// Fixed browser booleans are admitted into distinct selection/access evidence.
impl From<bool> for PairingSelection {
    fn from(select: bool) -> Self {
        if select {
            Self::Select
        } else {
            Self::KeepCurrent
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_auth2::{JsonFailure, ValidationError};

    #[test]
    fn granted_event_log_evidence_rejects_each_inconsistent_shape() {
        for (event_count, heads) in [
            (0, vec!["event-4".to_owned()]),
            (4, Vec::new()),
            (0, Vec::new()),
        ] {
            let evidence = ImportedExtensionEventLog {
                event_count: event_count.into(),
                heads,
                ..Fixture::refresh_input(PairingSelection::Select).imported
            };
            assert!(matches!(
                evidence.clone().admit(),
                Err(ImportedExtensionEventLogError)
            ));
            assert_eq!(
                ExtensionPairingState::try_from(RefreshExtensionPairingGrantInput {
                    imported: evidence,
                    ..Fixture::refresh_input(PairingSelection::Select)
                }),
                Err(ExtensionPairingStateError::ImportedLog(
                    ImportedExtensionEventLogError
                ))
            );
        }
    }

    #[test]
    fn denied_event_log_evidence_admission_preserves_every_shape() -> anyhow::Result<()> {
        for event_count in [0, 4] {
            for heads in [Vec::new(), vec!["event-4".to_owned()]] {
                let evidence = ImportedExtensionEventLog {
                    event_count: event_count.into(),
                    heads,
                    access_granted: false,
                    ..Fixture::refresh_input(PairingSelection::Select).imported
                };
                assert_eq!(evidence.clone().admit()?, evidence);
                assert_eq!(
                    ExtensionPairingState::try_from(RefreshExtensionPairingGrantInput {
                        imported: evidence,
                        ..Fixture::refresh_input(PairingSelection::Select)
                    }),
                    Err(ExtensionPairingStateError::ImportedAccessDenied)
                );
            }
        }
        Ok(())
    }

    #[test]
    fn pairing_storage_omits_credentials_supplied_with_a_grant() -> anyhow::Result<()> {
        let grant = Fixture::grant();
        let key = StoredExtensionPairingGrant::storage_key_for(&grant.vault_store_id);
        let expected = HashMap::from([(key.clone(), ExtensionPairingRecord::Grant(grant))]);
        let mut input = serde_json::to_value(&expected)?;
        let fields = input
            .get_mut(&key)
            .and_then(serde_json::Value::as_object_mut)
            .ok_or_else(|| anyhow::anyhow!("expected a pairing grant"))?;
        for name in [
            "devicePrivateKey",
            "deviceSigningSeed",
            "prfOutput",
            "password",
            "backupCodes",
            "accessToken",
        ] {
            fields.insert(name.to_owned(), "synthetic-secret".into());
        }

        let entries: HashMap<String, ExtensionPairingRecord> = serde_json::from_value(input)?;
        let state = ExtensionPairingState::from(entries);
        state.validate()?;
        assert_eq!(
            serde_json::to_value(&state)?,
            serde_json::to_value(ExtensionPairingState::from(expected))?
        );
        Ok(())
    }

    #[test]
    fn grant_record_keeps_only_the_store_validation_error() -> anyhow::Result<()> {
        use std::error::Error;
        let record = ExtensionPairingRecord::Grant(Fixture::grant());
        let key = format!("{EXTENSION_GRANT_KEY_PREFIX}private-marker");
        let Err(rejection) = record.validate_for_key(&key) else {
            anyhow::bail!("invalid store key accepted");
        };
        assert!(matches!(
            rejection
                .source()
                .and_then(|error| error.downcast_ref::<ValidationError>()),
            Some(ValidationError::StoreIdInvalid)
        ));
        assert!(!format!("{rejection} {rejection:?}").contains("private-marker"));
        Ok(())
    }

    #[test]
    fn rejects_grant_under_an_unrelated_key() {
        let record = ExtensionPairingRecord::Grant(Fixture::grant());
        assert_eq!(
            record.validate_for_key("other"),
            Err(ExtensionPairingStateError::UnsupportedKey)
        );
    }

    #[test]
    fn rust_creates_and_selects_pairing_state_from_browser_observations() -> anyhow::Result<()> {
        let input = CreateExtensionPairingStateInput {
            grant: ExtensionPairingGrantApproval {
                vault_type: ExtensionPairingVaultType::Simple,
                device_id: "device-test".to_owned(),
                device_public_key: "age1test".to_owned(),
                device_signing_public_key: "signing-test".to_owned(),
                device_label: "Nook Extension".to_owned(),
                vault_store_id: Fixture::store(),
                vault_name: "Personal".to_owned(),
                keyring_label: "Personal keyring".to_owned(),
                approved_at: Fixture::approved_at("1753401600000")?,
                scopes: vec![ExtensionConnectScope::PasswordFilling],
                sync_provider_count: 1.into(),
            },
            imported: ImportedExtensionEventLog {
                vault_store_id: Fixture::store(),
                event_count: 2.into(),
                heads: vec!["event-2".to_owned()],
                access_granted: true,
            },
            observed_at: "2026-07-25T00:00:01.000Z".to_owned(),
        };

        let approval = serde_json::to_value(&input.grant)?;
        assert_eq!(
            approval
                .get("keyringLabel")
                .and_then(serde_json::Value::as_str),
            Some(input.grant.keyring_label.as_str())
        );
        assert!(approval.get("identityLabel").is_none());
        let state = ExtensionPairingState::try_from(input)?;
        state.validate()?;
        let state = PairingDirectory::try_from(&state)?;
        assert_eq!(state.selected_grant(), state.first_grant());
        assert_eq!(state.ordered_grants().len(), 1);
        Ok(())
    }

    #[test]
    fn rust_rejects_a_pairing_import_for_another_vault() -> anyhow::Result<()> {
        let input = CreateExtensionPairingStateInput {
            grant: ExtensionPairingGrantApproval {
                vault_type: ExtensionPairingVaultType::Simple,
                device_id: "device-test".to_owned(),
                device_public_key: "age1test".to_owned(),
                device_signing_public_key: "signing-test".to_owned(),
                device_label: "Nook Extension".to_owned(),
                vault_store_id: Fixture::store(),
                vault_name: "Personal".to_owned(),
                keyring_label: "Personal keyring".to_owned(),
                approved_at: Fixture::approved_at("1753401600000")?,
                scopes: vec![ExtensionConnectScope::PasswordFilling],
                sync_provider_count: 1.into(),
            },
            imported: ImportedExtensionEventLog {
                vault_store_id: Fixture::other_store()?,
                event_count: 2.into(),
                heads: vec!["event-2".to_owned()],
                access_granted: true,
            },
            observed_at: "2026-07-25T00:00:01.000Z".to_owned(),
        };

        for imported in [
            input.imported.clone(),
            ImportedExtensionEventLog {
                access_granted: false,
                ..input.imported.clone()
            },
            ImportedExtensionEventLog {
                heads: Vec::new(),
                ..input.imported.clone()
            },
        ] {
            assert_eq!(
                ExtensionPairingState::try_from(CreateExtensionPairingStateInput {
                    imported,
                    ..input.clone()
                }),
                Err(ExtensionPairingStateError::ImportedVaultMismatch)
            );
        }
        Ok(())
    }

    #[test]
    fn selected_pairing_grant_refresh_rebuilds_grant_and_setup_metadata() -> anyhow::Result<()> {
        let mut input = Fixture::refresh_input(PairingSelection::Select);
        input.grant.keyring_label = "Work".to_owned();
        let refresh = ExtensionPairingState::try_from(input)?;
        let state = PairingDirectory::try_from(&refresh)?;
        let SelectedExtensionPairingGrant::Selected { grant: refreshed } = state.selected_grant()
        else {
            anyhow::bail!("selected refresh must include setup state");
        };

        assert_eq!(refreshed.keyring_label, "Work");
        assert_eq!(refreshed.event_count, ExtensionEventCount::from(4));
        assert_eq!(refreshed.event_log_heads, vec!["event-4"]);
        assert_eq!(refreshed.last_local_sync_at, "2026-07-25T00:00:04.000Z");
        assert_eq!(
            state.first_grant(),
            SelectedExtensionPairingGrant::Selected { grant: refreshed }
        );
        Ok(())
    }

    #[test]
    fn non_selected_pairing_grant_refresh_updates_only_the_grant() -> anyhow::Result<()> {
        let state =
            ExtensionPairingState::try_from(Fixture::refresh_input(PairingSelection::KeepCurrent))?;
        assert_eq!(state.entries.len(), 1);
        let state = PairingDirectory::try_from(&state)?;
        let SelectedExtensionPairingGrant::Selected { grant: refreshed } = state.first_grant()
        else {
            anyhow::bail!("refresh must include the updated grant");
        };

        assert_eq!(refreshed.event_count, ExtensionEventCount::from(4));
        assert_eq!(refreshed.event_log_heads, vec!["event-4"]);
        assert_eq!(refreshed.last_local_sync_at, "2026-07-25T00:00:04.000Z");
        assert_eq!(
            state.selected_grant(),
            SelectedExtensionPairingGrant::NotSelected
        );

        Ok(())
    }

    #[test]
    fn removal_preserves_setup_when_a_non_selected_vault_is_removed() -> anyhow::Result<()> {
        let selected = Fixture::grant();
        let mut removed = Fixture::grant();
        removed.vault_store_id = Fixture::other_store()?;
        removed.vault_name = "Removed".to_owned();
        removed.approved_at = Fixture::approved_at("1753488000000")?;
        let expected = ExtensionReadySetup::from(&selected);
        let state = ExtensionPairingState {
            entries: vec![
                ExtensionPairingEntry {
                    key: EXTENSION_SETUP_KEY.to_owned(),
                    record: ExtensionPairingRecord::Setup(expected.clone()),
                },
                ExtensionPairingEntry {
                    key: StoredExtensionPairingGrant::storage_key_for(&selected.vault_store_id),
                    record: ExtensionPairingRecord::Grant(selected),
                },
                ExtensionPairingEntry {
                    key: StoredExtensionPairingGrant::storage_key_for(&removed.vault_store_id),
                    record: ExtensionPairingRecord::Grant(removed),
                },
            ],
        };

        assert_eq!(
            PairingDirectory::try_from(&state)?.setup_after_removal(&Fixture::other_store()?),
            ExtensionSetupAfterRemoval::Ready { setup: expected }
        );
        Ok(())
    }

    #[test]
    fn removal_selects_the_newest_remaining_grant_when_selected_vault_is_removed()
    -> anyhow::Result<()> {
        let selected = Fixture::grant();
        let mut older = Fixture::grant();
        older.vault_store_id = Fixture::other_store()?;
        older.vault_name = "Older".to_owned();
        older.approved_at = Fixture::approved_at("1753228800000")?;
        let mut newer = Fixture::grant();
        newer.vault_store_id = Fixture::newer_store()?;
        newer.vault_name = "Newer".to_owned();
        newer.approved_at = Fixture::approved_at("1753574400000")?;
        let state = ExtensionPairingState {
            entries: vec![
                ExtensionPairingEntry {
                    key: EXTENSION_SETUP_KEY.to_owned(),
                    record: ExtensionPairingRecord::Setup(ExtensionReadySetup::from(&selected)),
                },
                ExtensionPairingEntry {
                    key: StoredExtensionPairingGrant::storage_key_for(&selected.vault_store_id),
                    record: ExtensionPairingRecord::Grant(selected),
                },
                ExtensionPairingEntry {
                    key: StoredExtensionPairingGrant::storage_key_for(&older.vault_store_id),
                    record: ExtensionPairingRecord::Grant(older),
                },
                ExtensionPairingEntry {
                    key: StoredExtensionPairingGrant::storage_key_for(&newer.vault_store_id),
                    record: ExtensionPairingRecord::Grant(newer.clone()),
                },
            ],
        };

        assert_eq!(
            PairingDirectory::try_from(&state)?.setup_after_removal(&Fixture::store()),
            ExtensionSetupAfterRemoval::Ready {
                setup: ExtensionReadySetup::from(&newer)
            }
        );
        Ok(())
    }

    #[test]
    fn grants_and_approvals_require_a_keyring_label() -> anyhow::Result<()> {
        let mut stored = serde_json::to_value(Fixture::grant())?;
        let fields = stored
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("expected a pairing grant"))?;
        assert!(fields.remove("identityLabel").is_some());
        assert!(!fields.contains_key("keyringLabel"));
        assert!(serde_json::from_value::<ExtensionPairingGrantApproval>(stored.clone()).is_err());
        assert!(StoredExtensionPairingGrant::try_from(stored.to_string().as_str()).is_err());

        let mut input = Fixture::refresh_input(PairingSelection::Select);
        input.grant.keyring_label = " ".to_owned();
        assert!(
            StoredExtensionPairingGrant::try_from(serde_json::to_string(&input.grant)?.as_str())
                .is_err()
        );
        assert_eq!(
            ExtensionPairingState::try_from(input),
            Err(ExtensionPairingStateError::InvalidGrant)
        );
        Ok(())
    }

    #[test]
    fn removal_reports_no_setup_when_the_final_grant_is_removed() -> anyhow::Result<()> {
        let state =
            ExtensionPairingState::try_from(Fixture::refresh_input(PairingSelection::Select))?;
        assert_eq!(
            PairingDirectory::try_from(&state)?.setup_after_removal(&Fixture::store()),
            ExtensionSetupAfterRemoval::NoPairedVault
        );
        Ok(())
    }

    #[test]
    fn grant_json_validation_reports_invalid_input() -> anyhow::Result<()> {
        let mut grant = Fixture::grant();
        StoredExtensionPairingGrant::try_from(serde_json::to_string(&grant)?.as_str())?;
        for malformed in ["{", "{}"] {
            assert!(matches!(
                StoredExtensionPairingGrant::try_from(malformed),
                Err(PairingRecordDecodeError::Grant(_))
            ));
        }
        grant.device_id = "  ".to_owned();
        assert!(matches!(
            StoredExtensionPairingGrant::try_from(serde_json::to_string(&grant)?.as_str()),
            Err(PairingRecordDecodeError::State(
                ExtensionPairingStateError::InvalidGrant
            ))
        ));
        Ok(())
    }

    #[test]
    fn approval_time_is_stored_only_as_unix_milliseconds() -> anyhow::Result<()> {
        let mut expected = Fixture::grant();
        expected.approved_at = Fixture::approved_at("1784937600000")?;
        let canonical_json = serde_json::to_string(&expected)?;
        assert_eq!(
            StoredExtensionPairingGrant::try_from(canonical_json.as_str())?,
            expected
        );

        let iso_json = canonical_json.replace(
            r#""approvedAt":1784937600000"#,
            r#""approvedAt":"2026-07-25T00:00:00.000Z""#,
        );
        assert_ne!(iso_json, canonical_json);
        assert!(matches!(
            StoredExtensionPairingGrant::try_from(iso_json.as_str()),
            Err(PairingRecordDecodeError::Grant(JsonInputError::Rejected(
                JsonFailure::Data
            )))
        ));
        Ok(())
    }

    #[test]
    fn setup_json_validation_reports_invalid_input() -> anyhow::Result<()> {
        let mut setup = ExtensionReadySetup::from(&Fixture::grant());
        assert_eq!(
            ExtensionReadySetup::try_from(serde_json::to_string(&setup)?.as_str())?,
            setup
        );
        for malformed in ["{", "{}"] {
            assert!(matches!(
                ExtensionReadySetup::try_from(malformed),
                Err(PairingRecordDecodeError::Setup(_))
            ));
        }
        setup.event_count = 0.into();
        assert!(matches!(
            ExtensionReadySetup::try_from(serde_json::to_string(&setup)?.as_str()),
            Err(PairingRecordDecodeError::State(
                ExtensionPairingStateError::InvalidSetup
            ))
        ));
        Ok(())
    }

    pub(super) struct Fixture;

    impl Fixture {
        pub(super) fn store() -> StoreId {
            StoreId::before_genesis_placeholder()
        }

        pub(super) fn other_store() -> nook_auth2::ValidationResult<StoreId> {
            StoreId::parse("store_lmnopqrstuv")
        }

        pub(super) fn newer_store() -> nook_auth2::ValidationResult<StoreId> {
            StoreId::parse("store_uvwxyzABCDE")
        }

        pub(super) fn approved_at(
            value: &str,
        ) -> anyhow::Result<ExtensionPairingApprovalEpochMilliseconds> {
            Ok(serde_json::from_str(value)?)
        }

        pub(super) fn grant() -> StoredExtensionPairingGrant {
            StoredExtensionPairingGrant {
                vault_type: ExtensionPairingVaultType::Simple,
                device_id: "device-test".to_owned(),
                device_public_key: "age1test".to_owned(),
                device_signing_public_key: "signing-test".to_owned(),
                device_label: "Nook Extension".to_owned(),
                vault_store_id: Self::store(),
                vault_name: "Personal".to_owned(),
                keyring_label: "Personal keyring".to_owned(),
                approved_at: ExtensionPairingApprovalEpochMilliseconds::MINIMUM,
                scopes: vec![ExtensionConnectScope::PasswordFilling],
                sync_provider_count: 1.into(),
                event_count: 2.into(),
                event_log_heads: vec!["event-2".to_owned()],
                last_local_sync_at: "2026-07-25T00:00:01.000Z".to_owned(),
            }
        }

        pub(super) fn refresh_input(
            selection: PairingSelection,
        ) -> RefreshExtensionPairingGrantInput {
            let mut existing = Self::grant();
            existing.event_count = 2.into();
            existing.event_log_heads = vec!["event-2".to_owned()];
            existing.last_local_sync_at = "2026-07-25T00:00:01.000Z".to_owned();
            RefreshExtensionPairingGrantInput {
                grant: existing,
                imported: ImportedExtensionEventLog {
                    vault_store_id: Self::store(),
                    event_count: 4.into(),
                    heads: vec!["event-4".to_owned()],
                    access_granted: true,
                },
                observed_at: "2026-07-25T00:00:04.000Z".to_owned(),
                select: matches!(selection, PairingSelection::Select),
            }
        }
    }
}
