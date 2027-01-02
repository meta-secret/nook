//! Open a single vault from the exact cloud location the person selected.

use crate::manager::ManagerError;
use crate::manager::NookVaultManager;
use crate::manager::verified_access::AccessProjection;
use crate::storage::event_db::{RemoteEventUnion, VaultEventPersistence};
use crate::storage::keyring::LocalKeyringSigner;
use crate::storage::opened_location::OpenedLocation;
use crate::{NookDatabase, NookError, NookRemoteSource, NookSecretPage, TypedInput};
use nook_core::{
    ActiveVaultScope, AppKey, AppKeyMembership, DeviceAuthorization, DeviceSigningPublicKey,
    EventGraph, EventGraphDeviceAccess, EventGraphDeviceAccessRequest, KeyEpoch,
    KeyringControlState, KeyringVaultDekLookup, LocalEventStore, LocalEventWrite, LocalRemoteUnion,
    MultiDeviceError, ProjectionEpoch, SecretTypeFilter, StoreId, VaultKeys, VaultProjection,
    VaultType,
};
use std::mem;
use wasm_bindgen::prelude::wasm_bindgen;

/// The vault log can admit a device independently of the owning keyring.
/// A keyring grant also has to match the epoch of the vault being opened.
enum ListedVaultGrant<'a> {
    Device(&'a VaultOpeningDevice<'a>),
    Keyring(SignedKeyringGrant<'a>),
}

struct ListedVaultOpening<'a> {
    grant: ListedVaultGrant<'a>,
    events: &'a [(nook_core::EventId, Vec<u8>)],
    page_limit: u32,
}

pub(super) enum ListedVaultEnrollment<'a> {
    Direct,
    Enroll(&'a AppKey),
}

struct OpenedListedVault<'a> {
    projection: VaultProjection,
    enrollment: ListedVaultEnrollment<'a>,
    page: NookSecretPage,
}

pub(super) enum DeviceGrant<'a> {
    Direct(AuthorizedOpening<'a>),
    NeedsKeyring(UnenrolledDevice<'a>),
}

pub(super) struct UnenrolledDevice<'a>(&'a VaultOpeningDevice<'a>);

pub(super) struct KeyringGrantLookup<'a> {
    pub(super) state: &'a KeyringControlState,
    pub(super) store_id: &'a StoreId,
}

/// The control log identifies the recipient, but its epoch must still match
/// the vault graph after any local and remote histories have been merged.
pub(super) struct SignedKeyringGrant<'a> {
    device: &'a VaultOpeningDevice<'a>,
    store_id: StoreId,
    epoch: nook_core::EventId,
    keys: VaultKeys,
}

pub(super) struct AuthorizedOpening<'a> {
    keys: VaultKeys,
    enrollment: ListedVaultEnrollment<'a>,
}

impl<'a> SignedKeyringGrant<'a> {
    pub(super) fn admit(
        self,
        projection: &VaultProjection,
    ) -> Result<AuthorizedOpening<'a>, NookError> {
        match &projection.epoch {
            ProjectionEpoch::Current(KeyEpoch(current))
                if projection.store_id == self.store_id && *current == self.epoch =>
            {
                Ok(AuthorizedOpening {
                    keys: self.keys,
                    enrollment: ListedVaultEnrollment::Enroll(self.device.app_key),
                })
            }
            ProjectionEpoch::BeforeGenesis | ProjectionEpoch::Current(_) => {
                Err(MultiDeviceError::KeyringEnrollmentRequired.into())
            }
        }
    }
}

impl<'a> AuthorizedOpening<'a> {
    pub(super) fn install(
        self,
        manager: &mut NookVaultManager,
    ) -> Result<ListedVaultEnrollment<'a>, NookError> {
        manager.apply_vault_keys(self.keys)?;
        Ok(self.enrollment)
    }
}

pub(super) struct VaultOpeningDevice<'a> {
    pub(super) app_key: &'a AppKey,
    pub(super) signing_key: DeviceSigningPublicKey,
}

impl VaultOpeningDevice<'_> {
    pub(super) fn device_grant(&self, graph: &EventGraph) -> Result<DeviceGrant<'_>, NookError> {
        if graph.classify_vault_architecture() == nook_core::EventGraphVaultArchitecture::Sentinel {
            return Err(MultiDeviceError::SentinelCeremonyRequired.into());
        }
        let roster = graph.authorized_roster()?;
        if roster.revoked.contains(self.app_key.app_id()) || graph.is_empty() {
            return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
        }
        let authorization = EventGraphDeviceAccess::from(graph).active_envelopes(
            &EventGraphDeviceAccessRequest {
                expected_device_id: self.app_key.app_id(),
                expected_public_key: &self.app_key.public_key(),
                expected_signing_public_key: &self.signing_key,
            },
        )?;
        match authorization {
            DeviceAuthorization::Granted(envelopes) => Ok(DeviceGrant::Direct(AuthorizedOpening {
                keys: VaultKeys {
                    secrets_key: self.app_key.decrypt_envelope(&envelopes.secrets_key)?,
                    members_key: self.app_key.decrypt_envelope(&envelopes.members_key)?,
                },
                enrollment: ListedVaultEnrollment::Direct,
            })),
            // An approval for another signer must never fall through to self-enrollment.
            DeviceAuthorization::NotGranted
                if roster
                    .members
                    .iter()
                    .any(|m| &m.device_id == self.app_key.app_id()) =>
            {
                Err(MultiDeviceError::KeyringEnrollmentRequired.into())
            }
            DeviceAuthorization::NotGranted => {
                Ok(DeviceGrant::NeedsKeyring(UnenrolledDevice(self)))
            }
        }
    }
}

impl<'a> UnenrolledDevice<'a> {
    async fn keyring_grant(
        self,
        location: &OpenedLocation<'_>,
        store_id: &StoreId,
    ) -> Result<ListedVaultGrant<'a>, NookError> {
        let directory = NookDatabase::load_keyring_directory().await?;
        let AppKeyMembership::Enrolled(id) = directory.keyring_for_app_key(self.0.app_key)? else {
            return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
        };
        // The directory identifies the unlocked installation. A remote-only
        // vault can be absent from that cache. Its signed control log below
        // proves ownership, current membership, and the recipient's epoch.
        let events = location.keyring_events(&id).await?;
        if events.is_empty() {
            return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
        }
        let log = NookDatabase::load_keyring_log(&id)
            .await?
            .union_storage_bytes(&events)
            .map_err(|rejection| rejection.cause)?;
        let state = KeyringControlState::project(&log)?;
        self.signed_keyring_grant(&KeyringGrantLookup {
            state: &state,
            store_id,
        })
        .map(ListedVaultGrant::Keyring)
    }

    pub(super) fn signed_keyring_grant(
        self,
        lookup: &KeyringGrantLookup<'_>,
    ) -> Result<SignedKeyringGrant<'a>, NookError> {
        let KeyringGrantLookup { state, store_id } = *lookup;
        let device = self.0;
        let (member, _) = state
            .app_members()
            .find(|(member, _)| &member.keys.app_id == device.app_key.app_id())
            .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
        if member.keys.encryption_public_key != device.app_key.public_key()
            || member.keys.signing_public_key != device.signing_key
        {
            return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
        }
        let vault = state
            .vault(store_id)
            .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
        let KeyringVaultDekLookup::Granted(dek) = vault.current_dek_for(device.app_key.app_id())
        else {
            return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
        };
        Ok(SignedKeyringGrant {
            device,
            store_id: store_id.clone(),
            epoch: vault.current_key_epoch.clone(),
            keys: VaultKeys {
                secrets_key: device
                    .app_key
                    .decrypt_envelope(&dek.secrets_key_ciphertext)?,
                members_key: device
                    .app_key
                    .decrypt_envelope(&dek.members_key_ciphertext)?,
            },
        })
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Open the selected provider's encrypted vault for this unlocked device.
    /// An individual vault grant does not enroll the device into the owner's keyring.
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the page limit through a JavaScript Number scalar"
        )
    )]
    pub async fn open_listed_vault(
        &mut self,
        source: &tsify::Ts<NookRemoteSource>,
        store_id: &str,
        page_limit: u32,
    ) -> Result<NookSecretPage, crate::NookRejection> {
        let app_key = self.unlocked_app_key()?;
        let store_id = StoreId::parse(store_id)?;
        let source = source.decode()?;
        let location = source.open().await?;
        let events = location.listed_vault_events(&store_id).await?;
        let mut candidate = Self::new();
        candidate.application = self.application;
        let signer = LocalKeyringSigner { app_key: &app_key }
            .load_protected()
            .await?;
        let signing_key = DeviceSigningPublicKey::from(signer.identity());
        candidate.use_unlocked_app_key(&app_key, signing_key.clone());
        let device = VaultOpeningDevice {
            app_key: &app_key,
            signing_key,
        };
        let events = events
            .into_iter()
            .map(|LocalEventWrite { event_id, bytes }| (event_id, bytes))
            .collect::<Vec<_>>();
        let remote = LocalEventStore::new()
            .union_remote(LocalRemoteUnion {
                remote_events: &events,
                store_id: store_id.as_str(),
            })
            .map_err(|rejection| rejection.cause)?;
        let graph = remote.store.load_graph(store_id.as_str())?;
        let grant = match device.device_grant(&graph)? {
            DeviceGrant::Direct(_) => ListedVaultGrant::Device(&device),
            DeviceGrant::NeedsKeyring(unenrolled) => {
                unenrolled.keyring_grant(&location, &store_id).await?
            }
        };

        candidate.vault.store_id = store_id.to_string();
        let events = events
            .into_iter()
            .map(|(id, bytes)| (id, bytes.into()))
            .collect::<Vec<_>>();
        let previous = NookDatabase::get_active_vault_id().await?;
        let page = match candidate
            .open_listed_events(ListedVaultOpening {
                grant,
                events: &events,
                page_limit,
            })
            .await
        {
            Ok(page) => page,
            Err(error) => {
                let restored = async {
                    if NookDatabase::get_active_vault_id().await?
                        != ActiveVaultScope::StoreId(store_id.to_string())
                    {
                        return Ok(());
                    }
                    match previous {
                        ActiveVaultScope::StoreId(previous_id) => {
                            NookDatabase::set_active_vault_id(&previous_id).await
                        }
                        ActiveVaultScope::Unselected => NookDatabase::clear_active_vault_id().await,
                    }
                }
                .await;
                return Err(match restored {
                    Ok(()) => error,
                    Err(restore) => ManagerError::ListedVaultRestore {
                        restore: Box::new(restore),
                        opening: Box::new(error),
                    }
                    .into(),
                }
                .into());
            }
        };
        self.reset_vault_session();
        mem::swap(&mut self.vault, &mut candidate.vault);
        mem::swap(&mut self.event_log, &mut candidate.event_log);
        mem::swap(&mut self.storage, &mut candidate.storage);
        drop(self.status.tx.send("READY".to_owned()));
        Ok(page)
    }
}

impl NookVaultManager {
    async fn open_listed_events(
        &mut self,
        request: ListedVaultOpening<'_>,
    ) -> Result<NookSecretPage, NookError> {
        let ListedVaultOpening {
            grant,
            events,
            page_limit,
        } = request;
        let device = match &grant {
            ListedVaultGrant::Device(device) => *device,
            ListedVaultGrant::Keyring(signed) => signed.device,
        };
        let store_id = self.vault.store_id.clone();
        let (
            heads,
            OpenedListedVault {
                projection,
                enrollment,
                page,
            },
        ) = VaultEventPersistence::from(store_id.as_str())
            .union_for_vault_open(RemoteEventUnion { events }, |graph| {
                let projection = VaultProjection::from_graph(graph, &store_id)?;
                let direct = device.device_grant(graph)?;
                let opening = match (direct, grant) {
                    (DeviceGrant::Direct(opening), _) => opening,
                    (DeviceGrant::NeedsKeyring(_), ListedVaultGrant::Keyring(signed)) => {
                        signed.admit(&projection)?
                    }
                    (DeviceGrant::NeedsKeyring(_), ListedVaultGrant::Device(_)) => {
                        return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
                    }
                };
                let enrollment = opening.install(self)?;
                self.apply_loaded_event_projection(graph)?;
                self.application
                    .validate_session_access(self.vault.architecture.vault_type)?;
                if self.vault.architecture.vault_type == VaultType::Sentinel {
                    return Err(MultiDeviceError::SentinelCeremonyRequired.into());
                }
                if let ListedVaultEnrollment::Enroll(app) = &enrollment
                    && self.vault.meta.joins.contains_key(app.app_id())
                {
                    return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
                }
                let page = NookSecretPage::try_from(self.query_secret_page(
                    "",
                    SecretTypeFilter::All,
                    0,
                    page_limit,
                )?)?;
                Ok(OpenedListedVault {
                    projection,
                    enrollment,
                    page,
                })
            })
            .await?;
        self.event_log.heads = heads;
        self.activate_event_log_mode().await?;
        self.persist_projected_key_epoch(&projection).await?;
        if let ListedVaultEnrollment::Enroll(app) = enrollment {
            let records = self.stored_records_snapshot()?;
            self.persist_self_enrolled_membership(&records, app).await?;
        }
        self.persist_opened_access(AccessProjection::Connect(device.app_key))
            .await?
            .record()
            .await;
        Ok(page)
    }
}
