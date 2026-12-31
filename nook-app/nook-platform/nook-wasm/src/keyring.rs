#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Typed WASM surface for the local keyring directory.

use crate::BrowserDeviceAccessSnapshotForSessionWithProtected;
use crate::BrowserDeviceVaultAccessForKeyring;
use crate::NookDatabase;
use crate::storage::keyring::KeyringDirectoryWrite;
use crate::storage::keyring::{ProtectedKeyringLookup, SelectedKeyring};
use crate::{
    NookError,
    device_access::{NookDeviceAccessSnapshot, NookDeviceVaultAccess},
};
use nook_auth2::{JoinReservations, LocalKeyringState};
use nook_core::{
    DeviceAccessProtectionKind, KeyringId, KeyringSelection, KeyringVaultAppGrant,
    KeyringVaultAppGrantKind, KeyringVaultLinks, KeyringVaultLinksRequest,
};
use nook_core::{LocalKeyringLog, MemberLabelState};
use wasm_bindgen::prelude::wasm_bindgen;

mod keyring_directory_projection;
mod snapshot_scope;
mod vault_app_inventory;
use snapshot_scope::{CurrentAppId, SnapshotVaultSelection, VaultSnapshotScope};
use vault_app_inventory::BrowserKeyringVaultAppInventory;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookKeyringSetupState {
    Provisional,
    Established,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookKeyringSnapshotKind {
    Missing,
    Present,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookKeyringMemberLabelKind {
    Unknown,
    Known,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookKeyringLocalAccessKind {
    CurrentBrowser,
    ThisBrowser,
    OtherInstallation,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookSelectedVaultKeyringContextKind {
    Empty,
    LinkedWithoutCurrent,
    LinkedWithCurrent,
}

struct LocalAppProtection {
    app_id: nook_core::AppId,
    protection: nook_core::DeviceAccessProtectionKind,
}

impl LocalAppProtection {
    fn local_app_protections(key_store: &nook_core::LocalKeyStore) -> Vec<LocalAppProtection> {
        key_store
            .entries()
            .iter()
            .map(|entry| LocalAppProtection {
                app_id: entry.app_id().clone(),
                protection: nook_core::DeviceAccessProtectionKind::classify(
                    &entry.wrapped_app_key(),
                ),
            })
            .collect()
    }
}

/// Named values required by `NookKeyringDirectorySnapshot::keyring_directory_snapshot_for_session`.
pub(crate) struct BrowserKeyringDirectorySnapshotForSession<'a> {
    pub(crate) session_app_id: &'a str,
    pub(crate) session_unlocked: nook_core::DeviceSessionLockState,
    pub(crate) selected_store_id: VaultSnapshotScope<'a>,
}

/// Named values required by `NookKeyringDirectorySnapshot::selected_vault_current_app_granted`.
#[derive(Clone, Copy)]
pub(crate) struct BrowserSelectedVaultCurrentAppGranted<'a> {
    pub(crate) keyrings: &'a [&'a nook_core::Keyring],
    pub(crate) selected_store_id: VaultSnapshotScope<'a>,
    pub(crate) current_app_id: &'a CurrentAppId,
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookKeyringMemberSnapshot {
    app_id: String,
    label: MemberLabelState,
    current_browser: bool,
    local_protection: nook_core::DeviceAccessProtectionKind,
}

impl NookKeyringMemberSnapshot {
    fn from_member(
        member: &nook_core::KeyringMember,
        current_app_id: &CurrentAppId,
        local_protections: &[LocalAppProtection],
    ) -> Self {
        Self {
            app_id: member.app_id.as_str().to_owned(),
            label: member.label.clone(),
            current_browser: matches!(current_app_id, CurrentAppId::Identified(app_id) if member.app_id == *app_id),
            local_protection: local_protections
                .iter()
                .find(|entry| entry.app_id == member.app_id)
                .map_or(DeviceAccessProtectionKind::Missing, |entry| {
                    entry.protection
                }),
        }
    }
}

#[wasm_bindgen]
impl NookKeyringMemberSnapshot {
    #[wasm_bindgen(getter, js_name = appId)]
    pub fn app_id(&self) -> String {
        self.app_id.clone()
    }

    #[wasm_bindgen(getter, js_name = currentBrowser)]
    pub fn current_browser(&self) -> bool {
        self.current_browser
    }

    #[wasm_bindgen(getter, js_name = localProtection)]
    pub fn local_protection(&self) -> nook_core::DeviceAccessProtectionKind {
        self.local_protection
    }

    #[wasm_bindgen(getter, js_name = labelKind)]
    pub fn label_kind(&self) -> NookKeyringMemberLabelKind {
        match self.label {
            MemberLabelState::Named(_) => NookKeyringMemberLabelKind::Known,
            MemberLabelState::Unnamed => NookKeyringMemberLabelKind::Unknown,
        }
    }

    pub fn label(&self) -> Result<String, crate::NookRejection> {
        match &self.label {
            MemberLabelState::Named(label) => Ok(label.clone()),
            MemberLabelState::Unnamed => {
                Err(NookError::invariant("Keyring member label is unknown").into())
            }
        }
    }
}

#[derive(Clone)]
enum NookKeyringSnapshotLoadValue {
    Missing,
    Present(NookKeyringSnapshot),
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookKeyringSnapshot {
    setup_state: NookKeyringSetupState,
    pending_join: bool,
    keyring_id: String,
    label: String,
    control_epoch: u64,
    app_id: String,
    members: Vec<NookKeyringMemberSnapshot>,
    vault_store_ids: Vec<String>,
    vaults: Vec<NookDeviceVaultAccess>,
    app_key_count: u32,
    vault_count: u32,
    fingerprint: String,
    local_access: NookKeyringLocalAccessKind,
}

impl NookKeyringSnapshot {
    async fn from_stored_record(
        record: &nook_core::Keyring,
        current_app_id: &CurrentAppId,
        local_protections: &[LocalAppProtection],
    ) -> Result<Self, NookError> {
        let mut snapshot = Self::from_record(record, current_app_id, local_protections);
        // A named but empty keyring already has a control log. Only check
        // storage for local slots whose shape still allows rebinding.
        if snapshot.local_access != NookKeyringLocalAccessKind::OtherInstallation
            && let LocalKeyringState::Provisional(_) = record.local_state(LocalKeyringLog::Empty)
            && NookDatabase::load_keyring_log(&record.keyring_id)
                .await?
                .is_empty()
        {
            snapshot.setup_state = NookKeyringSetupState::Provisional;
        }
        Ok(snapshot)
    }

    fn from_record(
        record: &nook_core::Keyring,
        current_app_id: &CurrentAppId,
        local_protections: &[LocalAppProtection],
    ) -> Self {
        let app_id = record
            .members
            .first()
            .map(|member| member.app_id.as_str().to_owned())
            .unwrap_or_default();
        Self {
            setup_state: NookKeyringSetupState::Established,
            pending_join: matches!(record.reservations(), JoinReservations::Pending(_)),
            keyring_id: record.keyring_id.as_str().to_owned(),
            label: record.label.clone(),
            control_epoch: record.control_epoch.into(),
            app_id,
            members: record
                .members
                .iter()
                .map(|member| {
                    NookKeyringMemberSnapshot::from_member(
                        member,
                        current_app_id,
                        local_protections,
                    )
                })
                .collect(),
            vault_store_ids: record
                .vault_deks
                .iter()
                .map(|entry| entry.store_id.as_str().to_owned())
                .collect(),
            vaults: Vec::new(),
            app_key_count: u32::try_from(record.members.len()).unwrap_or(u32::MAX),
            vault_count: u32::try_from(record.vault_deks.len()).unwrap_or(u32::MAX),
            fingerprint: KeyringId::keyring_fingerprint(&record.keyring_id),
            local_access: if matches!(current_app_id, CurrentAppId::Identified(app_id) if record.has_app_id(app_id))
            {
                NookKeyringLocalAccessKind::CurrentBrowser
            } else if local_protections
                .iter()
                .any(|entry| record.has_app_id(&entry.app_id))
            {
                NookKeyringLocalAccessKind::ThisBrowser
            } else {
                NookKeyringLocalAccessKind::OtherInstallation
            },
        }
    }
}

#[wasm_bindgen]
impl NookKeyringSnapshot {
    /// The local key is being kept available for an outstanding request.
    #[wasm_bindgen(getter, js_name = pendingJoin)]
    pub fn pending_join(&self) -> bool {
        self.pending_join
    }

    #[wasm_bindgen(getter, js_name = setupState)]
    pub fn setup_state(&self) -> NookKeyringSetupState {
        self.setup_state
    }

    #[wasm_bindgen(getter, js_name = keyringId)]
    pub fn keyring_id(&self) -> String {
        self.keyring_id.clone()
    }

    /// Three words derived from the keyring id, the same ones a provider
    /// listing shows for it.
    pub fn words(&self) -> Result<Vec<String>, crate::NookRejection> {
        let keyring_id = nook_core::KeyringId::parse(&self.keyring_id)?;
        Ok(nook_core::KeyringWords::of(&keyring_id).words().to_vec())
    }

    #[wasm_bindgen(getter)]
    pub fn label(&self) -> String {
        self.label.clone()
    }

    #[wasm_bindgen(getter, js_name = controlEpoch)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the keyring control epoch to JavaScript as a bigint"
        )
    )]
    pub fn control_epoch(&self) -> u64 {
        self.control_epoch
    }

    #[wasm_bindgen(getter, js_name = appId)]
    pub fn app_id(&self) -> String {
        self.app_id.clone()
    }

    #[wasm_bindgen]
    pub fn members(&self) -> Vec<NookKeyringMemberSnapshot> {
        self.members.clone()
    }

    /// The kind of key this browser stores for the keyring.
    #[wasm_bindgen(getter, js_name = keyKind)]
    pub fn key_kind(&self) -> nook_core::KeyringKeyKind {
        nook_core::KeyringKeyKind::of_member_protections(
            self.members.iter().map(|member| member.local_protection),
        )
    }

    #[wasm_bindgen]
    pub fn vault_store_ids(&self) -> Vec<String> {
        self.vault_store_ids.clone()
    }

    #[wasm_bindgen]
    pub fn vaults(&self) -> Vec<NookDeviceVaultAccess> {
        self.vaults.clone()
    }

    #[wasm_bindgen(getter, js_name = appKeyCount)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `app_key_count` count through a JavaScript Number scalar"
        )
    )]
    pub fn app_key_count(&self) -> u32 {
        self.app_key_count
    }

    #[wasm_bindgen(getter, js_name = vaultCount)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `vault_count` count through a JavaScript Number scalar"
        )
    )]
    pub fn vault_count(&self) -> u32 {
        self.vault_count
    }

    #[wasm_bindgen(getter)]
    pub fn fingerprint(&self) -> String {
        self.fingerprint.clone()
    }

    #[wasm_bindgen(getter, js_name = localAccess)]
    pub fn local_access(&self) -> NookKeyringLocalAccessKind {
        self.local_access
    }
}

#[wasm_bindgen]
pub struct NookKeyringSnapshotLoad(NookKeyringSnapshotLoadValue);

#[wasm_bindgen]
impl NookKeyringSnapshotLoad {
    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> NookKeyringSnapshotKind {
        match self.0 {
            NookKeyringSnapshotLoadValue::Missing => NookKeyringSnapshotKind::Missing,
            NookKeyringSnapshotLoadValue::Present(_) => NookKeyringSnapshotKind::Present,
        }
    }

    pub fn snapshot(&self) -> Result<NookKeyringSnapshot, crate::NookRejection> {
        match &self.0 {
            NookKeyringSnapshotLoadValue::Missing => {
                Err(NookError::invariant("Local keyring snapshot is missing").into())
            }
            NookKeyringSnapshotLoadValue::Present(snapshot) => Ok(snapshot.clone()),
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookKeyringDirectorySelectionKind {
    Empty,
    Selected,
}

enum NookKeyringDirectorySelection {
    Empty,
    Selected(String),
}

/// Named values required by `NookKeyringDirectorySelection::directory_selection_for_session`.
pub(crate) struct BrowserDirectorySelectionForSession<'a> {
    pub(crate) persisted_selection: &'a nook_core::KeyringSelection,
    pub(crate) current_keyring_id: KeyringSelection,
    pub(crate) allow_persisted_fallback: bool,
}

impl NookKeyringDirectorySelection {
    fn directory_selection_for_session(
        request: BrowserDirectorySelectionForSession<'_>,
    ) -> NookKeyringDirectorySelection {
        let BrowserDirectorySelectionForSession {
            persisted_selection,
            current_keyring_id,
            allow_persisted_fallback,
        } = request;
        if let KeyringSelection::Selected(keyring_id) = current_keyring_id {
            return NookKeyringDirectorySelection::Selected(keyring_id.to_string());
        }
        if !allow_persisted_fallback {
            return NookKeyringDirectorySelection::Empty;
        }
        match persisted_selection {
            KeyringSelection::Empty => NookKeyringDirectorySelection::Empty,
            KeyringSelection::Selected(keyring_id) => {
                NookKeyringDirectorySelection::Selected(keyring_id.as_str().to_owned())
            }
        }
    }
}

#[wasm_bindgen]
pub struct NookKeyringDirectorySnapshot {
    keyrings: Vec<NookKeyringSnapshot>,
    selection: NookKeyringDirectorySelection,
    access: NookDeviceAccessSnapshot,
    selected_vault_current_app_granted: bool,
}

#[wasm_bindgen]
pub struct NookKeyringDirectorySnapshotRequest {
    session_app_id: String,
    session_unlocked: nook_core::DeviceSessionLockState,
    selected_store_id: SnapshotVaultSelection,
}

impl NookKeyringDirectorySnapshotRequest {
    pub(crate) fn new(
        session_app_id: String,
        session_unlocked: nook_core::DeviceSessionLockState,
    ) -> Self {
        Self {
            session_app_id,
            session_unlocked,
            selected_store_id: SnapshotVaultSelection::Directory,
        }
    }

    pub(crate) fn for_selected_vault(
        session_app_id: String,
        session_unlocked: nook_core::DeviceSessionLockState,
        selected_store_id: nook_core::StoreId,
    ) -> Self {
        Self {
            session_app_id,
            session_unlocked,
            selected_store_id: SnapshotVaultSelection::Selected(selected_store_id),
        }
    }
}

#[wasm_bindgen]
impl NookKeyringDirectorySnapshotRequest {
    pub async fn resolve(&self) -> Result<NookKeyringDirectorySnapshot, crate::NookRejection> {
        NookKeyringDirectorySnapshot::keyring_directory_snapshot_for_session(
            BrowserKeyringDirectorySnapshotForSession {
                session_app_id: &self.session_app_id,
                session_unlocked: self.session_unlocked,
                selected_store_id: self.selected_store_id.scope(),
            },
        )
        .await
        .map_err(Into::into)
    }
}

impl NookKeyringDirectorySnapshot {
    async fn keyring_directory_snapshot_for_session(
        request: BrowserKeyringDirectorySnapshotForSession<'_>,
    ) -> Result<NookKeyringDirectorySnapshot, crate::NookError> {
        let BrowserKeyringDirectorySnapshotForSession {
            session_app_id,
            session_unlocked,
            selected_store_id,
        } = request;
        let session_app_id = session_app_id.trim();
        let projection = NookDatabase::load_local_keyring_projection(session_app_id).await?;
        let protected = projection.protected;
        let current_app = if session_app_id.is_empty() {
            match &protected {
                ProtectedKeyringLookup::Configured(keyring) => {
                    CurrentAppId::Identified(keyring.app_id.clone())
                }
                ProtectedKeyringLookup::Unconfigured => CurrentAppId::Unidentified,
            }
        } else {
            CurrentAppId::observe(session_app_id)
        };
        let directory = projection.directory;
        let key_store = projection.key_store;
        let local_protections = LocalAppProtection::local_app_protections(&key_store);
        let access = NookDeviceAccessSnapshot::device_access_snapshot_for_session_with_protected(
            BrowserDeviceAccessSnapshotForSessionWithProtected {
                session_device_id: session_app_id,
                session_unlocked,
                protected,
            },
        )
        .await?;
        let current_keyring = match &current_app {
            CurrentAppId::Unidentified => KeyringSelection::Empty,
            CurrentAppId::Identified(app_id) => match directory
                .keyrings()
                .iter()
                .find(|record| record.members.iter().any(|member| &member.app_id == app_id))
            {
                Some(record) => KeyringSelection::Selected(record.keyring_id.clone()),
                None => KeyringSelection::Empty,
            },
        };
        let selection = NookKeyringDirectorySelection::directory_selection_for_session(
            BrowserDirectorySelectionForSession {
                persisted_selection: directory.selection(),
                current_keyring_id: current_keyring,
                allow_persisted_fallback: session_app_id.is_empty(),
            },
        );
        let local_app_ids = local_protections
            .iter()
            .map(|entry| entry.app_id.clone())
            .collect::<Vec<_>>();
        let selected_keyrings = match selected_store_id {
            VaultSnapshotScope::Directory => directory.keyrings().iter().collect(),
            VaultSnapshotScope::Selected(store_id) => {
                KeyringVaultLinks::new(&KeyringVaultLinksRequest {
                    directory: &directory,
                    store_id,
                })
                .collect()
            }
        };
        let selected_vault_current_app_granted =
            NookKeyringDirectorySnapshot::selected_vault_current_app_granted(
                BrowserSelectedVaultCurrentAppGranted {
                    keyrings: &selected_keyrings,
                    selected_store_id,
                    current_app_id: &current_app,
                },
            );
        let mut keyrings = Vec::new();
        for record in selected_keyrings {
            let mut snapshot =
                NookKeyringSnapshot::from_stored_record(record, &current_app, &local_protections)
                    .await?
                    .with_vault_app_inventory(BrowserKeyringVaultAppInventory {
                        keyring: record,
                        current_app: &current_app,
                        local_protections: &local_protections,
                    })
                    .await?;
            snapshot.vaults = NookDeviceVaultAccess::device_vault_access_for_keyring(
                BrowserDeviceVaultAccessForKeyring {
                    keyring: record,
                    local_app_ids: &local_app_ids,
                    session_app_id,
                },
            )
            .await?;
            keyrings.push(snapshot);
        }
        Ok(NookKeyringDirectorySnapshot {
            keyrings,
            selection,
            access,
            selected_vault_current_app_granted,
        })
    }
}

impl NookKeyringSnapshot {
    fn current_browser_keyring(
        keyrings: &[NookKeyringSnapshot],
    ) -> Result<&NookKeyringSnapshot, NookError> {
        keyrings
            .iter()
            .find(|keyring| keyring.local_access == NookKeyringLocalAccessKind::CurrentBrowser)
            .ok_or_else(|| NookError::invariant("No linked keyring belongs to this browser"))
    }
}

impl NookKeyringDirectorySnapshot {
    fn selected_vault_current_app_granted(
        request: BrowserSelectedVaultCurrentAppGranted<'_>,
    ) -> bool {
        let BrowserSelectedVaultCurrentAppGranted {
            keyrings,
            selected_store_id,
            current_app_id,
        } = request;
        let (VaultSnapshotScope::Selected(store_id), CurrentAppId::Identified(app_id)) =
            (selected_store_id, current_app_id)
        else {
            return false;
        };
        keyrings.iter().any(|keyring| {
            KeyringVaultAppGrant {
                keyring,
                store_id,
                app_id,
            }
            .classify()
                == KeyringVaultAppGrantKind::Granted
        })
    }
}

/// Named values required by `NookSelectedVaultKeyringContextKind::selected_vault_context_kind`.
#[derive(Clone, Copy)]
pub(crate) struct BrowserSelectedVaultContextKind<'a> {
    pub(crate) keyrings: &'a [NookKeyringSnapshot],
    pub(crate) current_app_granted: bool,
}

impl NookSelectedVaultKeyringContextKind {
    fn selected_vault_context_kind(
        request: BrowserSelectedVaultContextKind<'_>,
    ) -> NookSelectedVaultKeyringContextKind {
        let BrowserSelectedVaultContextKind {
            keyrings,
            current_app_granted,
        } = request;
        if keyrings.is_empty() {
            return NookSelectedVaultKeyringContextKind::Empty;
        }
        if current_app_granted && NookKeyringSnapshot::current_browser_keyring(keyrings).is_ok() {
            NookSelectedVaultKeyringContextKind::LinkedWithCurrent
        } else {
            NookSelectedVaultKeyringContextKind::LinkedWithoutCurrent
        }
    }
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn load_keyring_directory_snapshot()
-> Result<NookKeyringDirectorySnapshot, crate::NookRejection> {
    NookKeyringDirectorySnapshot::keyring_directory_snapshot_for_session(
        BrowserKeyringDirectorySnapshotForSession {
            session_app_id: "",
            session_unlocked: false.into(),
            selected_store_id: VaultSnapshotScope::Directory,
        },
    )
    .await
    .map_err(Into::into)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn select_keyring(keyring_id: String) -> Result<(), crate::NookRejection> {
    let keyring_id = KeyringId::parse(&keyring_id).map_err(NookError::from)?;
    NookDatabase::update_keyring_directory(move |directory| {
        directory
            .select(&keyring_id)
            .map(KeyringDirectoryWrite::from)
            .map_err(|rejected| NookError::from(rejected.into_cause()))
    })
    .await
    .map_err(Into::into)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn load_keyring_snapshot() -> Result<NookKeyringSnapshotLoad, crate::NookRejection> {
    let current_app = match NookDatabase::load_wrapped_device_identity().await? {
        ProtectedKeyringLookup::Configured(keyring) => CurrentAppId::Identified(keyring.app_id),
        ProtectedKeyringLookup::Unconfigured => CurrentAppId::Unidentified,
    };
    let SelectedKeyring::Selected(record) = NookDatabase::load_selected_keyring().await? else {
        return Ok(NookKeyringSnapshotLoad(
            NookKeyringSnapshotLoadValue::Missing,
        ));
    };
    let key_store = NookDatabase::load_local_key_store().await?;
    let local_protections = LocalAppProtection::local_app_protections(&key_store);
    Ok(NookKeyringSnapshotLoad(
        NookKeyringSnapshotLoadValue::Present(
            NookKeyringSnapshot::from_stored_record(&record, &current_app, &local_protections)
                .await?,
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{AppKey, Keyring};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn keyring_snapshot_enumerates_public_members_and_vault_ids() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let mut record = Keyring::create_with_app_key(
            "Personal",
            &app_key,
            MemberLabelState::Named("MacBook".to_owned()),
        )?;
        let store_id = nook_core::StoreId::generate()?;
        let opened_keyring = record
            .generate_vault_dek(store_id.clone())
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        record = opened_keyring.keyring;
        let local_protections = [LocalAppProtection {
            app_id: app_key.app_id().clone(),
            protection: DeviceAccessProtectionKind::PasskeyStandard,
        }];

        let snapshot = NookKeyringSnapshot::from_record(
            &record,
            &CurrentAppId::observe(app_key.app_id().as_str()),
            &local_protections,
        );
        let members = snapshot.members();
        assert_eq!(members.len(), 1);
        let member = members
            .first()
            .ok_or_else(|| anyhow::anyhow!("keyring member must be present"))?;
        assert_eq!(member.app_id(), app_key.app_id().as_str());
        assert_eq!(member.label_kind(), NookKeyringMemberLabelKind::Known);
        assert!(member.current_browser());
        assert_eq!(
            member.local_protection(),
            DeviceAccessProtectionKind::PasskeyStandard
        );
        assert_eq!(
            snapshot.local_access(),
            NookKeyringLocalAccessKind::CurrentBrowser
        );
        assert_eq!(snapshot.key_kind(), nook_core::KeyringKeyKind::Passkey);
        assert_eq!(
            member
                .label()
                .map_err(|_| anyhow::anyhow!("member label must be present"))?,
            "MacBook"
        );
        assert_eq!(snapshot.vault_store_ids(), vec![store_id.to_string()]);

        let peer_snapshot = NookKeyringSnapshot::from_record(
            &record,
            &CurrentAppId::observe("peer-app"),
            &local_protections,
        );
        let peer_members = peer_snapshot.members();
        let peer_member = peer_members
            .first()
            .ok_or_else(|| anyhow::anyhow!("peer keyring member must be present"))?;
        assert!(!peer_member.current_browser());
        assert_eq!(
            peer_member.local_protection(),
            DeviceAccessProtectionKind::PasskeyStandard
        );
        assert_eq!(
            peer_snapshot.local_access(),
            NookKeyringLocalAccessKind::ThisBrowser
        );
        let remote_snapshot =
            NookKeyringSnapshot::from_record(&record, &CurrentAppId::observe("peer-app"), &[]);
        assert_eq!(
            remote_snapshot.local_access(),
            NookKeyringLocalAccessKind::OtherInstallation
        );
        assert_eq!(
            remote_snapshot.key_kind(),
            nook_core::KeyringKeyKind::NotOnThisBrowser
        );
        let passphrase_protections = [LocalAppProtection {
            app_id: app_key.app_id().clone(),
            protection: DeviceAccessProtectionKind::DevicePassphrase,
        }];
        let passphrase_snapshot = NookKeyringSnapshot::from_record(
            &record,
            &CurrentAppId::observe(app_key.app_id().as_str()),
            &passphrase_protections,
        );
        assert_eq!(
            passphrase_snapshot.key_kind(),
            nook_core::KeyringKeyKind::DevicePassphrase
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn unmatched_live_session_does_not_select_persisted_keyring() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let record = Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        let persisted = KeyringSelection::Selected(record.keyring_id.clone());

        assert!(matches!(
            NookKeyringDirectorySelection::directory_selection_for_session(
                BrowserDirectorySelectionForSession {
                    persisted_selection: &persisted,
                    current_keyring_id: KeyringSelection::Empty,
                    allow_persisted_fallback: false
                }
            ),
            NookKeyringDirectorySelection::Empty
        ));
        assert!(matches!(
            NookKeyringDirectorySelection::directory_selection_for_session(BrowserDirectorySelectionForSession { persisted_selection: &persisted, current_keyring_id: KeyringSelection::Empty, allow_persisted_fallback: true }),
            NookKeyringDirectorySelection::Selected(keyring_id)
                if keyring_id == record.keyring_id.as_str()
        ));
        Ok(())
    }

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
        let linked = [&personal];
        let current_app_granted = NookKeyringDirectorySnapshot::selected_vault_current_app_granted(
            BrowserSelectedVaultCurrentAppGranted {
                keyrings: &linked,
                selected_store_id: VaultSnapshotScope::Selected(&store_id),
                current_app_id: &CurrentAppId::Identified(personal_key.app_id().clone()),
            },
        );
        let snapshots = linked
            .iter()
            .map(|record| {
                NookKeyringSnapshot::from_record(
                    record,
                    &CurrentAppId::observe(personal_key.app_id().as_str()),
                    &[],
                )
            })
            .collect::<Vec<_>>();

        assert_eq!(
            snapshots
                .iter()
                .map(NookKeyringSnapshot::label)
                .collect::<Vec<_>>(),
            vec!["Personal"]
        );
        assert_eq!(
            NookSelectedVaultKeyringContextKind::selected_vault_context_kind(
                BrowserSelectedVaultContextKind {
                    keyrings: &snapshots,
                    current_app_granted
                }
            ),
            NookSelectedVaultKeyringContextKind::LinkedWithCurrent
        );
        let current = NookKeyringSnapshot::current_browser_keyring(&snapshots)
            .map_err(|_| anyhow::anyhow!("expected the personal current-browser keyring"))?;
        assert_eq!(current.label(), "Personal");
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

        let snapshots = [&work, &travel]
            .iter()
            .map(|record| {
                NookKeyringSnapshot::from_record(
                    record,
                    &CurrentAppId::observe("app_otherbrowser"),
                    &local_protections,
                )
            })
            .collect::<Vec<_>>();

        assert_eq!(snapshots.len(), 2);
        let work = snapshots
            .first()
            .ok_or_else(|| anyhow::anyhow!("work keyring snapshot must be present"))?;
        let travel = snapshots
            .get(1)
            .ok_or_else(|| anyhow::anyhow!("travel keyring snapshot must be present"))?;
        assert_eq!(work.local_access(), NookKeyringLocalAccessKind::ThisBrowser);
        assert_eq!(
            travel.local_access(),
            NookKeyringLocalAccessKind::OtherInstallation
        );
        assert_eq!(
            NookSelectedVaultKeyringContextKind::selected_vault_context_kind(
                BrowserSelectedVaultContextKind {
                    keyrings: &snapshots,
                    current_app_granted: false
                }
            ),
            NookSelectedVaultKeyringContextKind::LinkedWithoutCurrent
        );
        assert!(NookKeyringSnapshot::current_browser_keyring(&snapshots).is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn selected_vault_context_classifies_empty_projection() {
        assert_eq!(
            NookSelectedVaultKeyringContextKind::selected_vault_context_kind(
                BrowserSelectedVaultContextKind {
                    keyrings: &[],
                    current_app_granted: false
                }
            ),
            NookSelectedVaultKeyringContextKind::Empty
        );
    }

    #[wasm_bindgen_test]
    fn selected_vault_context_rejects_current_member_without_vault_grant() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let store_id = nook_core::StoreId::generate()?;
        let mut keyring =
            Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        let opened_keyring = keyring
            .generate_vault_dek(store_id.clone())
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        keyring = opened_keyring.keyring;
        let vault = keyring
            .vault_deks
            .iter_mut()
            .find(|vault| vault.store_id == store_id)
            .ok_or_else(|| anyhow::anyhow!("selected vault DEK is missing"))?;
        vault
            .secrets_envelopes
            .retain(|envelope| envelope.app_id != *app_key.app_id());
        vault
            .members_envelopes
            .retain(|envelope| envelope.app_id != *app_key.app_id());
        let linked = [&keyring];
        let current_app_granted = NookKeyringDirectorySnapshot::selected_vault_current_app_granted(
            BrowserSelectedVaultCurrentAppGranted {
                keyrings: &linked,
                selected_store_id: VaultSnapshotScope::Selected(&store_id),
                current_app_id: &CurrentAppId::Identified(app_key.app_id().clone()),
            },
        );
        let snapshots = [NookKeyringSnapshot::from_record(
            &keyring,
            &CurrentAppId::observe(app_key.app_id().as_str()),
            &[],
        )];

        assert_eq!(
            snapshots[0].local_access(),
            NookKeyringLocalAccessKind::CurrentBrowser
        );
        assert_eq!(
            NookSelectedVaultKeyringContextKind::selected_vault_context_kind(
                BrowserSelectedVaultContextKind {
                    keyrings: &snapshots,
                    current_app_granted
                }
            ),
            NookSelectedVaultKeyringContextKind::LinkedWithoutCurrent
        );
        Ok(())
    }
}
