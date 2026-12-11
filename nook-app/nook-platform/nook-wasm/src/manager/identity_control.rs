//! Identity-level device onboarding and sync-provider mounts.
//!
//! The replicated identity control log is the membership authority. This
//! manager signs identity events with the installation's event signer, stores
//! them in `nook_db.events`, unions them with every identity mount, and caches
//! the resulting membership and this installation's DEK grants in the local
//! identity directory.

mod app_addition;
mod connection;
mod invite;
mod join_request;
mod listed_vault;
mod local_folder_log;
mod log_creation;
mod membership;
mod passkey_addition;
mod provider_share;
mod provider_union;
mod recovery_passphrase;
mod vault_access;
mod vault_names;
mod vault_removal;

use crate::{TypedInput, TypedOutput};
use nook_core::{
    AppKey, AppKeyIdentityMembership, AuthProvidersSnapshot, IdentityControlOperation,
    IdentityControlSnapshot, IdentityControlSnapshotRequest, IdentityControlState,
    IdentityEventInsertStatus, IdentityEventSigning, IdentityId, IdentityMemberKeys, IsoTimestamp,
    MemberLabel, MemberLabelState, StorageConnection, StorageMode,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

use super::NookVaultManager;
use crate::storage::identity_log::IdentityLogWrite;
use crate::storage::identity_record::ReplicatedIdentityDirectoryWrite;
use crate::{NookDatabase, NookError};

/// Events moved between this installation and one identity mount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookIdentityLogSyncOutcome {
    pub pulled_new_events: bool,
    pub pushed_new_events: bool,
}

impl NookVaultManager {
    /// The unlocked app key, or the localized authorization-required error.
    pub(in crate::manager) fn unlocked_app_key(&self) -> Result<AppKey, NookError> {
        if self.device.identity_private_key.is_empty() {
            return Err(NookError::Refusal(
                nook_core::Refusal::DeviceProtectionAuthorizationRequired,
            ));
        }
        self.device_identity()
    }
}

impl NookVaultManager {
    pub(in crate::manager) async fn current_identity_id(
        app_key: &AppKey,
    ) -> Result<IdentityId, NookError> {
        match NookDatabase::load_identity_directory()
            .await?
            .identity_for_app_key(app_key)
            .map_err(NookDatabase::map_domain_error)?
        {
            AppKeyIdentityMembership::Enrolled(identity_id) => Ok(identity_id),
            AppKeyIdentityMembership::Unenrolled => Err(NookError::Precondition(
                nook_core::EnginePrecondition::ProtectedIdentityMissing,
            )),
        }
    }

    /// The public member tuple this installation publishes in its identity.
    pub(in crate::manager) async fn own_identity_member_keys(
        &mut self,
        app_key: &AppKey,
    ) -> Result<IdentityMemberKeys, NookError> {
        let signing = self.ensure_signing_identity().await?;
        let directory = NookDatabase::load_identity_directory().await?;
        let label = directory
            .identities()
            .iter()
            .flat_map(|identity| identity.members.iter())
            .find(|member| &member.app_id == app_key.app_id())
            .map(|member| match &member.label {
                MemberLabelState::Named(label) => label.clone(),
                MemberLabelState::Unnamed => String::new(),
            })
            .unwrap_or_default();
        Ok(IdentityMemberKeys {
            app_id: app_key.app_id().clone(),
            encryption_public_key: app_key.public_key(),
            signing_public_key: signing.public_key(),
            label: MemberLabel::from_trusted(label),
        })
    }

    pub(in crate::manager) fn identity_event_time() -> Result<IsoTimestamp, NookError> {
        IsoTimestamp::parse(&crate::BrowserTimestamp::now().into_iso_string()).map_err(Into::into)
    }

    /// Sign operations as this installation and persist the event locally.
    /// The event must apply: an unauthorized append is an error, never a
    /// silently quarantined local write.
    pub(in crate::manager) async fn append_identity_operations(
        &mut self,
        operations: Vec<IdentityControlOperation>,
    ) -> Result<IdentityControlState, NookError> {
        let app_key = self.unlocked_app_key()?;
        let identity_id = Self::current_identity_id(&app_key).await?;
        let log = NookDatabase::load_identity_log(&identity_id).await?;
        let signing = self.ensure_signing_identity().await?;
        let created_at = Self::identity_event_time()?;
        let event = log.build_append(
            operations,
            &IdentityEventSigning {
                signing_key: signing.signing_key(),
                created_at: &created_at,
            },
        )?;
        let event_id = event.id()?;
        let bytes = event.serialize_storage_yaml()?;
        let inserted = log.insert(event).map_err(|rejection| rejection.cause)?;
        if inserted.status != IdentityEventInsertStatus::Applied {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::IdentityEventNotApplied,
            ));
        }
        NookDatabase::save_identity_events(IdentityLogWrite {
            identity_id: &identity_id,
            events: &[(event_id, bytes)],
        })
        .await?;
        let state = IdentityControlState::project(&inserted.log)?;
        Self::apply_identity_state_locally(&app_key, &state).await?;
        Ok(state)
    }

    /// Cache an active member's replicated membership and own DEK grants in
    /// the local directory. A pending or unlisted installation has nothing to
    /// cache; a revoked one is reported.
    pub(in crate::manager) async fn apply_identity_state_locally(
        app_key: &AppKey,
        state: &IdentityControlState,
    ) -> Result<(), NookError> {
        NookDatabase::apply_replicated_identity_directory(ReplicatedIdentityDirectoryWrite {
            identity_id: &state.identity_id,
            app_key,
        })
        .await
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Union the current identity's control log with one identity mount and
    /// cache the result locally.
    #[wasm_bindgen]
    pub async fn sync_identity_log_with_provider(
        &mut self,
        connection: &tsify::Ts<crate::NookStorageConnection>,
    ) -> Result<tsify::Ts<NookIdentityLogSyncOutcome>, crate::NookRejection> {
        let connection = connection.decode()?;
        let app_key = self.unlocked_app_key()?;
        let identity_id = Self::current_identity_id(&app_key).await?;
        let restore_local = self.storage.mode() == StorageMode::Local;
        let result = async {
            self.prepare_storage_preserving_vault_metadata(&connection)
                .await?;
            let (log, outcome) = self
                .union_identity_log_with_current_provider(&identity_id)
                .await?;
            if !log.is_empty() {
                let state = IdentityControlState::project(&log)?;
                Self::apply_identity_state_locally(&app_key, &state).await?;
            }
            Ok::<_, NookError>(outcome)
        }
        .await;
        if restore_local {
            self.prepare_storage_preserving_vault_metadata(&StorageConnection::Local)
                .await?;
        }
        Ok(result?.encode()?)
    }

    /// The current identity as the Devices and Sync pages present it.
    #[wasm_bindgen]
    pub async fn identity_control_snapshot(
        &mut self,
        snapshot: &tsify::Ts<AuthProvidersSnapshot>,
    ) -> Result<tsify::Ts<IdentityControlSnapshot>, crate::NookRejection> {
        let providers = snapshot.decode()?.providers;
        let snapshot = self.current_identity_snapshot(&providers).await?;
        Ok(snapshot.encode()?)
    }
}

impl NookVaultManager {
    /// Project the current identity's log for this installation.
    pub(in crate::manager) async fn current_identity_snapshot(
        &self,
        providers: &[nook_core::StorageProvider],
    ) -> Result<IdentityControlSnapshot, NookError> {
        let app_key = self.unlocked_app_key()?;
        let identity_id = Self::current_identity_id(&app_key).await?;
        let log = NookDatabase::load_identity_log(&identity_id).await?;
        let identity_label = NookDatabase::load_identity_directory()
            .await?
            .identities()
            .iter()
            .find(|record| record.identity_id == identity_id)
            .map(|record| record.label.clone())
            .unwrap_or_default();
        Ok(if log.is_empty() {
            IdentityControlSnapshot::not_replicated(&identity_id, &identity_label)
        } else {
            IdentityControlSnapshot::project(&IdentityControlSnapshotRequest {
                state: &IdentityControlState::project(&log)?,
                identity_label: &identity_label,
                current_app_id: app_key.app_id(),
                providers,
            })
        })
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::invite::InviteJoinOperation;
    use super::log_creation::NookIdentityLogEnsureOutcome;
    use super::*;
    use crate::test_fixtures::WasmFixture;
    use crate::{NookEnrollmentIssueInput, NookEnrollmentProvider};
    use nook_core::{
        ActiveVaultScope, CheckedEnrollmentEnvelope, EnrollmentInvite, SigningIdentity,
        StorageProvider, StoredProvider,
    };
    use nook_core::{InviteGrant, MessageKey};
    use nook_i18n::keys;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    const LOCAL_GRANT: InviteGrant = InviteGrant::ProviderKey {
        provider: StorageMode::Local,
    };
    const INVITE_PASSPHRASE: &str = "invite passphrase";

    /// An installation that is not yet part of the founder's identity.
    struct Joiner {
        app: AppKey,
        signer: SigningIdentity,
    }

    impl Joiner {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                app: AppKey::generate()?,
                signer: SigningIdentity::generate()?.0,
            })
        }

        /// Start a distinct protected installation with the same signed history
        /// it would receive from the identity's cloud.
        async fn fresh_manager_at(identity_id: &IdentityId) -> anyhow::Result<NookVaultManager> {
            let events = NookDatabase::load_identity_log(identity_id)
                .await?
                .storage_bytes()?;
            let mut manager = NookVaultManager::new();
            WasmFixture::js(manager.delete_local_browser_data().await)?;
            WasmFixture::js(
                manager
                    .finish_pin_device_protection("joiner pin".to_owned())
                    .await,
            )?;
            WasmFixture::js(
                manager
                    .bind_local_identity_to_invitation(
                        identity_id.as_str().to_owned(),
                        "Work".to_owned(),
                    )
                    .await,
            )?;
            NookDatabase::save_identity_events(IdentityLogWrite {
                identity_id,
                events: &events,
            })
            .await?;
            Ok(manager)
        }

        /// Sign this installation into the founder's local log with an
        /// invite, as a union with a mount would deliver it.
        async fn join_with_invite(
            &self,
            identity_id: &IdentityId,
            invite: &EnrollmentInvite,
        ) -> anyhow::Result<()> {
            let log = NookDatabase::load_identity_log(identity_id).await?;
            let at = IsoTimestamp::from_trusted("2026-10-13T00:00:00Z".to_owned());
            let operation = InviteJoinOperation {
                identity_id,
                invite,
                member: &IdentityMemberKeys {
                    app_id: self.app.app_id().clone(),
                    encryption_public_key: self.app.public_key(),
                    signing_public_key: self.signer.public_key(),
                    label: MemberLabel::from_trusted(String::new()),
                },
            }
            .operation()
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
            let event = log.build_append(
                vec![operation],
                &IdentityEventSigning {
                    signing_key: self.signer.signing_key(),
                    created_at: &at,
                },
            )?;
            NookDatabase::save_identity_events(IdentityLogWrite {
                identity_id,
                events: &[(event.id()?, event.serialize_storage_yaml()?)],
            })
            .await?;
            Ok(())
        }
    }

    /// A PIN-protected installation with one local vault.
    struct Founder {
        manager: NookVaultManager,
    }

    impl Founder {
        async fn new(pin: &str) -> anyhow::Result<Self> {
            let mut manager = NookVaultManager::new();
            WasmFixture::js(manager.delete_local_browser_data().await)?;
            WasmFixture::js(manager.finish_pin_device_protection(pin.to_owned()).await)?;
            WasmFixture::js(
                manager
                    .connect_fresh(&StorageConnection::Local.encode()?)
                    .await,
            )?;
            Ok(Self { manager })
        }

        fn store_id(&self) -> String {
            self.manager.vault.store_id.clone()
        }

        fn providers() -> anyhow::Result<tsify::Ts<AuthProvidersSnapshot>> {
            let row =
                WasmFixture::github_row("github-personal", "github_pat_fixture", "owner/personal")?;
            Ok(AuthProvidersSnapshot {
                providers: vec![row],
                active_vault_store_id: ActiveVaultScope::Unselected,
            }
            .encode()?)
        }

        fn issue_input(identity_id: &IdentityId) -> anyhow::Result<NookEnrollmentIssueInput> {
            WasmFixture::js(NookEnrollmentIssueInput::for_identity(
                vec![NookEnrollmentProvider::local()],
                identity_id.as_str().to_owned(),
                "Work".to_owned(),
                "entry-1".to_owned(),
                "2026-10-13T00:00:00Z".to_owned(),
            ))
        }

        async fn issue_code(&mut self, identity_id: &IdentityId) -> anyhow::Result<String> {
            let input = Self::issue_input(identity_id)?;
            WasmFixture::js(
                self.manager
                    .issue_identity_invite_code(&input, INVITE_PASSPHRASE.to_owned())
                    .await,
            )
        }

        async fn expired_code(&mut self, identity_id: &IdentityId) -> anyhow::Result<String> {
            let invite = EnrollmentInvite {
                invite_id: nook_core::IdentityInviteId::generate()?,
                signing_seed: nook_core::InviteSigningSeed::generate()?,
                vaults: Vec::new(),
            };
            let expired = nook_core::IdentityInviteIssue {
                invite_id: &invite.invite_id,
                invite_key: &invite.signing_seed.signing_key()?,
                expires_at: &IsoTimestamp::parse("2000-01-01T00:00:00Z")?,
            }
            .operation();
            self.manager
                .append_identity_operations(vec![expired])
                .await?;
            Ok(nook_core::EnrollmentIssuance {
                input: &Self::issue_input(identity_id)?.to_core(invite)?,
                password: INVITE_PASSPHRASE,
                entry_label: "",
            }
            .check()?
            .issue()?)
        }

        /// Issue an invite code and open it as its holder would.
        async fn issue_invite(
            &mut self,
            identity_id: &IdentityId,
        ) -> anyhow::Result<EnrollmentInvite> {
            let code = self.issue_code(identity_id).await?;
            Ok(CheckedEnrollmentEnvelope::parse(&code)?
                .decrypt(INVITE_PASSPHRASE)?
                .invite)
        }

        async fn snapshot(&mut self) -> anyhow::Result<IdentityControlSnapshot> {
            let providers = Self::providers()?;
            Ok(
                WasmFixture::js(self.manager.identity_control_snapshot(&providers).await)?
                    .decode()?,
            )
        }
    }

    #[wasm_bindgen_test]
    async fn listed_vault_opens_an_identity_grant_before_individual_enrollment()
    -> anyhow::Result<()> {
        use crate::storage::local_folder::{LocalFolderEventWrite, LocalFolderHandles};
        use nook_core::{PlacedNamespace, StoreId, VaultEvent};

        let mut founder = Founder::new("listed founder").await?;
        WasmFixture::js(founder.manager.ensure_identity_control_log().await)?;
        WasmFixture::js(
            founder
                .manager
                .reconcile_open_vault_with_identity_log()
                .await,
        )?;
        let id = IdentityId::parse(&founder.snapshot().await?.identity_id)?;
        let store_id = StoreId::parse(&founder.store_id())?;
        let records = founder
            .manager
            .export_event_log_records()
            .await?
            .into_iter()
            .map(|r| {
                Ok(LocalFolderEventWrite {
                    event_id: r.event_id,
                    content: String::from_utf8(
                        VaultEvent::serialize_event_storage_yaml(&r.event)?.into(),
                    )?,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        let invite = founder.issue_code(&id).await?;
        let mut joining = Joiner::fresh_manager_at(&id).await?;
        WasmFixture::js(
            joining
                .join_identity_with_invite(
                    invite,
                    INVITE_PASSPHRASE.to_owned(),
                    &StorageConnection::Local.encode()?,
                    &LOCAL_GRANT.encode()?,
                )
                .await,
        )?;
        let joined = joining.unlocked_app_key()?;
        let state = IdentityControlState::project(&NookDatabase::load_identity_log(&id).await?)?;
        let vault = state
            .vault(&store_id)
            .ok_or_else(|| anyhow::anyhow!("missing registered vault"))?;
        assert!(matches!(
            vault.current_dek_for(joined.app_id()),
            nook_core::IdentityVaultDekLookup::Granted(_)
        ));
        assert!(
            NookDatabase::load_local_event_store(store_id.as_str())
                .await?
                .event_ids()
                .is_empty()
        );
        let handles = LocalFolderHandles::current();
        let folder = format!("listed-keyring-{}", id.as_str());
        handles.register_private_folder(&folder).await?;
        let opened = handles.open_folder(&folder).await?;
        opened
            .write_events(
                &PlacedNamespace::vault(id.clone(), store_id.clone()),
                &records,
            )
            .await?;
        let source = crate::NookRemoteSource::LocalFolder {
            handle_id: folder.clone().try_into()?,
        }
        .encode()?;
        // Vault bytes alone do not grant this participant access.
        assert!(
            joining
                .open_listed_vault(&source, store_id.as_str(), 20)
                .await
                .is_err()
        );
        assert!(
            NookDatabase::load_local_event_store(store_id.as_str())
                .await?
                .event_ids()
                .is_empty()
        );
        handles
            .write_identity_log(
                &folder,
                &id,
                &NookDatabase::load_identity_log(&id)
                    .await?
                    .storage_bytes()?,
            )
            .await?;
        WasmFixture::js(
            joining
                .open_listed_vault(&source, store_id.as_str(), 20)
                .await,
        )?;
        assert_eq!(joining.vault.store_id, store_id.as_str());
        let graph = NookDatabase::load_local_event_store(store_id.as_str())
            .await?
            .load_graph(store_id.as_str())?;
        assert!(
            graph
                .authorized_roster()?
                .members
                .iter()
                .any(|m| &m.device_id == joined.app_id())
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn founder_replicates_its_identity_and_manages_member_apps() -> anyhow::Result<()> {
        let mut founder = Founder::new("identity founder pin").await?;
        let created =
            WasmFixture::js(founder.manager.ensure_identity_control_log().await)?.decode()?;
        assert_eq!(created, NookIdentityLogEnsureOutcome::Created);
        let existing =
            WasmFixture::js(founder.manager.ensure_identity_control_log().await)?.decode()?;
        assert_eq!(existing, NookIdentityLogEnsureOutcome::Existing);

        // The new log lists only its founder; the open vault joins it when
        // reconciled, and a second reconcile has nothing left to record.
        assert!(founder.snapshot().await?.vaults.is_empty());
        assert!(WasmFixture::js(
            founder
                .manager
                .reconcile_open_vault_with_identity_log()
                .await
        )?);
        assert!(!WasmFixture::js(
            founder
                .manager
                .reconcile_open_vault_with_identity_log()
                .await
        )?);

        let snapshot = founder.snapshot().await?;
        assert_eq!(snapshot.members.len(), 1);
        let [vault] = snapshot.vaults.as_slice() else {
            anyhow::bail!("the founder's identity owns one vault");
        };
        assert_eq!(vault.store_id, founder.store_id());
        assert!(vault.granted_to_current_installation);

        // The remote provider becomes a recorded mount once.
        let providers = Founder::providers()?;
        assert!(WasmFixture::js(
            founder
                .manager
                .record_identity_provider_mounts(&providers)
                .await
        )?);
        assert!(!WasmFixture::js(
            founder
                .manager
                .record_identity_provider_mounts(&providers)
                .await
        )?);
        let mounted = founder.snapshot().await?;
        let [mount] = mounted.mounts.as_slice() else {
            anyhow::bail!("one mount is recorded");
        };
        assert!(mount.connected_here);
        let replicating = WasmFixture::js(
            founder
                .manager
                .identity_replication_providers(&providers)
                .await,
        )?
        .decode()?;
        assert_eq!(replicating.providers.len(), 1);
        let vault_row = WasmFixture::js(
            founder
                .manager
                .identity_vault_provider(&providers, &founder.store_id()),
        )?
        .decode()?;
        assert_eq!(vault_row.id, "github-personal");
        // Every identity mount replicates each of its vaults; a malformed id names none.
        assert!(
            founder
                .manager
                .identity_vault_provider(&providers, "not a store")
                .is_err()
        );
        // An empty provider snapshot records no mount.
        let empty = AuthProvidersSnapshot {
            providers: Vec::new(),
            active_vault_store_id: ActiveVaultScope::Unselected,
        }
        .encode()?;
        assert!(!WasmFixture::js(
            founder
                .manager
                .record_identity_provider_mounts(&empty)
                .await
        )?);
        // A browser-local row is never an identity mount.
        let local_row = StorageProvider {
            provider: StoredProvider::Local {},
            ..vault_row.clone()
        }
        .encode()?;
        assert!(!WasmFixture::js(
            founder
                .manager
                .remove_identity_provider_mount(&local_row)
                .await
        )?);
        // An invitation must name a valid identity.
        assert!(
            founder
                .manager
                .bind_local_identity_to_invitation(
                    "not-an-identity".to_owned(),
                    "Family".to_owned()
                )
                .await
                .is_err()
        );

        // An invite holder joins with the vault DEK and no approval, is
        // renamed, then revoked.
        let identity_id = IdentityId::parse(&snapshot.identity_id)?;
        let invite = founder.issue_invite(&identity_id).await?;
        assert_eq!(invite.vaults.len(), 1);
        let phone = Joiner::new()?;
        phone.join_with_invite(&identity_id, &invite).await?;
        let phone_id = phone.app.app_id().as_str().to_owned();
        let joined = founder.snapshot().await?;
        assert_eq!(joined.members.len(), 2);
        assert!(
            joined
                .vaults
                .iter()
                .all(|vault| vault.members_missing_dek.is_empty())
        );
        WasmFixture::js(
            founder
                .manager
                .rename_identity_member(phone_id.clone(), "Phone".to_owned())
                .await,
        )?;
        assert!(
            founder
                .snapshot()
                .await?
                .members
                .iter()
                .any(|member| member.label == "Phone")
        );
        // The phone never opened the vault, so it is on no vault roster; it
        // still held the vault's DEK, so revoking it rotates the open vault.
        let before_revocation = founder.manager.current_identity_state().await?;
        let epoch_before = founder.manager.event_log.key_epoch.clone();
        WasmFixture::js(founder.manager.revoke_identity_member(phone_id).await)?;
        assert_eq!(founder.snapshot().await?.members.len(), 1);
        let epoch_after = founder.manager.event_log.key_epoch.clone();
        assert_ne!(epoch_after, epoch_before);
        let state =
            IdentityControlState::project(&NookDatabase::load_identity_log(&identity_id).await?)?;
        let rotated = state
            .vault(&nook_core::StoreId::parse(&founder.store_id())?)
            .ok_or_else(|| anyhow::anyhow!("the vault stays registered"))?;
        assert_eq!(rotated.current_key_epoch.as_str(), epoch_after);
        assert!(matches!(
            rotated.current_dek_for(phone.app.app_id()),
            nook_core::IdentityVaultDekLookup::NotGranted
        ));
        assert!(
            rotated
                .revoked_holders(&rotated.current_key_epoch)
                .is_empty()
        );

        // A pull started before the revocation can finish after another tab
        // updates the directory. It must not restore the phone or its grants.
        let revoked_directory = NookDatabase::load_identity_directory().await?;
        let app_key = founder.manager.unlocked_app_key()?;
        NookVaultManager::apply_identity_state_locally(&app_key, &before_revocation).await?;
        anyhow::ensure!(
            NookDatabase::load_identity_directory().await? == revoked_directory,
            "stale membership changed the directory after revocation"
        );

        // A fresh invite admits another installation.
        let tablet = Joiner::new()?;
        let second = founder.issue_invite(&identity_id).await?;
        assert_ne!(second.invite_id, invite.invite_id);
        tablet.join_with_invite(&identity_id, &second).await?;
        assert_eq!(founder.snapshot().await?.members.len(), 2);

        // The browser-local cache has no remote namespace to union with.
        WasmFixture::js(
            founder
                .manager
                .sync_identity_log_with_provider(&StorageConnection::Local.encode()?)
                .await,
        )?;

        // An identity that owns a vault cannot be rebound to an invitation.
        assert!(
            founder
                .manager
                .bind_local_identity_to_invitation(
                    IdentityId::generate()?.as_str().to_owned(),
                    "Family".to_owned()
                )
                .await
                .is_err()
        );

        let removal = Founder::providers()?;
        let row = removal
            .decode()?
            .providers
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("fixture row"))?;
        let row = row.encode()?;
        assert!(WasmFixture::js(
            founder.manager.remove_identity_provider_mount(&row).await
        )?);
        assert!(founder.snapshot().await?.mounts.is_empty());

        // A member joining with an invite is already satisfied.
        let code = founder.issue_code(&identity_id).await?;
        WasmFixture::js(
            founder
                .manager
                .join_identity_with_invite(
                    code,
                    INVITE_PASSPHRASE.to_owned(),
                    &StorageConnection::Local.encode()?,
                    &LOCAL_GRANT.encode()?,
                )
                .await,
        )?;
        WasmFixture::js(founder.manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn invite_redemption_reports_expiry_and_only_allows_replay_on_the_joined_device()
    -> anyhow::Result<()> {
        let mut founder = Founder::new("founder pin").await?;
        WasmFixture::js(founder.manager.ensure_identity_control_log().await)?;
        let identity_id = IdentityId::parse(&founder.snapshot().await?.identity_id)?;
        let code = founder.issue_code(&identity_id).await?;
        let grant = LOCAL_GRANT.encode()?;
        let expired = founder.expired_code(&identity_id).await?;
        let local = StorageConnection::Local.encode()?;
        let mut first = Joiner::fresh_manager_at(&identity_id).await?;
        let Err(expiry) = first
            .join_identity_with_invite(expired, INVITE_PASSPHRASE.to_owned(), &local, &grant)
            .await
        else {
            anyhow::bail!("an expired link cannot enroll a device");
        };
        let report = expiry
            .failure()
            .report(MessageKey::of(keys::AuthStorageKey::SyncFailed));
        assert_eq!(
            report.message_key,
            MessageKey::of(keys::JoinKey::InviteExpired)
        );
        for _ in 0..2 {
            WasmFixture::js(
                first
                    .join_identity_with_invite(
                        code.clone(),
                        INVITE_PASSPHRASE.to_owned(),
                        &local,
                        &grant,
                    )
                    .await,
            )?;
        }
        let mut second = Joiner::fresh_manager_at(&identity_id).await?;
        let Err(consumed) = second
            .join_identity_with_invite(code, INVITE_PASSPHRASE.to_owned(), &local, &grant)
            .await
        else {
            anyhow::bail!("another installation needs a fresh link");
        };
        let report = consumed
            .failure()
            .report(MessageKey::of(keys::AuthStorageKey::SyncFailed));
        assert_eq!(
            report.message_key,
            MessageKey::of(keys::JoinKey::InviteAlreadyUsed)
        );
        WasmFixture::js(second.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn a_fresh_app_binds_its_local_identity_to_an_invitation() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(
            manager
                .finish_pin_device_protection("identity joiner pin".to_owned())
                .await,
        )?;
        let invited = IdentityId::generate()?;
        WasmFixture::js(
            manager
                .bind_local_identity_to_invitation(invited.as_str().to_owned(), "Family".to_owned())
                .await,
        )?;
        // Binding again to the same identity is a no-op.
        WasmFixture::js(
            manager
                .bind_local_identity_to_invitation(invited.as_str().to_owned(), "Family".to_owned())
                .await,
        )?;
        let app_key = manager.unlocked_app_key()?;
        assert_eq!(
            NookVaultManager::current_identity_id(&app_key).await?,
            invited
        );
        let empty = AuthProvidersSnapshot {
            providers: Vec::new(),
            active_vault_store_id: ActiveVaultScope::Unselected,
        }
        .encode()?;
        let snapshot =
            WasmFixture::js(manager.identity_control_snapshot(&empty).await)?.decode()?;
        assert_eq!(snapshot.identity_id, invited.as_str());
        // The local identity takes the name the invitation carried.
        assert_eq!(snapshot.identity_label, "Family");
        assert!(snapshot.members.is_empty());
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn a_device_that_only_has_the_event_log_learns_the_vault_name() -> anyhow::Result<()> {
        let mut founder = Founder::new("vault name pin").await?;
        let store_id = founder.store_id();
        assert!(founder.manager.set_vault_name(" ").await.is_err());
        WasmFixture::js(founder.manager.set_vault_name("  Family  ").await)?;

        // A device that joined the identity holds the vault keys and events
        // but no name of its own, and lists the vault under its id.
        founder.manager.vault.vault_name = super::super::VaultNameState::Unnamed;
        founder.manager.vault.projected_name = nook_core::ProjectedVaultName::Unnamed;
        NookDatabase::set_local_vault_label(
            crate::storage::indexed_db::SetLocalVaultLabelRequest {
                store_id: &store_id,
                label: "Vault placeholder",
            },
        )
        .await?;

        founder.manager.adopt_vault_name_from_events().await?;
        founder
            .manager
            .label_local_vault_with_projected_name()
            .await?;
        assert!(matches!(
            &founder.manager.vault.vault_name,
            super::super::VaultNameState::Named(name) if name == "Family"
        ));
        let listed = NookDatabase::list_vault_registry_entries()
            .await?
            .into_iter()
            .find(|entry| entry.store_id == store_id)
            .ok_or_else(|| anyhow::anyhow!("the vault stays registered"))?;
        assert_eq!(listed.label, "Family");
        WasmFixture::js(founder.manager.delete_local_browser_data().await)?;
        Ok(())
    }
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn expired_drive_sign_in_does_not_consume_an_invite_or_switch_the_outbox()
    -> anyhow::Result<()> {
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        use nook_core::{
            FlowFailure, InviteJoinStep, NookFailure, ProviderJoinStep, ProviderSwitchBack,
            TokenSource,
        };
        let mut founder = Founder::new("founder pin").await?;
        WasmFixture::js(founder.manager.ensure_identity_control_log().await)?;
        let id = IdentityId::parse(&founder.snapshot().await?.identity_id)?;
        let code = founder.issue_code(&id).await?;
        let mut joining = Joiner::fresh_manager_at(&id).await?;
        let connection = StorageConnection::GoogleDrive {
            token: WasmFixture::secret("test-only-expired-token")?,
            folder_id: nook_core::GoogleDriveFolderId::parse("folder-1")?,
        }
        .encode()?;
        let grant = InviteGrant::SharedSignIn {
            provider: StorageMode::GoogleDrive,
            token: TokenSource::SavedProvider,
        };
        let stub = FetchStub::install(vec![FetchRoute::failing("GET", "/about?fields=user", 401)])?;
        let error = joining
            .join_identity_with_invite(
                code,
                INVITE_PASSPHRASE.to_owned(),
                &connection,
                &grant.encode()?,
            )
            .await
            .expect_err("expired sign in");
        let failure = error.failure();
        let NookFailure::Flow(FlowFailure::InviteJoin(join)) = &failure else {
            anyhow::bail!("missing invite step")
        };
        assert_eq!(join.grant, grant);
        assert_eq!(
            join.step,
            InviteJoinStep::Provider(ProviderJoinStep::TokenValidation)
        );
        assert_eq!(join.switch_back, ProviderSwitchBack::NotRequired);
        assert_eq!(
            failure.invite_continuation(),
            nook_core::InviteContinuation::Retryable
        );
        let report = failure.report(MessageKey::of(keys::AuthStorageKey::SyncFailed));
        assert_eq!(
            report.message_key,
            MessageKey::of(keys::AuthStorageKey::GoogleDriveSignInExpired)
        );
        assert_eq!(stub.calls().len(), 1);
        assert_eq!(joining.storage.mode(), StorageMode::Local);
        assert!(matches!(
            joining.sync_outbox,
            crate::manager::SyncOutbox::Unbound
        ));
        WasmFixture::js(joining.delete_local_browser_data().await)?;
        Ok(())
    }
}
