//! Local identity-directory persistence, independent of vault `store_id`.
pub(crate) use crate::storage::indexed_db::StoredStringRecord;
pub(crate) use nook_core::AppKeyIdentityMembership;
pub(crate) use nook_core::LocalIdentityProtection;
pub(crate) use nook_core::MemberLabelState;

use super::identity_log::IdentityLogRead;
use super::indexed_db::MembershipTransaction;
#[cfg(test)]
pub(crate) use crate::IdbPutStringRequest;
pub(crate) use crate::NookDatabase;
use crate::NookError;
use nook_auth2::IdentityDirectoryV1;
use nook_core::{
    AppId, AppKey, IdentityControlState, IdentityDirectory, IdentityId, IdentitySelection,
    MultiDeviceError, ReplicatedIdentityMembership, ReplicatedIdentityStanding,
    ReplicatedMembershipRequest,
};
use nook_core::{
    DirectoryMemberSigningUpdate, DirectoryOwnedVaultOpening, IdentityCreation,
    IdentityMemberSigningUpdate, IdentityVaultKeyOpening,
};
use nook_core::{Refusal, WrappedDeviceIdentity};
use rexie::TransactionMode;
mod join_reservation;
pub(crate) use join_reservation::JoinReservation;
mod lookup;
mod marker;
mod pending_genesis_store;
mod transition_context;
pub(crate) use lookup::{
    ProtectedIdentityLookup, ProtectedLocalIdentity, SelectedIdentityRecord,
    StoredIdentityProtection, StoredIdentityRecord,
};
pub(crate) use transition_context::PreviousLocalSelection;
mod genesis_cleanup;
mod keyring;
pub(crate) use keyring::LOCAL_IDENTITY_KEYRING_KEY;
mod reconciliation;
pub(crate) use reconciliation::VerifiedPreviousEpoch;
mod recovery;
pub(crate) mod simple_genesis;
pub(crate) use genesis_cleanup::SimpleGenesisCompletion;
pub(crate) use keyring::{
    ApprovedIdentityJoin, KeyringDbRebindLocalIdentity, KeyringDbSaveAddedPasskeyIdentity,
    LocalIdentitySigner, MemberSigner, ProtectedLocalIdentitySave,
};

/// Named values required by `NookDatabase::local_keyring_entry_for_app_id_from_store`.
pub(crate) struct IdentityDbLocalKeyringEntryForAppIdFromStore<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) app_id: &'a AppId,
}

/// Resolve the current signed membership for this app and identity.
pub(crate) struct ReplicatedIdentityDirectoryWrite<'a> {
    pub(crate) identity_id: &'a IdentityId,
    pub(crate) app_key: &'a AppKey,
}

/// Named values required by `NookDatabase::write_identity_directory`.
pub(crate) struct IdentityDbWriteIdentityDirectory<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) directory: &'a IdentityDirectory,
}

/// Named values required by `NookDatabase::save_protected_local_identity`.
#[cfg(test)]
pub(crate) struct IdentityDbSaveProtectedLocalIdentity<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) record: &'a nook_core::WrappedDeviceIdentity,
    pub(crate) label: &'a str,
}

/// Named values required by `NookDatabase::save_new_protected_local_identity`.
#[cfg(test)]
pub(crate) struct IdentityDbSaveNewProtectedLocalIdentity<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) record: &'a nook_core::WrappedDeviceIdentity,
    pub(crate) label: &'a str,
}

/// Which local identity a protected app key is saved under.
#[derive(Clone, Copy)]
pub(crate) enum ProtectedIdentityTarget<'a> {
    /// The identity the app key already belongs to, or the first one here.
    Existing,
    /// A new identity created for it.
    New(NewIdentityScope<'a>),
}

#[derive(Clone, Copy)]
pub(crate) enum NewIdentityScope<'a> {
    BesideApplicant(&'a AppId),
    Additional,
    FirstInvitedDevice,
}

/// Named values required by `NookDatabase::save_protected_member`.
pub(crate) struct IdentityDbSaveProtectedMember<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) record: &'a nook_core::WrappedDeviceIdentity,
    pub(crate) label: &'a str,
    pub(crate) signer: MemberSigner<'a>,
    pub(crate) target: ProtectedIdentityTarget<'a>,
}

/// Named values required by `NookDatabase::set_identity_member_signing_public_key`.
pub(crate) struct IdentityDbSetIdentityMemberSigningPublicKey<'a> {
    pub(crate) identity_id: &'a nook_core::IdentityId,
    pub(crate) app_id: &'a AppId,
    pub(crate) signing_public_key: &'a nook_core::DeviceSigningPublicKey,
}

/// Named values required by `NookDatabase::ensure_local_identity_for_app_key`.
pub(crate) struct IdentityDbEnsureLocalIdentityForAppKey<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) label: &'a str,
}

/// Named values required by `NookDatabase::ensure_local_identity_in_directory`.
pub(crate) struct IdentityDbEnsureLocalIdentityInDirectory<'a> {
    pub(crate) directory: IdentityDirectory,
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) label: &'a str,
    pub(crate) allow_peer_only_bootstrap: bool,
}

mod directory_write;
pub(crate) use directory_write::IdentityDirectoryWrite;

/// Named values required by `NookDatabase::generate_vault_dek_for_identity`.
pub(crate) struct IdentityDbGenerateVaultDekForIdentity<'a> {
    pub(crate) identity_id: &'a nook_core::IdentityId,
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) store_id: nook_core::StoreId,
}

pub(crate) use reconciliation::{
    IdentityReconciliationStore, PendingIdentityReconciliation, PendingIdentityRotation,
    ReconciliationIntent,
};
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
pub(crate) use recovery::PENDING_LOCAL_IDENTITY_RECOVERY_CLEANUP_KEY;
pub(crate) use recovery::{
    LocalIdentityRecovery, LocalIdentityRecoveryRequest, RecoveryTarget, RetiredInstallation,
};
pub(crate) use simple_genesis::PENDING_SIMPLE_GENESIS_KEY;
pub(crate) use simple_genesis::{
    OrdinarySimpleGenesisRequest, PendingSimpleGenesis, SimpleGenesisEventInput,
    SimpleGenesisProgress,
};

pub(super) const IDENTITY_DIRECTORY_KEY: &str = IdentityDirectoryV1::STORAGE_KEY;
const RETIRED_APP_IDS_KEY: &str = "retired_app_ids_v1";

impl NookDatabase {
    pub(crate) fn map_domain_error(error: MultiDeviceError) -> NookError {
        NookError::from(error)
    }
}

impl NookDatabase {
    pub(crate) async fn load_identity_directory() -> Result<IdentityDirectory, NookError> {
        match NookDatabase::idb_get_string(IDENTITY_DIRECTORY_KEY).await? {
            StoredStringRecord::MissingKey => Ok(IdentityDirectory::empty()),
            StoredStringRecord::Stored(raw) => NookDatabase::decode_directory_value(&raw),
        }
    }
}

impl NookDatabase {
    fn decode_directory_value(raw: &str) -> Result<IdentityDirectory, NookError> {
        let directory = IdentityDirectoryV1::decode(raw).map_err(|_| {
            NookError::IndexedDb("Identity directory decode error: invalid record.".into())
        })?;
        directory
            .into_validated()
            .map_err(NookDatabase::map_domain_error)
    }
}

impl NookDatabase {
    pub(super) async fn load_directory_for_write(
        store: &rexie::Store,
    ) -> Result<IdentityDirectory, NookError> {
        let current_id = serde_wasm_bindgen::to_value(IDENTITY_DIRECTORY_KEY).map_err(|error| {
            NookError::IndexedDb(format!("Identity update key error: {error:?}"))
        })?;
        let current = store.get(current_id).await.map_err(|error| {
            NookError::IndexedDb(format!("Identity update read error: {error:?}"))
        })?;
        let Some(value) = current.filter(|value| !value.is_undefined() && !value.is_null()) else {
            return Ok(IdentityDirectory::empty());
        };
        let raw: String = serde_wasm_bindgen::from_value(value).map_err(|error| {
            NookError::IndexedDb(format!("Identity update value error: {error:?}"))
        })?;
        NookDatabase::decode_directory_value(&raw)
    }
}

impl NookDatabase {
    async fn load_retired_app_ids(store: &rexie::Store) -> Result<Vec<AppId>, NookError> {
        let key = serde_wasm_bindgen::to_value(RETIRED_APP_IDS_KEY).map_err(|error| {
            NookError::IndexedDb(format!("Retired app IDs key error: {error:?}"))
        })?;
        let Some(value) = store
            .get(key)
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("Retired app IDs read error: {error:?}"))
            })?
            .filter(|value| !value.is_undefined() && !value.is_null())
        else {
            return Ok(Vec::new());
        };
        let raw: String = serde_wasm_bindgen::from_value(value).map_err(|error| {
            NookError::IndexedDb(format!("Retired app IDs value error: {error:?}"))
        })?;
        serde_json::from_str(&raw)
            .map_err(|error| NookError::IndexedDb(format!("Retired app IDs decode error: {error}")))
    }
}

impl NookDatabase {
    async fn write_identity_directory(
        request: IdentityDbWriteIdentityDirectory<'_>,
    ) -> Result<(), NookError> {
        let IdentityDbWriteIdentityDirectory { store, directory } = request;
        directory
            .validate()
            .map_err(NookDatabase::map_domain_error)?;
        let current_id = serde_wasm_bindgen::to_value(IDENTITY_DIRECTORY_KEY).map_err(|error| {
            NookError::IndexedDb(format!("Identity update key error: {error:?}"))
        })?;
        let encoded = IdentityDirectoryV1::encode(directory).map_err(|error| {
            NookError::IndexedDb(format!("Identity directory encode error: {error}"))
        })?;
        let encoded = serde_wasm_bindgen::to_value(&encoded).map_err(|error| {
            NookError::IndexedDb(format!("Identity update value error: {error:?}"))
        })?;
        store
            .put(&encoded, Some(&current_id))
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("Identity directory write error: {error:?}"))
            })?;
        Ok(())
    }
}

impl NookDatabase {
    /// Read the public name, membership and grants from one transaction.
    /// A concurrent log write can revoke access while a provider pull waits.
    pub(crate) async fn apply_replicated_identity_directory(
        request: ReplicatedIdentityDirectoryWrite<'_>,
    ) -> Result<(), NookError> {
        let ReplicatedIdentityDirectoryWrite {
            identity_id,
            app_key,
        } = request;
        let rexie = Self::open_nook_database().await?;
        let transaction = MembershipTransaction::new(&rexie)?;
        let vault = &transaction.vault;
        let events = &transaction.events;
        let log = Self::load_identity_log_from_store(IdentityLogRead {
            store: events,
            identity_id,
        })
        .await?;
        let latest = IdentityControlState::project(&log)?;
        match ReplicatedIdentityStanding::of(&latest, app_key.app_id()) {
            ReplicatedIdentityStanding::PendingJoin | ReplicatedIdentityStanding::NotListed => {
                return transaction.finish(Ok(Vec::new())).await;
            }
            ReplicatedIdentityStanding::ActiveMember | ReplicatedIdentityStanding::Revoked => {}
        }
        let membership = ReplicatedMembershipRequest {
            state: &latest,
            app_key,
        }
        .project()
        .map_err(Self::map_domain_error)?;
        let directory = Self::load_directory_for_write(vault).await?;
        let removed = membership.locally_owned_removals(&directory, identity_id);
        let directory = directory
            .apply_replicated_membership(&ReplicatedIdentityMembership {
                identity_id,
                app_key,
                members: membership.members,
                revoked: membership.revoked,
                own_grants: membership.own_grants,
                public_name: &latest.public_name,
                removed_vaults: membership.removed_vaults,
            })
            .map_err(|rejected| Self::map_domain_error(rejected.into_cause()))?;
        let publication = Self::write_identity_directory(IdentityDbWriteIdentityDirectory {
            store: vault,
            directory: &directory,
        })
        .await
        .map(|()| removed);
        transaction.finish(publication).await
    }
}

impl NookDatabase {
    pub(crate) async fn update_identity_directory<F, T>(update: F) -> Result<T, NookError>
    where
        F: FnOnce(IdentityDirectory) -> Result<IdentityDirectoryWrite<T>, NookError>,
    {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(format!("Identity update error: {error:?}")))?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Identity update store error: {error:?}"))
        })?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let IdentityDirectoryWrite { directory, value } = update(directory)?;
        NookDatabase::write_identity_directory(IdentityDbWriteIdentityDirectory {
            store: &store,
            directory: &directory,
        })
        .await?;
        transaction.done().await.map_err(|error| {
            NookError::IndexedDb(format!("Identity update completion error: {error:?}"))
        })?;
        Ok(value)
    }
}

impl NookDatabase {
    #[cfg(test)]
    pub(crate) async fn save_protected_local_identity(
        request: IdentityDbSaveProtectedLocalIdentity<'_>,
    ) -> Result<ProtectedLocalIdentitySave, NookError> {
        let IdentityDbSaveProtectedLocalIdentity {
            app_key,
            record,
            label,
        } = request;
        NookDatabase::save_legacy_member_fixture(IdentityDbSaveProtectedMember {
            app_key,
            record,
            label,
            signer: MemberSigner::Installation,
            target: ProtectedIdentityTarget::Existing,
        })
        .await
    }

    /// Test fixture: protect an app key as a new local identity with an
    /// installation signer.
    #[cfg(test)]
    pub(crate) async fn save_new_protected_local_identity(
        request: IdentityDbSaveNewProtectedLocalIdentity<'_>,
    ) -> Result<ProtectedLocalIdentitySave, NookError> {
        let IdentityDbSaveNewProtectedLocalIdentity {
            app_key,
            record,
            label,
        } = request;
        NookDatabase::save_legacy_member_fixture(IdentityDbSaveProtectedMember {
            app_key,
            record,
            label,
            signer: MemberSigner::Installation,
            target: ProtectedIdentityTarget::New(NewIdentityScope::Additional),
        })
        .await
    }

    /// Protect an app key under a local identity with the member signer the
    /// request names, in one transaction.
    pub(crate) async fn save_protected_member(
        request: IdentityDbSaveProtectedMember<'_>,
    ) -> Result<ProtectedLocalIdentitySave, NookError> {
        Self::require_passkey_protection(request.record)?;
        Self::persist_protected_member(request).await
    }

    fn require_passkey_protection(record: &WrappedDeviceIdentity) -> Result<(), NookError> {
        match record {
            WrappedDeviceIdentity::PasskeyDerived(_)
            | WrappedDeviceIdentity::PasskeyWrappedLocal(_) => Ok(()),
            WrappedDeviceIdentity::Pin(_) => Err(NookError::Refusal(
                Refusal::DeviceProtectionAuthorizationRequired,
            )),
        }
    }

    /// Reconstruct a protected installation that predates passkey-only provisioning.
    #[cfg(test)]
    pub(crate) async fn save_legacy_member_fixture(
        request: IdentityDbSaveProtectedMember<'_>,
    ) -> Result<ProtectedLocalIdentitySave, NookError> {
        Self::persist_protected_member(request).await
    }

    async fn persist_protected_member(
        request: IdentityDbSaveProtectedMember<'_>,
    ) -> Result<ProtectedLocalIdentitySave, NookError> {
        let IdentityDbSaveProtectedMember {
            app_key,
            record,
            label,
            signer,
            target,
        } = request;
        let context = match target {
            ProtectedIdentityTarget::Existing => "Identity setup",
            ProtectedIdentityTarget::New(_) => "Identity creation",
        };
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(format!("{context} error: {error:?}")))?;
        let store = transaction
            .store("vault")
            .map_err(|error| NookError::IndexedDb(format!("{context} store error: {error:?}")))?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let publication = keyring::ProtectedIdentityPublication {
            store: &store,
            directory,
            app_key,
            wrapped_app_key: record,
            label,
        };
        let identity = match target {
            ProtectedIdentityTarget::Existing => publication.save_existing(signer).await,
            ProtectedIdentityTarget::New(scope) => publication.save_new(signer, scope).await,
        };
        if identity.is_err() {
            drop(transaction.abort().await);
            return identity;
        }
        if !transaction
            .done()
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("{context} completion error: {error:?}"))
            })?
            .is_committed()
        {
            return Err(NookError::IndexedDb(format!("{context} was aborted.")));
        }
        identity
    }
}

impl NookDatabase {
    pub(crate) async fn set_identity_member_signing_public_key(
        request: IdentityDbSetIdentityMemberSigningPublicKey<'_>,
    ) -> Result<(), NookError> {
        let IdentityDbSetIdentityMemberSigningPublicKey {
            identity_id,
            app_id,
            signing_public_key,
        } = request;
        let identity_id = identity_id.clone();
        let app_id = app_id.clone();
        let signing_public_key = signing_public_key.clone();
        NookDatabase::update_identity_directory(move |directory| {
            directory
                .set_member_signing_public_key(DirectoryMemberSigningUpdate {
                    identity_id: &identity_id,
                    member: IdentityMemberSigningUpdate {
                        app_id: &app_id,
                        signing_public_key: &signing_public_key,
                    },
                })
                .map(IdentityDirectoryWrite::from)
                .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))
        })
        .await
    }
}

/// Resolve the identity owned by the current app key.
///
/// This preserves the legacy single-installation bootstrap. New cross-installation
/// membership uses the explicit enrollment flow rather than this compatibility path.
/// Persisted selection is only a default for a new browser session; an already-open
/// manager remains bound to its own app key when another tab changes that selection.
impl NookDatabase {
    pub(crate) async fn ensure_local_identity_for_app_key(
        request: IdentityDbEnsureLocalIdentityForAppKey<'_>,
    ) -> Result<nook_core::IdentityRecord, NookError> {
        let IdentityDbEnsureLocalIdentityForAppKey { app_key, label } = request;
        let app_key = app_key.clone();
        let label = label.to_owned();
        NookDatabase::update_identity_directory(move |directory| {
            NookDatabase::ensure_local_identity_in_directory(
                IdentityDbEnsureLocalIdentityInDirectory {
                    directory,
                    app_key: &app_key,
                    label: &label,
                    allow_peer_only_bootstrap: false,
                },
            )
        })
        .await
    }
}

impl NookDatabase {
    fn ensure_local_identity_in_directory(
        request: IdentityDbEnsureLocalIdentityInDirectory<'_>,
    ) -> Result<IdentityDirectoryWrite<nook_core::IdentityRecord>, NookError> {
        let IdentityDbEnsureLocalIdentityInDirectory {
            mut directory,
            app_key,
            label,
            allow_peer_only_bootstrap,
        } = request;
        let identity_id = match directory
            .identity_for_app_key(app_key)
            .map_err(NookDatabase::map_domain_error)?
        {
            AppKeyIdentityMembership::Enrolled(identity_id) => identity_id,
            AppKeyIdentityMembership::Unenrolled
                if directory.identities().is_empty() || allow_peer_only_bootstrap =>
            {
                let resolved_identity = directory
                    .create_identity(IdentityCreation {
                        label,
                        app_key,
                        member_label: MemberLabelState::Unnamed,
                    })
                    .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
                directory = resolved_identity.directory;
                resolved_identity.identity_id
            }
            AppKeyIdentityMembership::Unenrolled => {
                return Err(NookError::from(
                    MultiDeviceError::IdentityEnrollmentRequired,
                ));
            }
        };
        let value = directory
            .identities()
            .iter()
            .find(|identity| identity.identity_id == identity_id)
            .cloned()
            .ok_or_else(|| {
                NookError::MultiDevice(MultiDeviceError::IdentityNotFound {
                    identity_id: identity_id.to_string(),
                })
            })?;
        Ok(IdentityDirectoryWrite { directory, value })
    }
}

/// Associate a legacy vault with an identity without guessing from active selection.
pub(crate) struct LegacyVaultIdentityInput<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) store_id: &'a nook_core::StoreId,
    pub(crate) secrets_envelope: nook_core::AgeArmoredCiphertext,
    pub(crate) members_envelope: nook_core::AgeArmoredCiphertext,
    pub(crate) key_epoch: nook_core::IdentityVaultDekEpoch,
    pub(crate) verified_previous_key_epoch: reconciliation::VerifiedPreviousEpoch,
    pub(crate) committed_event_ids: Vec<nook_core::IdentityVaultEventId>,
    pub(crate) checkpoint_ancestors: Vec<nook_core::IdentityVaultEventId>,
    pub(crate) authorized_auth_ids: Vec<nook_core::AuthKeyId>,
    pub(crate) label: &'a str,
}

impl NookDatabase {
    pub(crate) async fn ensure_identity_from_legacy_vault(
        input: LegacyVaultIdentityInput<'_>,
    ) -> Result<nook_core::IdentityRecord, NookError> {
        input.reconcile().await
    }
}

impl NookDatabase {
    pub(crate) async fn generate_vault_dek_for_identity(
        request: IdentityDbGenerateVaultDekForIdentity<'_>,
    ) -> Result<nook_core::VaultKeys, NookError> {
        let IdentityDbGenerateVaultDekForIdentity {
            identity_id,
            app_key,
            store_id,
        } = request;
        let identity_id = identity_id.clone();
        let app_key = app_key.clone();
        NookDatabase::update_identity_directory(move |directory| {
            directory
                .open_or_generate_vault_dek_for_identity(DirectoryOwnedVaultOpening {
                    identity_id: &identity_id,
                    vault: IdentityVaultKeyOpening {
                        app_key: &app_key,
                        store_id,
                    },
                })
                .map(IdentityDirectoryWrite::from)
                .map_err(|rejected| NookError::from(rejected.into_cause()))
        })
        .await
    }
}

#[cfg(test)]
impl NookDatabase {
    pub(crate) async fn clear_identity_directory_for_test() -> Result<(), NookError> {
        NookDatabase::clear_vault_db().await
    }
}

pub(crate) use keyring::{
    KeyringDbEntryForAppIdFromStore, KeyringDbKeyringDeleteKey, KeyringDbKeyringReadString,
    KeyringDbLoadKeyringForStore, KeyringDbValidateKeyringDirectoryBinding, KeyringDbWriteKeyring,
};

#[cfg(test)]
mod tests {

    use crate::storage::identity_record::IdentityDirectoryWrite;

    use nook_core::IdentityCreation;
    use nook_core::{AppKey, IdentityDirectory, IdentitySelection};

    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[test]
    fn directory_decode_error_does_not_echo_stored_fields() {
        let invalid = r#"{"private-field":"private-value"}"#;
        assert!(matches!(
            NookDatabase::decode_directory_value(invalid),
            Err(NookError::IndexedDb(message))
                if message == "Identity directory decode error: invalid record."
        ));
    }

    #[wasm_bindgen_test]
    async fn existing_app_key_resolution_ignores_another_tabs_selection() -> Result<(), NookError> {
        NookDatabase::clear_identity_directory_for_test().await?;
        let first_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let first = NookDatabase::ensure_local_identity_for_app_key(
            IdentityDbEnsureLocalIdentityForAppKey {
                app_key: &first_key,
                label: "Personal",
            },
        )
        .await?;
        let second_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let second_id = NookDatabase::update_identity_directory(move |directory| {
            directory
                .create_identity(IdentityCreation {
                    label: "Work",
                    app_key: &second_key,
                    member_label: MemberLabelState::Unnamed,
                })
                .map(IdentityDirectoryWrite::from)
                .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))
        })
        .await?;

        let resolved = NookDatabase::ensure_local_identity_for_app_key(
            IdentityDbEnsureLocalIdentityForAppKey {
                app_key: &first_key,
                label: "Ignored",
            },
        )
        .await?;

        assert_eq!(resolved.identity_id, first.identity_id);
        assert_eq!(
            NookDatabase::load_identity_directory().await?.selection(),
            &IdentitySelection::Selected(second_id),
        );
        NookDatabase::clear_identity_directory_for_test().await
    }

    #[wasm_bindgen_test]
    async fn valid_directory_ignores_malformed_pending_genesis_marker() -> Result<(), NookError> {
        NookDatabase::clear_identity_directory_for_test().await?;
        let app_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let mut directory = IdentityDirectory::empty();
        let resolved_identity = directory
            .create_identity(IdentityCreation {
                label: "Personal",
                app_key: &app_key,
                member_label: MemberLabelState::Unnamed,
            })
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        directory = resolved_identity.directory;
        let identity_id = resolved_identity.identity_id;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: IDENTITY_DIRECTORY_KEY,
            value: &serde_json::to_string(&directory)
                .map_err(|error| NookError::IndexedDb(error.to_string()))?,
        })
        .await?;
        let malformed_marker = "{\"futureFormat\":true}";
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: PENDING_SIMPLE_GENESIS_KEY,
            value: malformed_marker,
        })
        .await?;

        let loaded = NookDatabase::load_identity_directory().await?;

        assert_eq!(
            loaded
                .selected()
                .map_err(NookDatabase::map_domain_error)?
                .identity_id,
            identity_id
        );
        assert_eq!(
            NookDatabase::idb_get_string(PENDING_SIMPLE_GENESIS_KEY).await?,
            StoredStringRecord::Stored((malformed_marker).to_owned())
        );
        NookDatabase::clear_identity_directory_for_test().await
    }
}
