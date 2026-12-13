//! Commit a verified provider membership and its local protection together.
//! The separate invitation bind has no provider log and stays independent.

use super::{KeyringTransitionAdmission, LocalKeyStoreDbLoadForStore, LocalKeyStoreDbWrite};
use crate::storage::indexed_db::MembershipTransaction;
use crate::storage::keyring_log::{KeyringLogRead, KeyringLogWrite};
use crate::{KeyringDbWriteKeyringDirectory, NookDatabase, NookError};
use nook_core::{
    AdoptedKeyringLabel, AppKey, EventStorageBytes, KeyringControlState, KeyringId,
    KeyringInvitationBinding, KeyringJoinCompletion, KeyringJoinCompletionPlan, KeyringPublicName,
    LocalKeyringLog, ReplicatedKeyringAdoption, ReplicatedKeyringMembership,
    ReplicatedMembershipRequest, SigningIdentity, StoreId,
};
use rexie::Store;

pub(crate) struct ApprovedKeyringJoin<'a> {
    pub(crate) binding: KeyringInvitationBinding,
    pub(crate) keyring_id: &'a KeyringId,
    pub(crate) app_key: &'a AppKey,
    pub(crate) events: &'a [EventStorageBytes],
    pub(crate) label: AdoptedKeyringLabel<'a>,
}

impl ApprovedKeyringJoin<'_> {
    pub(crate) async fn commit(self) -> Result<(), NookError> {
        let db = NookDatabase::open_nook_database().await?;
        let transaction = MembershipTransaction::new(&db)?;
        let result = self.publish(&transaction.vault, &transaction.events).await;
        transaction.finish(result).await
    }

    async fn local_log(events: &Store, local_id: &KeyringId) -> Result<LocalKeyringLog, NookError> {
        Ok(
            if NookDatabase::read_keyring_index(events, local_id)
                .await?
                .is_empty()
            {
                LocalKeyringLog::Empty
            } else {
                LocalKeyringLog::Replicated
            },
        )
    }

    async fn publish(self, vault: &Store, events: &Store) -> Result<Vec<StoreId>, NookError> {
        KeyringTransitionAdmission { store: vault }.check().await?;
        let directory = NookDatabase::load_directory_for_write(vault).await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: vault,
            directory: &directory,
        })
        .await?;
        let local_id = match &self.binding {
            KeyringInvitationBinding::Adopt { local_keyring_id } => local_keyring_id,
            KeyringInvitationBinding::AlreadyBound => self.keyring_id,
        };
        let seed = key_store
            .entry(local_id)
            .require_protected()?
            .open_signing_seed(self.app_key)?;
        let signer = SigningIdentity::from_seed_hex_stored(seed.as_str())?;
        drop(seed);
        let local_log = Self::local_log(events, local_id).await?;
        // A concurrent sync may have brought in a revocation after discovery.
        let log = NookDatabase::load_keyring_log_from_store(KeyringLogRead {
            store: events,
            keyring_id: self.keyring_id,
        })
        .await?
        .union_storage_bytes(self.events)
        .map_err(|rejection| rejection.cause)?;
        let state = KeyringControlState::project(&log)?;
        let completion = KeyringJoinCompletion {
            directory: &directory,
            app_key: self.app_key,
            signer: &signer,
            state: &state,
            local_log,
        };
        if completion.plan()? != KeyringJoinCompletionPlan::Join(self.binding.clone()) {
            return Err(NookError::Database(
                "The keyring changed during setup.".to_owned(),
            ));
        }
        let membership = ReplicatedMembershipRequest {
            state: &state,
            app_key: self.app_key,
        }
        .project()?;
        let removed = membership.locally_owned_removals(&directory, self.keyring_id);
        let (directory, key_store) = match self.binding {
            KeyringInvitationBinding::AlreadyBound => (directory, key_store),
            KeyringInvitationBinding::Adopt { local_keyring_id } => {
                let directory = directory
                    .adopt_replicated_keyring(&ReplicatedKeyringAdoption {
                        local_keyring_id: &local_keyring_id,
                        replicated_keyring_id: self.keyring_id,
                        label: match &state.public_name {
                            KeyringPublicName::Published(name) => {
                                AdoptedKeyringLabel::Published(name)
                            }
                            KeyringPublicName::Unpublished => self.label,
                        },
                    })
                    .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
                let key_store = key_store
                    .rebind_keyring(&local_keyring_id, self.keyring_id)
                    .map_err(|rejected| NookDatabase::map_domain_error(rejected.cause))?;
                (directory, key_store)
            }
        };
        let directory = directory
            .apply_replicated_membership(&ReplicatedKeyringMembership {
                keyring_id: self.keyring_id,
                app_key: self.app_key,
                members: membership.members,
                revoked: membership.revoked,
                own_grants: membership.own_grants,
                public_name: &state.public_name,
                removed_vaults: membership.removed_vaults,
            })
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        let bytes = log.storage_bytes()?;
        NookDatabase::put_keyring_events(
            events,
            KeyringLogWrite {
                keyring_id: self.keyring_id,
                events: &bytes,
            },
        )
        .await?;
        NookDatabase::write_keyring_directory(KeyringDbWriteKeyringDirectory {
            store: vault,
            directory: &directory,
        })
        .await?;
        NookDatabase::write_local_key_store(LocalKeyStoreDbWrite {
            store: vault,
            key_store,
        })
        .await?;
        Ok(removed)
    }
}
