//! Presentation snapshot of a replicated keyring for the Devices and Sync pages.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::iter;

use nook_auth2::{AppId, KeyringId, MemberLabel, RecoveryStrength};
use nook_event_log::{
    KeyringControlMember, KeyringControlState, KeyringJoinRequest, KeyringMemberApprover,
    KeyringMemberKind, KeyringMountTarget, KeyringProviderMount, KeyringVaultDekLookup,
    MemberDevice,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::keyring_control::ReplicatedKeyringStanding;
use crate::errors::VaultResult;
use crate::provider_keyring_details::VerifiedKeyring;
use crate::{
    AppKey, BrowserExtensionMembership, KeyringControlLog, KeyringMountCapability,
    ProviderKeyringCreation, StorageProvider,
};

/// This installation's standing in its keyring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum KeyringControlStanding {
    /// The keyring has no replicated control log yet.
    NotReplicated,
    Member,
    PendingJoin,
    Revoked,
    /// The log exists but does not list this installation.
    NotListed,
}

impl From<ReplicatedKeyringStanding> for KeyringControlStanding {
    fn from(standing: ReplicatedKeyringStanding) -> Self {
        match standing {
            ReplicatedKeyringStanding::ActiveMember => Self::Member,
            ReplicatedKeyringStanding::Revoked => Self::Revoked,
            ReplicatedKeyringStanding::PendingJoin => Self::PendingJoin,
            ReplicatedKeyringStanding::NotListed => Self::NotListed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct KeyringMemberView {
    pub app_id: String,
    pub label: String,
    pub is_current_installation: bool,
    /// It runs on this installation's device: this app, or one sharing its
    /// device, as the browser extension in the web app's browser.
    pub on_current_device: bool,
    /// Who let this app in.
    pub approved_by: KeyringMemberApprovalView,
}

/// Who let an app into the keyring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum KeyringMemberApprovalView {
    /// It founded the keyring.
    Founder,
    /// It joined with a one-time invite.
    Invite,
    /// Another app of the keyring approved or added it.
    #[serde(rename_all = "camelCase")]
    App { app_id: String },
    /// A recovery passphrase approved it on a new device; the label stays
    /// known after the passphrase is removed.
    #[serde(rename_all = "camelCase")]
    RecoveryPassphrase { app_id: String, label: String },
}

impl From<&KeyringMemberApprover> for KeyringMemberApprovalView {
    fn from(approver: &KeyringMemberApprover) -> Self {
        match approver {
            KeyringMemberApprover::Founder => Self::Founder,
            KeyringMemberApprover::Invite => Self::Invite,
            KeyringMemberApprover::App { app_id } => Self::App {
                app_id: app_id.as_str().to_owned(),
            },
            KeyringMemberApprover::RecoveryPassphrase { app_id, label } => {
                Self::RecoveryPassphrase {
                    app_id: app_id.as_str().to_owned(),
                    label: label.as_str().to_owned(),
                }
            }
        }
    }
}

/// One recovery passphrase on the keyring: its label and how many words it
/// has. Its words and keys never leave Rust.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct KeyringRecoveryPassphraseView {
    /// The recovery member's id, which removing it names.
    #[tsify(type = "string")]
    pub id: AppId,
    #[tsify(type = "string")]
    pub label: MemberLabel,
    pub strength: RecoveryStrength,
}

impl KeyringRecoveryPassphraseView {
    /// Select only recovery members, preserving the signed labels and roster order.
    #[must_use]
    pub fn select(members: Vec<KeyringControlMember>) -> Vec<Self> {
        let mut passphrases = Vec::new();
        for member in members {
            match member.kind {
                KeyringMemberKind::App { .. } => {}
                KeyringMemberKind::Recovery(recovery) => passphrases.push(Self {
                    id: member.keys.app_id,
                    label: member.keys.label,
                    strength: recovery.strength,
                }),
            }
        }
        passphrases
    }
}

/// One device the keyring's apps run on, with every app on it. Each app
/// holds its own key; apps in one browser, as the web app and the extension
/// it added, are one device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct KeyringDeviceView {
    /// The app that brought the device first, then the apps added beside it.
    pub apps: Vec<KeyringMemberView>,
    /// This installation runs on it.
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct KeyringJoinRequestView {
    pub app_id: String,
    pub label: String,
    /// When the asking device wrote its request; audit time only.
    pub requested_at: String,
}

impl From<&KeyringJoinRequest> for KeyringJoinRequestView {
    fn from(request: &KeyringJoinRequest) -> Self {
        Self {
            app_id: request.member.app_id.as_str().to_owned(),
            label: request.member.label.as_str().to_owned(),
            requested_at: request.requested_at.as_str().to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct KeyringVaultView {
    pub store_id: String,
    /// Whether this installation holds the vault's current DEK envelope.
    pub granted_to_current_installation: bool,
    /// Active members that hold no envelope for the current key epoch.
    pub members_missing_dek: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum KeyringMountProvider {
    Github,
    GoogleDrive,
    #[serde(rename = "icloud")]
    ICloud,
    LocalFolder,
    S3,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct KeyringMountView {
    pub mount_id: String,
    pub label: String,
    pub provider: KeyringMountProvider,
    /// Credential-free routing shown to the user (repository, folder, share).
    pub target: String,
    /// Whether this installation saved credentials for this mount.
    pub connected_here: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct KeyringControlSnapshot {
    pub keyring_id: String,
    /// The local name of the keyring. Names never enter the replicated log.
    pub keyring_label: String,
    pub standing: KeyringControlStanding,
    pub creation: ProviderKeyringCreation,
    pub members: Vec<KeyringMemberView>,
    /// The members grouped by the device they run on.
    pub devices: Vec<KeyringDeviceView>,
    /// Devices the members run on: apps sharing one device count once.
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: carries the device count to JavaScript as a Number"
        )
    )]
    pub device_count: usize,
    /// Whether a browser extension beside this installation, on its device,
    /// is a member: the extension joins as an app on the web app's device.
    pub extension_on_this_device: BrowserExtensionMembership,
    /// Devices asking to join, which this installation can answer as a member.
    pub join_requests: Vec<KeyringJoinRequestView>,
    pub vaults: Vec<KeyringVaultView>,
    pub mounts: Vec<KeyringMountView>,
    /// The recovery passphrases on the keyring. They are members on no
    /// device, so `members` and `devices` leave them out.
    pub recovery_passphrases: Vec<KeyringRecoveryPassphraseView>,
}

/// Named values required to project a snapshot for one installation.
pub struct KeyringControlSnapshotRequest<'a> {
    pub log: &'a KeyringControlLog,
    pub keyring_label: &'a str,
    pub app_key: &'a AppKey,
    pub providers: &'a [StorageProvider],
}

impl KeyringMountView {
    fn from_mount(mount: &KeyringProviderMount, providers: &[StorageProvider]) -> Self {
        let (provider, target) = match &mount.target {
            KeyringMountTarget::Github { repository } => {
                (KeyringMountProvider::Github, repository.clone())
            }
            KeyringMountTarget::GoogleDrive { folder_id } => {
                (KeyringMountProvider::GoogleDrive, folder_id.clone())
            }
            KeyringMountTarget::ICloud { share_target } => {
                (KeyringMountProvider::ICloud, share_target.clone())
            }
            KeyringMountTarget::LocalFolder { directory_name } => {
                (KeyringMountProvider::LocalFolder, directory_name.clone())
            }
            KeyringMountTarget::S3(location) => {
                (KeyringMountProvider::S3, location.location_identity())
            }
        };
        Self {
            mount_id: mount.mount_id.as_str().to_owned(),
            label: mount.label.clone(),
            provider,
            target,
            connected_here: providers.iter().any(|provider| {
                KeyringMountCapability::from(provider)
                    == KeyringMountCapability::Mountable(mount.target.clone())
            }),
        }
    }
}

impl KeyringControlSnapshot {
    /// A local keyring whose control log has not been created or adopted.
    #[must_use]
    pub fn not_replicated(keyring_id: &KeyringId, keyring_label: &str) -> Self {
        Self {
            keyring_id: keyring_id.as_str().to_owned(),
            keyring_label: keyring_label.to_owned(),
            standing: KeyringControlStanding::NotReplicated,
            creation: ProviderKeyringCreation::Unavailable,
            members: Vec::new(),
            devices: Vec::new(),
            device_count: 0,
            extension_on_this_device: BrowserExtensionMembership::NotJoined,
            join_requests: Vec::new(),
            vaults: Vec::new(),
            mounts: Vec::new(),
            recovery_passphrases: Vec::new(),
        }
    }

    pub fn project(request: &KeyringControlSnapshotRequest<'_>) -> VaultResult<Self> {
        let KeyringControlSnapshotRequest {
            log,
            keyring_label,
            app_key,
            providers,
        } = request;
        let verified = VerifiedKeyring::read(log)?;
        let state = verified.state();
        let keyring_label = state.public_name.display_or(keyring_label);
        let current_app_id = app_key.app_id();
        let standing =
            KeyringControlStanding::from(ReplicatedKeyringStanding::of(state, current_app_id));
        let creation = verified.creation(app_key)?;
        if let ProviderKeyringCreation::Unavailable = creation {
            return Ok(Self {
                standing,
                ..Self::not_replicated(&state.keyring_id, keyring_label)
            });
        }
        let view = |member: &KeyringControlMember| KeyringMemberView {
            app_id: member.keys.app_id.as_str().to_owned(),
            label: member.keys.label.as_str().to_owned(),
            is_current_installation: &member.keys.app_id == current_app_id,
            on_current_device: &member.keys.app_id == current_app_id
                || state.share_a_device(&member.keys.app_id, current_app_id),
            approved_by: KeyringMemberApprovalView::from(&member.approved_by),
        };
        let devices = state
            .device_members()
            .map(|device| {
                let beside = state
                    .app_members()
                    .filter(|(_, beside)| {
                        matches!(beside, MemberDevice::SameAs { app_id } if app_id == &device.keys.app_id)
                    })
                    .map(|(member, _)| member);
                let apps = iter::once(device)
                    .chain(beside)
                    .map(view)
                    .collect::<Vec<_>>();
                KeyringDeviceView {
                    current: apps.iter().any(|app| app.on_current_device),
                    apps,
                }
            })
            .collect::<Vec<_>>();
        let extension_on_this_device = if state.app_members().any(|(member, device)| {
            matches!(
                device,
                MemberDevice::SameAs { app_id }
                    if app_id == current_app_id || &member.keys.app_id == current_app_id
            )
        }) {
            BrowserExtensionMembership::Joined
        } else {
            BrowserExtensionMembership::NotJoined
        };
        Ok(Self {
            keyring_id: state.keyring_id.as_str().to_owned(),
            keyring_label: keyring_label.to_owned(),
            standing,
            creation,
            members: state
                .app_members()
                .map(|(member, _)| view(member))
                .collect(),
            device_count: devices.len(),
            devices,
            extension_on_this_device,
            join_requests: state
                .pending_joins
                .iter()
                .map(KeyringJoinRequestView::from)
                .collect(),
            vaults: state
                .vaults
                .iter()
                .map(|vault| KeyringVaultView {
                    store_id: vault.store_id.as_str().to_owned(),
                    granted_to_current_installation: matches!(
                        vault.current_dek_for(current_app_id),
                        KeyringVaultDekLookup::Granted(_)
                    ),
                    members_missing_dek: state
                        .members_missing_current_dek(&vault.store_id)
                        .iter()
                        .map(|member| member.keys.app_id.as_str().to_owned())
                        .collect(),
                })
                .collect(),
            mounts: state
                .mounts
                .iter()
                .map(|mount| KeyringMountView::from_mount(mount, providers))
                .collect(),
            recovery_passphrases: KeyringRecoveryPassphraseView::select(
                KeyringControlState::from(verified).members,
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use super::{
        AppId, KeyringMountProvider, KeyringMountView, KeyringRecoveryPassphraseView, MemberLabel,
        RecoveryStrength,
    };
    use crate::{
        KeyringMountTarget, KeyringProviderMount, ProviderMountId, S3Connection, StorageProvider,
        StoredProvider,
    };

    #[test]
    fn recovery_passphrase_wire_preserves_id_label_and_strength() -> anyhow::Result<()> {
        let view = KeyringRecoveryPassphraseView {
            id: AppId::parse("0123456789abcdef")?,
            label: MemberLabel::from(" Paper in the safe ".to_owned()),
            strength: RecoveryStrength::High,
        };
        let encoded = serde_json::to_string(&view)?;
        assert_eq!(
            encoded,
            r#"{"id":"0123456789abcdef","label":" Paper in the safe ","strength":"high"}"#
        );
        assert_eq!(
            serde_json::from_str::<KeyringRecoveryPassphraseView>(&encoded)?,
            view
        );
        Ok(())
    }

    #[test]
    fn an_s3_mount_shows_its_location_and_whether_this_app_connects_it() -> anyhow::Result<()> {
        let config = S3Connection::fixture()?;
        let mount = KeyringProviderMount {
            mount_id: ProviderMountId::generate()?,
            label: "S3 · nook-dev/e2e/run-1".to_owned(),
            target: KeyringMountTarget::from(&config),
        };
        let mut row = StorageProvider::fixture("s3", StoredProvider::S3(config));
        let view = KeyringMountView::from_mount(&mount, slice::from_ref(&row));
        assert_eq!(view.provider, KeyringMountProvider::S3);
        assert_eq!(view.target, "http://127.0.0.1:8333/nook-dev/e2e/run-1");
        assert!(view.connected_here);
        assert!(!KeyringMountView::from_mount(&mount, &[]).connected_here);
        // A row that signs for the same location in another region connects it.
        let StoredProvider::S3(config) = &mut row.provider else {
            anyhow::bail!("an S3 row carries its connection");
        };
        config.region = "eu-central-1".to_owned();
        assert!(KeyringMountView::from_mount(&mount, slice::from_ref(&row)).connected_here);
        Ok(())
    }
}
