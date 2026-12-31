//! Selection and current-installation evidence used while projecting a directory.
use super::vault_app_inventory::BrowserKeyringVaultAppInventory;
use super::{LocalAppProtection, NookKeyringSnapshot, NookSelectedVaultKeyringContextKind};
use crate::BrowserDeviceVaultAccessForKeyring;
use crate::NookError;
use crate::device_access::NookDeviceVaultAccess;
use nook_core::{AppId, Keyring, KeyringVaultAppGrant, KeyringVaultAppGrantKind, StoreId};

#[derive(Clone, Copy)]
pub(crate) enum VaultSnapshotScope<'a> {
    Directory,
    Selected(&'a StoreId),
}
pub(super) enum SnapshotVaultSelection {
    Directory,
    Selected(StoreId),
}
impl<'a> From<&'a SnapshotVaultSelection> for VaultSnapshotScope<'a> {
    fn from(selection: &'a SnapshotVaultSelection) -> Self {
        match selection {
            SnapshotVaultSelection::Directory => Self::Directory,
            SnapshotVaultSelection::Selected(store_id) => Self::Selected(store_id),
        }
    }
}
pub(crate) enum CurrentAppId {
    Unidentified,
    Identified(AppId),
}
impl From<&str> for CurrentAppId {
    fn from(value: &str) -> Self {
        match AppId::parse(value) {
            Ok(app_id) => Self::Identified(app_id),
            Err(_) => Self::Unidentified,
        }
    }
}

pub(super) struct DirectoryRowRequest<'a> {
    pub(super) record: &'a Keyring,
    pub(super) scope: VaultSnapshotScope<'a>,
    pub(super) current_app: &'a CurrentAppId,
    pub(super) local_protections: &'a [LocalAppProtection],
    pub(super) local_app_ids: &'a [AppId],
    pub(super) session_app_id: &'a str,
}

impl DirectoryRowRequest<'_> {
    pub(super) async fn resolve(self) -> Result<DirectoryRow, NookError> {
        let Self {
            record,
            scope,
            current_app,
            local_protections,
            local_app_ids,
            session_app_id,
        } = self;
        let mut snapshot =
            NookKeyringSnapshot::from_stored_record(record, current_app, local_protections)
                .await?
                .with_vault_app_inventory(BrowserKeyringVaultAppInventory {
                    keyring: record,
                    current_app,
                    local_protections,
                })
                .await?;
        snapshot.vaults = NookDeviceVaultAccess::device_vault_access_for_keyring(
            BrowserDeviceVaultAccessForKeyring {
                keyring: record,
                local_app_ids,
                session_app_id,
            },
        )
        .await?;
        Ok(ProjectedKeyring {
            record,
            scope,
            current_app,
            snapshot,
        }
        .into())
    }
}

struct ProjectedKeyring<'a> {
    record: &'a Keyring,
    scope: VaultSnapshotScope<'a>,
    current_app: &'a CurrentAppId,
    snapshot: NookKeyringSnapshot,
}

/// A grant qualifies its own row. Membership on another visible keyring
/// cannot make that other row the current browser's selected-vault keyring.
pub(super) struct DirectoryRow(RowAccess);

enum RowAccess {
    Visible(NookKeyringSnapshot),
    Granted(NookKeyringSnapshot),
}

impl From<ProjectedKeyring<'_>> for DirectoryRow {
    fn from(projected: ProjectedKeyring<'_>) -> Self {
        let ProjectedKeyring {
            record,
            scope,
            current_app,
            snapshot,
        } = projected;
        let VaultSnapshotScope::Selected(store_id) = scope else {
            return Self(RowAccess::Visible(snapshot));
        };
        let CurrentAppId::Identified(app_id) = current_app else {
            return Self(RowAccess::Visible(snapshot));
        };
        let grant = KeyringVaultAppGrant {
            keyring: record,
            store_id,
            app_id,
        };
        match grant.classify() {
            KeyringVaultAppGrantKind::Granted => Self(RowAccess::Granted(snapshot)),
            KeyringVaultAppGrantKind::NotGranted | KeyringVaultAppGrantKind::NotLinked => {
                Self(RowAccess::Visible(snapshot))
            }
        }
    }
}

impl<'a> From<&'a DirectoryRow> for &'a NookKeyringSnapshot {
    fn from(DirectoryRow(row): &'a DirectoryRow) -> Self {
        match row {
            RowAccess::Granted(snapshot) | RowAccess::Visible(snapshot) => snapshot,
        }
    }
}

pub(super) struct SelectedVaultContext<'a>(VaultContext<'a>);

enum VaultContext<'a> {
    Empty,
    LinkedWithoutCurrent,
    LinkedWithCurrent(&'a NookKeyringSnapshot),
}

impl<'a> From<&'a [DirectoryRow]> for SelectedVaultContext<'a> {
    fn from(rows: &'a [DirectoryRow]) -> Self {
        let [_, ..] = rows else {
            return Self(VaultContext::Empty);
        };
        for DirectoryRow(row) in rows {
            if let RowAccess::Granted(snapshot) = row {
                return Self(VaultContext::LinkedWithCurrent(snapshot));
            }
        }
        Self(VaultContext::LinkedWithoutCurrent)
    }
}

impl From<SelectedVaultContext<'_>> for NookSelectedVaultKeyringContextKind {
    fn from(SelectedVaultContext(context): SelectedVaultContext<'_>) -> Self {
        match context {
            VaultContext::Empty => Self::Empty,
            VaultContext::LinkedWithoutCurrent => Self::LinkedWithoutCurrent,
            VaultContext::LinkedWithCurrent(_) => Self::LinkedWithCurrent,
        }
    }
}

impl<'a> TryFrom<SelectedVaultContext<'a>> for &'a NookKeyringSnapshot {
    type Error = NookError;

    fn try_from(
        SelectedVaultContext(context): SelectedVaultContext<'a>,
    ) -> Result<Self, Self::Error> {
        match context {
            VaultContext::LinkedWithCurrent(snapshot) => Ok(snapshot),
            VaultContext::Empty | VaultContext::LinkedWithoutCurrent => Err(NookError::invariant(
                "No linked keyring grants this browser access to the selected vault",
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NookDatabase;
    use crate::keyring::NookKeyringLocalAccessKind;
    use nook_core::{AppKey, DeviceAccessProtectionKind, MemberLabelState};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn selected_vault_context_resolves_current_browser() -> anyhow::Result<()> {
        let personal_key = AppKey::generate()?;
        let store_id = nook_core::StoreId::generate()?;
        let mut personal =
            Keyring::create_with_app_key("Personal", &personal_key, MemberLabelState::Unnamed)?;
        let opened_keyring = personal
            .generate_vault_dek(store_id.clone())
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        personal = opened_keyring.keyring;
        let current = CurrentAppId::Identified(personal_key.app_id().clone());
        let project = |record: &Keyring| {
            DirectoryRow::from(ProjectedKeyring {
                record,
                scope: VaultSnapshotScope::Selected(&store_id),
                current_app: &current,
                snapshot: NookKeyringSnapshot::from_record(record, &current, &[]),
            })
        };
        let granted = [project(&personal)];
        assert_eq!(
            NookSelectedVaultKeyringContextKind::from(SelectedVaultContext::from(
                granted.as_slice()
            )),
            NookSelectedVaultKeyringContextKind::LinkedWithCurrent
        );
        let context = SelectedVaultContext::from(granted.as_slice());
        assert_eq!(
            <&NookKeyringSnapshot>::try_from(context)?.label(),
            "Personal"
        );

        let vault = personal
            .vault_deks
            .iter_mut()
            .find(|vault| vault.store_id == store_id)
            .ok_or_else(|| anyhow::anyhow!("selected vault DEK is missing"))?;
        vault
            .secrets_envelopes
            .retain(|envelope| envelope.app_id != *personal_key.app_id());
        vault
            .members_envelopes
            .retain(|envelope| envelope.app_id != *personal_key.app_id());
        let revoked = [project(&personal)];
        let [row] = &revoked;
        assert_eq!(
            <&NookKeyringSnapshot>::from(row).local_access(),
            NookKeyringLocalAccessKind::CurrentBrowser
        );
        let context = SelectedVaultContext::from(revoked.as_slice());
        assert_eq!(
            NookSelectedVaultKeyringContextKind::from(context),
            NookSelectedVaultKeyringContextKind::LinkedWithoutCurrent
        );
        assert!(
            <&NookKeyringSnapshot>::try_from(SelectedVaultContext::from(revoked.as_slice()))
                .is_err()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn selected_vault_context_keeps_other_browser_keyring_without_current() -> anyhow::Result<()> {
        let work_key = AppKey::generate()?;
        let travel_key = AppKey::generate()?;
        let work = Keyring::create_with_app_key("Work", &work_key, MemberLabelState::Unnamed)?;
        let travel =
            Keyring::create_with_app_key("Travel", &travel_key, MemberLabelState::Unnamed)?;
        let local_protections = [LocalAppProtection {
            app_id: work_key.app_id().clone(),
            protection: DeviceAccessProtectionKind::PasskeyAntiHacker,
        }];

        let current = CurrentAppId::Unidentified;
        let rows = [&work, &travel].map(|record| {
            DirectoryRow::from(ProjectedKeyring {
                record,
                scope: VaultSnapshotScope::Directory,
                current_app: &current,
                snapshot: NookKeyringSnapshot::from_record(record, &current, &local_protections),
            })
        });
        let [work, travel] = &rows;
        assert_eq!(
            <&NookKeyringSnapshot>::from(work).local_access(),
            NookKeyringLocalAccessKind::ThisBrowser
        );
        assert_eq!(
            <&NookKeyringSnapshot>::from(travel).local_access(),
            NookKeyringLocalAccessKind::OtherInstallation
        );
        assert_eq!(
            NookSelectedVaultKeyringContextKind::from(SelectedVaultContext::from(rows.as_slice())),
            NookSelectedVaultKeyringContextKind::LinkedWithoutCurrent
        );
        assert!(
            <&NookKeyringSnapshot>::try_from(SelectedVaultContext::from(rows.as_slice())).is_err()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn selected_vault_context_classifies_empty_projection() {
        let rows: &[DirectoryRow] = &[];
        assert_eq!(
            NookSelectedVaultKeyringContextKind::from(SelectedVaultContext::from(rows)),
            NookSelectedVaultKeyringContextKind::Empty
        );
    }
}
