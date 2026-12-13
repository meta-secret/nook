//! Commit a verified provider membership and its local protection together.
//! The separate invitation bind has no provider log and stays independent.

use super::{IdentityTransitionAdmission, KeyringDbLoadKeyringForStore, KeyringDbWriteKeyring};
use crate::storage::identity_log::{IdentityLogRead, IdentityLogWrite};
use crate::storage::indexed_db::MembershipTransaction;
use crate::{IdentityDbWriteIdentityDirectory, NookDatabase, NookError};
use nook_core::{
    AdoptedIdentityLabel, AppKey, EventStorageBytes, IdentityControlState, IdentityId,
    IdentityInvitationBinding, IdentityJoinCompletion, IdentityJoinCompletionPlan,
    IdentityPublicName, LocalIdentityLog, ReplicatedIdentityAdoption, ReplicatedIdentityMembership,
    ReplicatedMembershipRequest, SigningIdentity, StoreId,
};
use rexie::Store;

pub(crate) struct ApprovedIdentityJoin<'a> {
    pub(crate) binding: IdentityInvitationBinding,
    pub(crate) identity_id: &'a IdentityId,
    pub(crate) app_key: &'a AppKey,
    pub(crate) events: &'a [EventStorageBytes],
    pub(crate) label: AdoptedIdentityLabel<'a>,
}

impl ApprovedIdentityJoin<'_> {
    pub(crate) async fn commit(self) -> Result<(), NookError> {
        let db = NookDatabase::open_nook_database().await?;
        let transaction = MembershipTransaction::new(&db)?;
        let result = self.publish(&transaction.vault, &transaction.events).await;
        transaction.finish(result).await
    }

    async fn local_log(
        events: &Store,
        local_id: &IdentityId,
    ) -> Result<LocalIdentityLog, NookError> {
        Ok(
            if NookDatabase::read_identity_index(events, local_id)
                .await?
                .is_empty()
            {
                LocalIdentityLog::Empty
            } else {
                LocalIdentityLog::Replicated
            },
        )
    }

    async fn publish(self, vault: &Store, events: &Store) -> Result<Vec<StoreId>, NookError> {
        IdentityTransitionAdmission { store: vault }.check().await?;
        let directory = NookDatabase::load_directory_for_write(vault).await?;
        let keyring = NookDatabase::load_keyring_for_store(KeyringDbLoadKeyringForStore {
            store: vault,
            directory: &directory,
        })
        .await?;
        let local_id = match &self.binding {
            IdentityInvitationBinding::Adopt { local_identity_id } => local_identity_id,
            IdentityInvitationBinding::AlreadyBound => self.identity_id,
        };
        let seed = keyring
            .entry(local_id)
            .require_protected()?
            .open_signing_seed(self.app_key)?;
        let signer = SigningIdentity::from_seed_hex_stored(seed.as_str())?;
        drop(seed);
        let local_log = Self::local_log(events, local_id).await?;
        // A concurrent sync may have brought in a revocation after discovery.
        let log = NookDatabase::load_identity_log_from_store(IdentityLogRead {
            store: events,
            identity_id: self.identity_id,
        })
        .await?
        .union_storage_bytes(self.events)
        .map_err(|rejection| rejection.cause)?;
        let state = IdentityControlState::project(&log)?;
        let completion = IdentityJoinCompletion {
            directory: &directory,
            app_key: self.app_key,
            signer: &signer,
            state: &state,
            local_log,
        };
        if completion.plan()? != IdentityJoinCompletionPlan::Join(self.binding.clone()) {
            return Err(NookError::Database(
                "The identity changed during setup.".to_owned(),
            ));
        }
        let membership = ReplicatedMembershipRequest {
            state: &state,
            app_key: self.app_key,
        }
        .project()?;
        let removed = membership.locally_owned_removals(&directory, self.identity_id);
        let (directory, keyring) = match self.binding {
            IdentityInvitationBinding::AlreadyBound => (directory, keyring),
            IdentityInvitationBinding::Adopt { local_identity_id } => {
                let directory = directory
                    .adopt_replicated_identity(&ReplicatedIdentityAdoption {
                        local_identity_id: &local_identity_id,
                        replicated_identity_id: self.identity_id,
                        label: match &state.public_name {
                            IdentityPublicName::Published(name) => {
                                AdoptedIdentityLabel::Published(name)
                            }
                            IdentityPublicName::Unpublished => self.label,
                        },
                    })
                    .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
                let keyring = keyring
                    .rebind_identity(&local_identity_id, self.identity_id)
                    .map_err(|rejected| NookDatabase::map_domain_error(rejected.cause))?;
                (directory, keyring)
            }
        };
        let directory = directory
            .apply_replicated_membership(&ReplicatedIdentityMembership {
                identity_id: self.identity_id,
                app_key: self.app_key,
                members: membership.members,
                revoked: membership.revoked,
                own_grants: membership.own_grants,
                public_name: &state.public_name,
                removed_vaults: membership.removed_vaults,
            })
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        let bytes = log.storage_bytes()?;
        NookDatabase::put_identity_events(
            events,
            IdentityLogWrite {
                identity_id: self.identity_id,
                events: &bytes,
            },
        )
        .await?;
        NookDatabase::write_identity_directory(IdentityDbWriteIdentityDirectory {
            store: vault,
            directory: &directory,
        })
        .await?;
        NookDatabase::write_keyring(KeyringDbWriteKeyring {
            store: vault,
            keyring,
        })
        .await?;
        Ok(removed)
    }
}
