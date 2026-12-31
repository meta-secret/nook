#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Read-only dashboard projection for browser device and vault access metadata.

mod display_text;
mod passkey_metadata;
mod session;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::KeyringDbSaveNewProtectedLocalKeyring;
use crate::NookDatabase;
use crate::NookError;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::SaveVaultBlobRequest;
use crate::TypedOutput;
use crate::storage::device_access::DeviceAccessProfileKey;
use crate::storage::indexed_db::VaultUnlockHistory;
use crate::storage::keyring::ProtectedKeyringLookup;
use session::{CredentialEvidence, DeviceEvidence, SessionAccess};

pub use display_text::{NookDeviceAccessText, NookDeviceAccessTextKind};
#[cfg(test)]
use nook_core::MemberLabelState;
use nook_core::{
    AppId, AuthenticatorGuidEvidence, DeviceAccessCredentialKind, DeviceAccessProtectionKind,
    IsoTimestamp, PasskeyAuthenticatorAttachment, PasskeyBackupState, StoreId,
};
pub use passkey_metadata::{NookPasskeyAttachmentState, NookPasskeyBackupState};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::storage::device_access::{PasskeyCreatedAtEvidence, PasskeyLastUsedAtEvidence};
use crate::storage::{device_access, indexed_db};

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookPasskeyTimestampEvidenceKind {
    Unavailable,
    NotYetObserved,
    Known,
}

#[derive(Clone)]
enum NookPasskeyTimestampEvidenceValue {
    Unavailable,
    NotYetObserved,
    Known(IsoTimestamp),
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookPasskeyTimestampEvidence(NookPasskeyTimestampEvidenceValue);

impl From<PasskeyCreatedAtEvidence> for NookPasskeyTimestampEvidence {
    fn from(value: PasskeyCreatedAtEvidence) -> Self {
        match value {
            PasskeyCreatedAtEvidence::Unavailable => {
                Self(NookPasskeyTimestampEvidenceValue::Unavailable)
            }
            PasskeyCreatedAtEvidence::Known { timestamp } => {
                Self(NookPasskeyTimestampEvidenceValue::Known(timestamp))
            }
        }
    }
}

impl From<PasskeyLastUsedAtEvidence> for NookPasskeyTimestampEvidence {
    fn from(value: PasskeyLastUsedAtEvidence) -> Self {
        match value {
            PasskeyLastUsedAtEvidence::NotYetObserved => {
                Self(NookPasskeyTimestampEvidenceValue::NotYetObserved)
            }
            PasskeyLastUsedAtEvidence::Unavailable => {
                Self(NookPasskeyTimestampEvidenceValue::Unavailable)
            }
            PasskeyLastUsedAtEvidence::Known { timestamp } => {
                Self(NookPasskeyTimestampEvidenceValue::Known(timestamp))
            }
        }
    }
}

#[wasm_bindgen]
impl NookPasskeyTimestampEvidence {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn kind(&self) -> NookPasskeyTimestampEvidenceKind {
        let Self(value) = self;
        match value {
            NookPasskeyTimestampEvidenceValue::Unavailable => {
                NookPasskeyTimestampEvidenceKind::Unavailable
            }
            NookPasskeyTimestampEvidenceValue::NotYetObserved => {
                NookPasskeyTimestampEvidenceKind::NotYetObserved
            }
            NookPasskeyTimestampEvidenceValue::Known(_) => NookPasskeyTimestampEvidenceKind::Known,
        }
    }

    pub fn value(&self) -> Result<tsify::Ts<IsoTimestamp>, crate::NookRejection> {
        let Self(value) = self;
        match value {
            NookPasskeyTimestampEvidenceValue::Known(timestamp) => Ok(timestamp.encode()?),
            NookPasskeyTimestampEvidenceValue::Unavailable
            | NookPasskeyTimestampEvidenceValue::NotYetObserved => {
                Err(NookError::invariant("Passkey timestamp evidence is unavailable").into())
            }
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookDeviceVaultAccessState {
    Unknown,
    Verified,
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookPasskeyTransport {
    kind: nook_core::PasskeyTransport,
}

#[wasm_bindgen]
impl NookPasskeyTransport {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn kind(&self) -> nook_core::PasskeyTransport {
        self.kind
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookDeviceVaultAccess {
    store_id: String,
    label: String,
    last_local_update_at: NookDeviceAccessText,
    verified_at: NookDeviceAccessText,
}

struct LocalAccessProfile {
    app_id: AppId,
    verified_vaults: Vec<nook_core::VerifiedVaultAccess>,
}

/// Named values required by `NookDeviceVaultAccess::device_vault_access_for_keyring`.
pub(crate) struct BrowserDeviceVaultAccessForKeyring<'a> {
    pub(crate) keyring: &'a nook_core::Keyring,
    pub(crate) local_app_ids: &'a [nook_core::AppId],
    pub(crate) session_app_id: &'a str,
}

/// Named values required by `NookDeviceVaultAccess::vault_access_rows`.
pub(crate) enum VaultAccessScope<'a> {
    AllLocalVaults,
    Keyring(&'a nook_core::Keyring),
}

pub(crate) struct BrowserVaultAccessRows<'a> {
    pub(crate) registry: Vec<indexed_db::VaultRegistryEntry>,
    profiles: &'a [LocalAccessProfile],
    pub(crate) keyring: VaultAccessScope<'a>,
}

#[wasm_bindgen]
impl NookDeviceVaultAccess {
    #[wasm_bindgen(getter, js_name = storeId)]
    pub fn store_id(&self) -> String {
        self.store_id.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn label(&self) -> String {
        self.label.clone()
    }

    #[wasm_bindgen(getter, js_name = accessState)]
    #[must_use]
    pub fn access_state(&self) -> NookDeviceVaultAccessState {
        match self.verified_at.kind() {
            NookDeviceAccessTextKind::Unknown => NookDeviceVaultAccessState::Unknown,
            NookDeviceAccessTextKind::Known => NookDeviceVaultAccessState::Verified,
        }
    }

    #[wasm_bindgen(getter, js_name = verifiedAt)]
    pub fn verified_at(&self) -> NookDeviceAccessText {
        self.verified_at.clone()
    }

    #[wasm_bindgen(getter, js_name = lastLocalUpdateAt)]
    pub fn last_local_update_at(&self) -> NookDeviceAccessText {
        self.last_local_update_at.clone()
    }
}

#[wasm_bindgen]
pub struct NookDeviceAccessSnapshotRequest {
    session_device_id: String,
    session_unlocked: nook_core::DeviceSessionLockState,
}

impl NookDeviceAccessSnapshotRequest {
    pub(crate) fn new(
        session_device_id: String,
        session_unlocked: nook_core::DeviceSessionLockState,
    ) -> Self {
        Self {
            session_device_id,
            session_unlocked,
        }
    }
}

#[wasm_bindgen]
impl NookDeviceAccessSnapshotRequest {
    /// Resolve the browser-backed projection without retaining a borrow of the
    /// live vault manager across `IndexedDB` work.
    pub async fn resolve(&self) -> Result<NookDeviceAccessSnapshot, crate::NookRejection> {
        NookDeviceAccessSnapshot::device_access_snapshot_for_session(
            BrowserDeviceAccessSnapshotForSession {
                session_device_id: &self.session_device_id,
                session_unlocked: self.session_unlocked,
            },
        )
        .await
        .map_err(Into::into)
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookDeviceAccessSnapshot {
    evidence: DeviceEvidence,
    keyring_state: nook_core::DeviceAccessKeyringState,
    vaults: Vec<NookDeviceVaultAccess>,
}

/// Named values required by `NookDeviceAccessSnapshot::device_access_snapshot_for_session`.
pub(crate) struct BrowserDeviceAccessSnapshotForSession<'a> {
    pub(crate) session_device_id: &'a str,
    pub(crate) session_unlocked: nook_core::DeviceSessionLockState,
}

/// Named values required by `NookDeviceAccessSnapshot::device_access_snapshot_for_session_with_protected`.
pub(crate) struct BrowserDeviceAccessSnapshotForSessionWithProtected<'a> {
    pub(crate) session_device_id: &'a str,
    pub(crate) session_unlocked: nook_core::DeviceSessionLockState,
    pub(crate) protected: ProtectedKeyringLookup,
}

#[wasm_bindgen]
impl NookDeviceAccessSnapshot {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn protection(&self) -> nook_core::DeviceAccessProtectionKind {
        match &self.evidence {
            DeviceEvidence::Missing => DeviceAccessProtectionKind::Missing,
            DeviceEvidence::Companion(_) => DeviceAccessProtectionKind::CompanionSession,
            DeviceEvidence::Local { protection, .. } => *protection,
        }
    }

    #[wasm_bindgen(getter, js_name = keyringState)]
    #[must_use]
    pub fn keyring_state(&self) -> nook_core::DeviceAccessKeyringState {
        self.keyring_state
    }

    #[wasm_bindgen(getter, js_name = deviceId)]
    pub fn device_id(&self) -> NookDeviceAccessText {
        match &self.evidence {
            DeviceEvidence::Missing => NookDeviceAccessText::UNKNOWN,
            DeviceEvidence::Companion(label) => label.clone(),
            DeviceEvidence::Local { app_id, .. } => app_id.clone().into(),
        }
    }

    #[wasm_bindgen(getter, js_name = credentialId)]
    pub fn credential_id(&self) -> NookDeviceAccessText {
        self.evidence.credential().into()
    }

    #[wasm_bindgen(getter, js_name = userHandleId)]
    pub fn user_handle_id(&self) -> NookDeviceAccessText {
        match &self.evidence {
            DeviceEvidence::Missing | DeviceEvidence::Companion(_) => NookDeviceAccessText::UNKNOWN,
            DeviceEvidence::Local { user_handle, .. } => user_handle.clone(),
        }
    }

    #[wasm_bindgen(getter, js_name = passkeyName)]
    pub fn passkey_name(&self) -> NookDeviceAccessText {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return NookDeviceAccessText::UNKNOWN;
        };
        profile.nook_name.clone().into()
    }

    #[wasm_bindgen(getter, js_name = providerLabel)]
    pub fn provider_label(&self) -> NookDeviceAccessText {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return NookDeviceAccessText::UNKNOWN;
        };
        profile.provider_label.clone().into()
    }

    #[wasm_bindgen(getter, js_name = createdAt)]
    pub fn created_at(&self) -> NookPasskeyTimestampEvidence {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return PasskeyCreatedAtEvidence::Unavailable.into();
        };
        profile.created_at.clone().into()
    }

    #[wasm_bindgen(getter, js_name = lastUsedAt)]
    pub fn last_used_at(&self) -> NookPasskeyTimestampEvidence {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return PasskeyLastUsedAtEvidence::Unavailable.into();
        };
        profile.last_used_at.clone().into()
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn attachment(&self) -> NookPasskeyAttachmentState {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return NookPasskeyAttachmentState::Unknown;
        };
        profile.observation.attachment.into()
    }

    #[wasm_bindgen]
    pub fn transports(&self) -> Vec<NookPasskeyTransport> {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return Vec::new();
        };
        profile
            .observation
            .transports
            .iter()
            .map(|&kind| NookPasskeyTransport { kind })
            .collect()
    }

    #[wasm_bindgen(getter, js_name = backupState)]
    #[must_use]
    pub fn backup_state(&self) -> NookPasskeyBackupState {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return NookPasskeyBackupState::Unknown;
        };
        profile.observation.backup_state.into()
    }

    #[wasm_bindgen(getter)]
    pub fn aaguid(&self) -> NookDeviceAccessText {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return NookDeviceAccessText::UNKNOWN;
        };
        match &profile.observation.aaguid {
            AuthenticatorGuidEvidence::Reported(guid) => guid.clone().into(),
            AuthenticatorGuidEvidence::NotReported => NookDeviceAccessText::UNKNOWN,
        }
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn keeper(&self) -> nook_core::PasskeyKeeperKind {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return nook_core::PasskeyKeeperKind::Unknown;
        };
        nook_core::PasskeyKeeperKind::classify(&profile.observation.aaguid)
    }

    #[wasm_bindgen(getter, js_name = observedBrowser)]
    #[must_use]
    pub fn observed_browser(&self) -> nook_core::PasskeyObservedBrowser {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return nook_core::PasskeyObservedBrowser::Unknown;
        };
        profile.observation.browser
    }

    #[wasm_bindgen(getter, js_name = observedPlatform)]
    #[must_use]
    pub fn observed_platform(&self) -> nook_core::PasskeyObservedPlatform {
        let CredentialEvidence::Matching { profile, .. } = self.evidence.credential() else {
            return nook_core::PasskeyObservedPlatform::Unknown;
        };
        profile.observation.platform
    }

    #[wasm_bindgen]
    pub fn vaults(&self) -> Vec<NookDeviceVaultAccess> {
        self.vaults.clone()
    }
}

impl NookDeviceAccessSnapshot {
    pub(crate) async fn device_access_snapshot_for_session(
        request: BrowserDeviceAccessSnapshotForSession<'_>,
    ) -> Result<NookDeviceAccessSnapshot, crate::NookError> {
        let BrowserDeviceAccessSnapshotForSession {
            session_device_id,
            session_unlocked,
        } = request;
        let session_device_id = session_device_id.trim();
        let protected = if session_device_id.is_empty() {
            NookDatabase::load_wrapped_device_identity().await?
        } else {
            NookDatabase::load_wrapped_device_identity_for_app_id(session_device_id).await?
        };
        NookDeviceAccessSnapshot::device_access_snapshot_for_session_with_protected(
            BrowserDeviceAccessSnapshotForSessionWithProtected {
                session_device_id,
                session_unlocked,
                protected,
            },
        )
        .await
    }
}

impl NookDeviceAccessSnapshot {
    pub(crate) async fn device_access_snapshot_for_session_with_protected(
        request: BrowserDeviceAccessSnapshotForSessionWithProtected<'_>,
    ) -> Result<NookDeviceAccessSnapshot, crate::NookError> {
        SessionAccess::from(request).resolve().await
    }
}

impl NookDeviceVaultAccess {
    pub(crate) async fn device_vault_access_for_keyring(
        request: BrowserDeviceVaultAccessForKeyring<'_>,
    ) -> Result<Vec<NookDeviceVaultAccess>, crate::NookError> {
        let BrowserDeviceVaultAccessForKeyring {
            keyring,
            local_app_ids,
            session_app_id,
        } = request;
        let mut profiles = Vec::new();
        for app_id in local_app_ids {
            if keyring.has_app_id(app_id) {
                profiles.push(LocalAccessProfile {
                    app_id: app_id.clone(),
                    verified_vaults: DeviceAccessProfileKey::for_app_id(app_id)
                        .await?
                        .load()
                        .await?
                        .verified_vaults,
                });
            }
        }
        if let Ok(session_app_id) = AppId::parse(session_app_id)
            && keyring.has_app_id(&session_app_id)
            && !local_app_ids.contains(&session_app_id)
        {
            profiles.push(LocalAccessProfile {
                app_id: session_app_id,
                verified_vaults: DeviceAccessProfileKey::companion()
                    .load()
                    .await?
                    .verified_vaults,
            });
        }
        Ok(NookDeviceVaultAccess::vault_access_rows(
            BrowserVaultAccessRows {
                registry: NookDatabase::list_vault_registry_entries().await?,
                profiles: &profiles,
                keyring: VaultAccessScope::Keyring(keyring),
            },
        ))
    }
}

impl NookDeviceVaultAccess {
    fn vault_access_rows(request: BrowserVaultAccessRows<'_>) -> Vec<NookDeviceVaultAccess> {
        let BrowserVaultAccessRows {
            registry,
            profiles,
            keyring,
        } = request;
        let mut vaults = Vec::new();
        for entry in registry {
            let store = StoreId::parse(&entry.store_id);
            if let VaultAccessScope::Keyring(record) = &keyring {
                let Ok(id) = &store else { continue };
                let true = record.owns_vault(id) else {
                    continue;
                };
            }
            let verified_at = match store {
                Err(_) => NookDeviceAccessText::UNKNOWN,
                Ok(store) => profiles
                    .iter()
                    .filter(|local| match &keyring {
                        VaultAccessScope::AllLocalVaults => true,
                        VaultAccessScope::Keyring(record) => record.has_app_id(&local.app_id),
                    })
                    .flat_map(|local| {
                        local.verified_vaults.iter().filter(|access| {
                            access.device_id == local.app_id && access.store_id == store
                        })
                    })
                    .map(|access| &access.verified_at)
                    .max()
                    .cloned()
                    .map_or(NookDeviceAccessText::UNKNOWN, NookDeviceAccessText::from),
            };
            vaults.push(NookDeviceVaultAccess {
                store_id: entry.store_id,
                label: entry.label,
                last_local_update_at: match entry.last_unlocked_at {
                    VaultUnlockHistory::NeverUnlocked => NookDeviceAccessText::UNKNOWN,
                    VaultUnlockHistory::Unlocked(timestamp) => timestamp.into(),
                },
                verified_at,
            });
        }
        vaults.sort_by(|left, right| left.label.cmp(&right.label));
        vaults
    }
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn set_device_access_passkey_provider_label(
    credential_fingerprint: String,
    label: String,
) -> Result<(), crate::NookRejection> {
    device_access::PasskeyProviderLabelUpdate {
        credential_fingerprint: &credential_fingerprint,
        label: &label,
    }
    .apply()
    .await
    .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{AppKey, DeviceAccessProfile, Keyring};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn scopes_verified_access_to_each_local_keyring_profile() -> anyhow::Result<()> {
        let personal_key = AppKey::generate()?;
        let work_key = AppKey::generate()?;
        let personal_store = StoreId::parse("store_abcdefghijk")?;
        let work_store = StoreId::parse("store_lmnopqrstuv")?;
        let mut personal =
            Keyring::create_with_app_key("Personal", &personal_key, MemberLabelState::Unnamed)?;
        let mut work = Keyring::create_with_app_key("Work", &work_key, MemberLabelState::Unnamed)?;
        let opened_keyring = personal
            .generate_vault_dek(personal_store.clone())
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        personal = opened_keyring.keyring;
        let opened_keyring = work
            .generate_vault_dek(work_store.clone())
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        work = opened_keyring.keyring;
        let mut personal_profile = DeviceAccessProfile::default();
        personal_profile = personal_profile.record_verified_vault_access(
            personal_key.app_id(),
            &personal_store,
            IsoTimestamp::from_trusted("2026-08-23T01:00:00.000Z".to_owned()),
        );
        let mut work_profile = DeviceAccessProfile::default();
        work_profile = work_profile.record_verified_vault_access(
            work_key.app_id(),
            &work_store,
            IsoTimestamp::from_trusted("2026-08-23T02:00:00.000Z".to_owned()),
        );
        let registry = vec![
            indexed_db::VaultRegistryEntry {
                store_id: "store_0123456789a".to_owned(),
                label: "Unrelated vault".to_owned(),
                last_unlocked_at: VaultUnlockHistory::NeverUnlocked,
            },
            indexed_db::VaultRegistryEntry {
                store_id: "store_abcdefghijk".to_owned(),
                label: "Personal vault".to_owned(),
                last_unlocked_at: VaultUnlockHistory::NeverUnlocked,
            },
            indexed_db::VaultRegistryEntry {
                store_id: "store_lmnopqrstuv".to_owned(),
                label: "Work vault".to_owned(),
                last_unlocked_at: VaultUnlockHistory::NeverUnlocked,
            },
        ];
        let profiles = vec![
            LocalAccessProfile {
                app_id: personal_key.app_id().clone(),
                verified_vaults: personal_profile.verified_vaults,
            },
            LocalAccessProfile {
                app_id: work_key.app_id().clone(),
                verified_vaults: work_profile.verified_vaults,
            },
        ];
        let personal_rows = NookDeviceVaultAccess::vault_access_rows(BrowserVaultAccessRows {
            registry: registry.clone(),
            profiles: &profiles,
            keyring: VaultAccessScope::Keyring(&personal),
        });
        let work_rows = NookDeviceVaultAccess::vault_access_rows(BrowserVaultAccessRows {
            registry,
            profiles: &profiles,
            keyring: VaultAccessScope::Keyring(&work),
        });

        let ([personal_row], [work_row]) = (personal_rows.as_slice(), work_rows.as_slice()) else {
            anyhow::bail!("exactly one access row per keyring must be present");
        };
        assert_eq!(StoreId::try_from(personal_row.store_id())?, personal_store);
        assert_eq!(
            personal_row.verified_at().kind(),
            NookDeviceAccessTextKind::Known
        );
        assert_eq!(StoreId::try_from(work_row.store_id())?, work_store);
        assert_eq!(
            work_row.verified_at().kind(),
            NookDeviceAccessTextKind::Known
        );
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::NookError;
    use nook_core::{AppKey, DeviceAccessKeyringState, Keyring};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn locked_session_keeps_its_keyring_evidence_after_another_tab_switches()
    -> Result<(), crate::NookError> {
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await?;
        let first_key =
            AppKey::generate().map_err(|error| NookError::Database(error.to_string()))?;
        let first_wrapped = NookDatabase::passkey_fixture(&first_key)?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &first_key,
            record: &first_wrapped,
            label: "Personal",
        })
        .await?;
        let second_key =
            AppKey::generate().map_err(|error| NookError::Database(error.to_string()))?;
        let second_wrapped = NookDatabase::passkey_fixture(&second_key)?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &second_key,
            record: &second_wrapped,
            label: "Work",
        })
        .await?;

        let snapshot = NookDeviceAccessSnapshot::device_access_snapshot_for_session(
            BrowserDeviceAccessSnapshotForSession {
                session_device_id: first_key.app_id().as_str(),
                session_unlocked: false.into(),
            },
        )
        .await
        .map_err(|error| NookError::Database(format!("{error:?}")))?;

        assert_eq!(
            snapshot.protection(),
            DeviceAccessProtectionKind::PasskeyAntiHacker
        );
        assert_eq!(snapshot.keyring_state(), DeviceAccessKeyringState::Locked);
        assert_eq!(
            snapshot
                .device_id()
                .value()
                .map_err(|error| NookError::Database(format!("{error:?}")))?,
            first_key.app_id().as_str()
        );

        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[wasm_bindgen_test]
    async fn companion_session_projects_verified_vault_evidence_from_its_profile()
    -> Result<(), crate::NookError> {
        NookDatabase::clear_vault_db().await?;
        let companion_key = AppKey::generate()?;
        let companion_id = companion_key.app_id().clone();
        let store_id = nook_core::StoreId::generate()?;
        let mut keyring =
            Keyring::create_with_app_key("Companion", &companion_key, MemberLabelState::Unnamed)
                .map_err(|error| NookError::Database(error.to_string()))?;
        let opened_keyring = keyring
            .generate_vault_dek(store_id.clone())
            .map_err(|error| NookError::Database(error.to_string()))?;
        keyring = opened_keyring.keyring;
        let snapshot = nook_core::VaultRecordSet::serialize_yaml_with_store(
            &[],
            nook_core::VaultStoreIdentityRef::Assigned(store_id.as_str()),
            nook_core::VaultVersionWrite::Initial,
        )?;
        NookDatabase::save_vault_blob(SaveVaultBlobRequest {
            store_id: store_id.as_str(),
            content: snapshot.as_str(),
        })
        .await?;
        device_access::VerifiedVaultAccessUpdate {
            device_id: &companion_id,
            store_id: &store_id,
        }
        .apply()
        .await?;

        let snapshot = NookDeviceAccessSnapshot::device_access_snapshot_for_session_with_protected(
            BrowserDeviceAccessSnapshotForSessionWithProtected {
                session_device_id: companion_id.as_str(),
                session_unlocked: true.into(),
                protected: ProtectedKeyringLookup::Unconfigured,
            },
        )
        .await
        .map_err(|error| NookError::Database(format!("{error:?}")))?;

        assert_eq!(
            snapshot.protection(),
            DeviceAccessProtectionKind::CompanionSession
        );
        let vault = snapshot
            .vaults()
            .into_iter()
            .find(|entry| entry.store_id() == store_id.as_str())
            .ok_or_else(|| NookError::Database("Companion vault is missing".to_owned()))?;
        assert_eq!(vault.access_state(), NookDeviceVaultAccessState::Verified);
        let keyring_vault = NookDeviceVaultAccess::device_vault_access_for_keyring(
            BrowserDeviceVaultAccessForKeyring {
                keyring: &keyring,
                local_app_ids: &[],
                session_app_id: companion_key.app_id().as_str(),
            },
        )
        .await
        .map_err(|error| NookError::Database(format!("{error:?}")))?
        .into_iter()
        .find(|entry| entry.store_id() == store_id.as_str())
        .ok_or_else(|| NookError::Database("Companion keyring vault is missing".to_owned()))?;
        assert_eq!(
            keyring_vault.access_state(),
            NookDeviceVaultAccessState::Verified
        );
        NookDatabase::clear_vault_db().await
    }

    #[wasm_bindgen_test]
    fn device_access_projection_wrappers_cover_unknown_and_known_states()
    -> Result<(), crate::NookRejection> {
        use crate::TypedInput;
        let unknown = NookDeviceAccessText::from(String::new());
        assert_eq!(unknown.kind(), NookDeviceAccessTextKind::Unknown);
        assert!(unknown.value().is_err());
        let known = NookDeviceAccessText::from("label".to_owned());
        assert_eq!(known.kind(), NookDeviceAccessTextKind::Known);
        assert_eq!(known.value()?, "label");

        let created_unknown =
            NookPasskeyTimestampEvidence::from(PasskeyCreatedAtEvidence::Unavailable);
        assert_eq!(
            created_unknown.kind(),
            NookPasskeyTimestampEvidenceKind::Unavailable
        );
        assert!(created_unknown.value().is_err());
        let timestamp =
            nook_core::IsoTimestamp::from_trusted("2026-09-01T00:00:00.000Z".to_owned());
        let created_known = NookPasskeyTimestampEvidence::from(PasskeyCreatedAtEvidence::Known {
            timestamp: timestamp.clone(),
        });
        assert_eq!(
            created_known.kind(),
            NookPasskeyTimestampEvidenceKind::Known
        );
        assert_eq!(created_known.value()?.decode()?, timestamp);
        let not_observed =
            NookPasskeyTimestampEvidence::from(PasskeyLastUsedAtEvidence::NotYetObserved);
        assert_eq!(
            not_observed.kind(),
            NookPasskeyTimestampEvidenceKind::NotYetObserved
        );
        assert!(not_observed.value().is_err());
        let unsorted = vec![
            indexed_db::VaultRegistryEntry {
                store_id: "invalid-store".into(),
                label: "Zulu".into(),
                last_unlocked_at: VaultUnlockHistory::NeverUnlocked,
            },
            indexed_db::VaultRegistryEntry {
                store_id: "invalid-store-2".into(),
                label: "Alpha".into(),
                last_unlocked_at: VaultUnlockHistory::Unlocked(timestamp),
            },
        ];
        let rows = NookDeviceVaultAccess::vault_access_rows(BrowserVaultAccessRows {
            registry: unsorted,
            profiles: &[],
            keyring: VaultAccessScope::AllLocalVaults,
        });
        let [alpha, zulu] = rows.as_slice() else {
            return Err(NookError::invariant("expected two registry rows").into());
        };
        assert_eq!(alpha.label(), "Alpha");
        assert_eq!(
            alpha.last_local_update_at().value()?,
            "2026-09-01T00:00:00.000Z"
        );
        assert_eq!(zulu.access_state(), NookDeviceVaultAccessState::Unknown);
        Ok(())
    }
}

/// Numeric WASM enums use a thin exported adapter for receiver behavior.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn device_access_credential_kind(
    protection: DeviceAccessProtectionKind,
) -> DeviceAccessCredentialKind {
    protection.credential_kind()
}
