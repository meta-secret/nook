//! Open a single vault from the exact cloud location the person selected.

use crate::manager::NookVaultManager;
use crate::manager::verified_access::VerifiedVaultAccessFlow;
use crate::storage::event_db::{RemoteEventUnion, VaultEventPersistence};
use crate::storage::identity_record::StoredIdentityProtection;
use crate::storage::opened_location::OpenedLocation;
use crate::{NookDatabase, NookError, NookRemoteSource, NookSecretPage, TypedInput};
use nook_core::{
    ActiveVaultScope, AppKey, AppKeyIdentityMembership, DeviceAuthorization,
    DeviceSigningPublicKey, EventGraph, EventGraphDeviceAccess, EventGraphDeviceAccessRequest,
    IdentityControlState, IdentityVaultDekLookup, KeyEpoch, LocalEventStore, LocalEventWrite,
    LocalRemoteUnion, MultiDeviceError, ProjectionEpoch, SecretTypeFilter, StoreId, VaultKeys,
    VaultProjection, VaultType,
};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

/// The vault log can admit a device independently of the owning identity.
/// An identity grant also has to match the epoch of the vault being opened.
enum ListedVaultGrant {
    Device,
    Identity {
        epoch: nook_core::EventId,
        keys: VaultKeys,
    },
}

struct ListedVaultDevice<'a> {
    app_key: &'a AppKey,
    signing_key: DeviceSigningPublicKey,
}

impl ListedVaultDevice<'_> {
    fn device_grant(&self, graph: &EventGraph) -> Result<Option<VaultKeys>, NookError> {
        let roster = graph.authorized_roster()?;
        if roster.revoked.contains(self.app_key.app_id()) || graph.is_empty() {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }
        let authorization = EventGraphDeviceAccess::new(graph).active_envelopes(
            &EventGraphDeviceAccessRequest {
                expected_device_id: self.app_key.app_id(),
                expected_public_key: &self.app_key.public_key(),
                expected_signing_public_key: &self.signing_key,
            },
        )?;
        match authorization {
            DeviceAuthorization::Granted(envelopes) => Ok(Some(VaultKeys {
                secrets_key: self.app_key.decrypt_envelope(&envelopes.secrets_key)?,
                members_key: self.app_key.decrypt_envelope(&envelopes.members_key)?,
            })),
            // An approval for another signer must never fall through to self-enrollment.
            DeviceAuthorization::NotGranted
                if roster
                    .members
                    .iter()
                    .any(|m| &m.device_id == self.app_key.app_id()) =>
            {
                Err(MultiDeviceError::IdentityEnrollmentRequired.into())
            }
            DeviceAuthorization::NotGranted => Ok(None),
        }
    }

    async fn identity_grant(
        &self,
        location: &OpenedLocation<'_>,
        store_id: &StoreId,
    ) -> Result<ListedVaultGrant, NookError> {
        let directory = NookDatabase::load_identity_directory().await?;
        let AppKeyIdentityMembership::Enrolled(id) =
            directory.identity_for_app_key(self.app_key)?
        else {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        };
        if !directory
            .identities()
            .iter()
            .any(|record| record.identity_id == id && record.owns_vault(store_id))
        {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }
        let events = location.identity_events(&id).await?;
        if events.is_empty() {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }
        let log = NookDatabase::load_identity_log(&id)
            .await?
            .union_storage_bytes(&events)
            .map_err(|rejection| rejection.cause)?;
        let state = IdentityControlState::project(&log)?;
        let member = state
            .member(self.app_key.app_id())
            .ok_or(MultiDeviceError::IdentityEnrollmentRequired)?;
        if member.keys.encryption_public_key != self.app_key.public_key()
            || member.keys.signing_public_key != self.signing_key
        {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }
        let vault = state
            .vault(store_id)
            .ok_or(MultiDeviceError::IdentityEnrollmentRequired)?;
        let IdentityVaultDekLookup::Granted(dek) = vault.current_dek_for(self.app_key.app_id())
        else {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        };
        Ok(ListedVaultGrant::Identity {
            epoch: vault.current_key_epoch.clone(),
            keys: VaultKeys {
                secrets_key: self.app_key.decrypt_envelope(&dek.secrets_key_ciphertext)?,
                members_key: self.app_key.decrypt_envelope(&dek.members_key_ciphertext)?,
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
    ) -> Result<NookSecretPage, JsError> {
        let app_key = self.unlocked_app_key()?;
        let store_id = StoreId::parse(store_id)?;
        let source = source.decode()?;
        let location = source.open().await?;
        let events = location.listed_vault_events(&store_id).await?;
        let mut candidate = Self::new();
        candidate.application = self.application;
        let seed = match NookDatabase::load_entry_for_app_id(app_key.app_id()).await? {
            StoredIdentityProtection::Protected(entry) => {
                entry.open_signing_seed(&app_key)?.into_inner()
            }
            StoredIdentityProtection::Unprotected => match NookDatabase::load_signing_seed().await?
            {
                nook_core::StoredSigningSeed::Stored(seed) => seed,
                nook_core::StoredSigningSeed::Missing
                    if !self.event_log.signing_seed.is_empty() =>
                {
                    self.event_log.signing_seed.clone()
                }
                nook_core::StoredSigningSeed::Missing => {
                    return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
                }
            },
        };
        candidate.use_unlocked_app_key(&app_key, seed);
        let signing_key =
            nook_core::SigningIdentity::from_seed_hex_stored(&candidate.event_log.signing_seed)?
                .public_key();
        let device = ListedVaultDevice {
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
            Some(_) => ListedVaultGrant::Device,
            None => device.identity_grant(&location, &store_id).await?,
        };

        candidate.vault.store_id = store_id.to_string();
        let events = events
            .into_iter()
            .map(|(id, bytes)| (id, bytes.into()))
            .collect::<Vec<_>>();
        let previous = NookDatabase::get_active_vault_id().await?;
        let page = match candidate
            .open_listed_events(&events, &device, grant, page_limit)
            .await
        {
            Ok(page) => page,
            Err(error) => {
                if NookDatabase::get_active_vault_id().await?
                    == ActiveVaultScope::StoreId(store_id.to_string())
                {
                    match previous {
                        ActiveVaultScope::StoreId(previous_id) => {
                            NookDatabase::set_active_vault_id(&previous_id).await?
                        }
                        ActiveVaultScope::Unselected => {
                            NookDatabase::clear_active_vault_id().await?
                        }
                    }
                }
                return Err(error.into());
            }
        };
        self.reset_vault_session();
        std::mem::swap(&mut self.vault, &mut candidate.vault);
        std::mem::swap(&mut self.event_log, &mut candidate.event_log);
        std::mem::swap(&mut self.storage, &mut candidate.storage);
        drop(self.status.tx.send("READY".to_owned()));
        Ok(page)
    }
}

impl NookVaultManager {
    async fn open_listed_events(
        &mut self,
        events: &[(nook_core::EventId, Vec<u8>)],
        device: &ListedVaultDevice<'_>,
        grant: ListedVaultGrant,
        page_limit: u32,
    ) -> Result<NookSecretPage, NookError> {
        let store_id = self.vault.store_id.clone();
        let (heads, (projection, self_enroll)) = VaultEventPersistence::new(&store_id)
            .union_for_vault_open(RemoteEventUnion { events }, |graph| {
                let projection = VaultProjection::from_graph(graph, &store_id)?;
                let direct = device.device_grant(graph)?;
                let (keys, self_enroll) = match (direct, grant) {
                    (Some(keys), _) => (keys, false),
                    (None, ListedVaultGrant::Identity { epoch, keys })
                        if matches!(&projection.epoch, ProjectionEpoch::Current(KeyEpoch(current)) if *current == epoch) =>
                    {
                        (keys, true)
                    }
                    _ => return Err(MultiDeviceError::IdentityEnrollmentRequired.into()),
                };
                self.apply_vault_keys(keys.secrets_key.as_str(), keys.members_key.as_str())?;
                self.apply_loaded_event_projection(graph)?;
                self.application
                    .validate_session_access(self.vault.architecture.vault_type)?;
                if self.vault.architecture.vault_type == VaultType::Sentinel {
                    return Err(MultiDeviceError::SentinelCeremonyRequired.into());
                }
                if self_enroll && self.vault.meta.joins.contains_key(device.app_key.app_id()) {
                    return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
                }
                Ok((projection, self_enroll.then_some(keys)))
            })
            .await?;
        self.event_log.heads = heads;
        self.activate_event_log_mode().await?;
        self.persist_projected_key_epoch(&projection).await?;
        if let Some(keys) = self_enroll {
            let records = self.vault.meta.to_stored_records();
            self.persist_self_enrolled_membership(&records, device.app_key, &keys)
                .await?;
        }
        let page = NookSecretPage::from_core(self.query_secret_page(
            "",
            SecretTypeFilter::All,
            0,
            page_limit,
        )?)?;
        self.persist_projection_cache().await?;
        self.purge_legacy_plaintext_search_catalog().await?;
        VerifiedVaultAccessFlow::Connect
            .complete(Ok(page), device.app_key.device_id(), &store_id)
            .await
    }
}
