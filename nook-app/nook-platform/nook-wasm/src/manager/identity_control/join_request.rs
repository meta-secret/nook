//! Joining an identity by request.
//!
//! A browser that cannot open an identity it found on a sync provider writes
//! a self-signed join request for its fresh app key into that identity's log
//! there. A device of the identity approves it with every vault DEK or
//! denies it. The asking browser completes when the user lists again: once
//! its app key is a member, the identity is added under its original id,
//! through the same adoption an invite join uses.
//!
//! The browser extension completes the same way, from the log the web app
//! hands it after adding it to the keyring: its key is a member already.
//!
//! A browser whose key in use is already a member of the identity needs no
//! request: one tap of that key's passkey protects a new key for the
//! identity, and the key in use adds it (`add_identity_with_passkey_in_use`).

use crate::{TypedInput, TypedOutput};
use nook_core::{
    AppId, AppKey, EventStorageBytes, IdentityConnectionKey, IdentityControlLog,
    IdentityControlState, IdentityId, IdentityInvitationBinding, IdentityInvitationBindingRequest,
    IdentityJoinAnswer, IdentityJoinCompletion, IdentityJoinCompletionPlan, IdentityJoinKey,
    IdentityJoinRequestPlan, IdentityMemberKeys, KeyInUseAddition, PasskeyDeviceProtectionMode,
    PasskeyIdentityAddition, PasskeyRegistration, PasskeyRegistrationInput,
    ProviderIdentityJoinRequest, ProviderIdentityKeyInUse, ProviderIdentityLogEvents,
    SigningIdentity, WebAuthnPrfInput, WebAuthnPrfOutput,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

use super::connection::NookIdentityConnectionStart;
use super::passkey_addition::NookIdentityAdded;
use crate::manager::NookVaultManager;
use crate::manager::PreparedProvider;
use crate::manager::access_check::NookProviderSource;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::storage::identity_log::IdentityLogWrite;
use crate::storage::identity_record::{
    ApprovedIdentityJoin, JoinReservation, KeyringDbSaveAddedPasskeyIdentity,
    StoredIdentityProtection,
};
use crate::storage::opened_location::OpenedLocation;
use crate::storage::provider_vault_listing::IdentityEventPut;
use crate::{
    BrowserPasskeyClient, BrowserPasskeyRequestOptions, IdentityDbEnsureLocalIdentityForAppKey,
    NookDatabase, NookError,
};

/// A join request written into an identity's log at a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookIdentityJoinRequested {
    pub identity_id: String,
    /// The asking app key, as the identity's devices list it.
    pub app_id: String,
    /// When the request was written; asking again reports the first one.
    pub requested_at: String,
}

/// Where completing a join request left this browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum NookIdentityJoinCompletion {
    /// No device of the identity answered yet; nothing changed.
    Pending,
    /// Approved: the identity is on this browser under its original id.
    Approved,
    /// Denied: the answered request no longer reserves this key.
    Denied,
}

/// An identity's control log, read and not yet verified, for the app key
/// that completes its join.
pub(super) struct IdentityJoinLog<'a> {
    pub(super) identity_id: &'a IdentityId,
    pub(super) app_key: &'a nook_core::AppKey,
    pub(super) events: &'a [EventStorageBytes],
    /// The name the adopted local identity takes.
    pub(super) label: nook_core::AdoptedIdentityLabel<'a>,
}

impl NookVaultManager {
    /// The location an identity's log is read from and written to, opened
    /// once per operation. This browser's own store holds no provider log.
    pub(super) async fn identity_source<'a>(
        &'a self,
        source: &'a NookProviderSource,
    ) -> Result<OpenedLocation<'a>, NookError> {
        match (source, &self.storage.provider) {
            (NookProviderSource::CurrentProvider, PreparedProvider::ThisBrowser) => Err(
                NookError::Database("Connect a sync provider to reach this identity.".to_owned()),
            ),
            (NookProviderSource::CurrentProvider, PreparedProvider::Remote(remote)) => {
                Ok(remote.location())
            }
            (NookProviderSource::Remote(source), _) => source.open().await,
        }
    }

    /// Verify the identity's log and complete the join it records for this
    /// app key: once the key is a member, its local identity takes the
    /// identity's id and the membership and DEK grants are kept here.
    pub(super) async fn complete_join_from_log(
        &mut self,
        join: IdentityJoinLog<'_>,
    ) -> Result<NookIdentityJoinCompletion, NookError> {
        let IdentityJoinLog {
            identity_id,
            app_key,
            events,
            label,
        } = join;
        let log = IdentityControlLog::new(identity_id.clone())
            .union_storage_bytes(events)
            .map_err(|rejection| rejection.cause)?;
        let state = IdentityControlState::project(&log)?;
        let plan = IdentityJoinCompletion {
            signer: &self.ensure_signing_identity().await?,
            directory: &NookDatabase::load_identity_directory().await?,
            app_key,
            state: &state,
            local_log: Self::local_identity_log(app_key).await?,
        }
        .plan()?;
        Ok(match plan {
            IdentityJoinCompletionPlan::Pending => NookIdentityJoinCompletion::Pending,
            IdentityJoinCompletionPlan::Denied => {
                let requests =
                    nook_core::ListedIdentityLog::applicant_events(&log, app_key.app_id())?;
                let releases: Vec<_> = requests
                    .iter()
                    .map(JoinReservation::ReleaseDenied)
                    .collect();
                if !releases.is_empty() {
                    JoinReservation::publish(app_key.app_id(), &releases).await?;
                }
                NookIdentityJoinCompletion::Denied
            }
            IdentityJoinCompletionPlan::Join(binding) => {
                ApprovedIdentityJoin {
                    binding,
                    identity_id,
                    app_key,
                    events,
                    label,
                }
                .commit()
                .await?;
                NookIdentityJoinCompletion::Approved
            }
        })
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Start asking to join an identity. A fresh unlocked key asks itself; a
    /// key that already belongs to an identity stages a new local identity
    /// named `label`, whose protection ceremony creates the key that asks.
    /// A key already bound to the identity, or an identity another key here
    /// holds, is refused.
    #[wasm_bindgen]
    pub async fn begin_identity_join(
        &mut self,
        identity_id: String,
        label: &str,
    ) -> Result<tsify::Ts<NookIdentityConnectionStart>, crate::NookRejection> {
        let invited = IdentityId::parse(&identity_id)?;
        let app_key = self.unlocked_app_key()?;
        let local_log = Self::local_identity_log(&app_key).await?;
        let key = IdentityJoinKey {
            directory: &NookDatabase::load_identity_directory().await?,
            app_key: &app_key,
            invited: &invited,
            local_log,
        }
        .choose()?;
        let start = match key {
            IdentityConnectionKey::CurrentAppKey => NookIdentityConnectionStart::CurrentKey,
            IdentityConnectionKey::NewAppKey => {
                self.stage_local_identity_creation(label).await?;
                NookIdentityConnectionStart::NewKeyStaged
            }
        };
        Ok(start.encode()?)
    }

    /// Ask an identity found at a source to let this browser in. The unlocked
    /// app key must be a fresh one, as an invite join needs: a browser whose
    /// key already belongs to an identity first protects a new key for this
    /// one. The request carries public keys only and opens nothing until a
    /// device of the identity approves it.
    #[wasm_bindgen]
    pub async fn request_identity_join(
        &mut self,
        source: &tsify::Ts<NookProviderSource>,
        identity_id: String,
    ) -> Result<tsify::Ts<NookIdentityJoinRequested>, crate::NookRejection> {
        let source = source.decode()?;
        let identity_id = IdentityId::parse(&identity_id)?;
        let app_key = self.unlocked_app_key()?;
        let local_log = Self::local_identity_log(&app_key).await?;
        let binding = NookDatabase::load_identity_directory()
            .await?
            .invitation_binding(&IdentityInvitationBindingRequest {
                app_key: &app_key,
                invited: &identity_id,
                local_log,
            })
            .map_err(NookDatabase::map_domain_error)?;
        if binding == IdentityInvitationBinding::AlreadyBound {
            return Err(NookError::Database(
                "This browser already belongs to the identity.".to_owned(),
            )
            .into());
        }
        let member = self.own_identity_member_keys(&app_key).await?;
        let signing = self.ensure_signing_identity().await?;
        let location = self.identity_source(&source).await?;
        let events = location.identity_events(&identity_id).await?;
        let created_at = Self::identity_event_time()?;
        let plan = ProviderIdentityJoinRequest {
            identity_id: &identity_id,
            events: &events,
            member: &member,
            signing: &signing,
            created_at: &created_at,
        }
        .plan()?;
        // A lost provider response does not mean the signed write failed.
        // Reserve before upload. Already-pending requests reuse their event ID.
        let event_id = match &plan {
            IdentityJoinRequestPlan::Write(write) => &write.event_id,
            IdentityJoinRequestPlan::AlreadyPending { event_id, .. } => event_id,
        };
        JoinReservation::publish(app_key.app_id(), &[JoinReservation::Hold(event_id)]).await?;
        let requested_at = match plan {
            IdentityJoinRequestPlan::Write(write) => {
                location
                    .put_identity_event(IdentityEventPut {
                        identity_id: &identity_id,
                        publisher: app_key.device_id(),
                        approved: &write.approved,
                        event_id: &write.event_id,
                        bytes: &write.bytes,
                    })
                    .await?;
                write.requested_at
            }
            IdentityJoinRequestPlan::AlreadyPending { requested_at, .. } => requested_at,
        };
        let requested = NookIdentityJoinRequested {
            identity_id: identity_id.as_str().to_owned(),
            app_id: app_key.app_id().as_str().to_owned(),
            requested_at: requested_at.as_str().to_owned(),
        };
        Ok(requested.encode()?)
    }

    /// Read the identity's log at the source again. Once a device approved
    /// this browser's request, its fresh local identity takes the identity's
    /// original id beside any other identity here, and the log, membership,
    /// and vault DEKs are stored locally. A denial releases only the signed
    /// requests covered by this snapshot. Neither outcome grants access.
    #[wasm_bindgen]
    pub async fn complete_identity_join(
        &mut self,
        source: &tsify::Ts<NookProviderSource>,
        identity_id: String,
    ) -> Result<tsify::Ts<NookIdentityJoinCompletion>, crate::NookRejection> {
        let source = source.decode()?;
        let identity_id = IdentityId::parse(&identity_id)?;
        let app_key = self.unlocked_app_key()?;
        let events = self
            .identity_source(&source)
            .await?
            .identity_events(&identity_id)
            .await?;
        if events.is_empty() {
            return Err(NookError::Database(
                "No identity log was found at this provider.".to_owned(),
            )
            .into());
        }
        let completion = self
            .complete_join_from_log(IdentityJoinLog {
                identity_id: &identity_id,
                app_key: &app_key,
                events: &events,
                label: nook_core::AdoptedIdentityLabel::Kept,
            })
            .await?;
        Ok(completion.encode()?)
    }

    /// Join the keyring the web app just added this app to, from the
    /// keyring's control log it handed over: this app's own key is a member
    /// there with every vault DEK, so its local identity takes the
    /// keyring's id. The browser extension does this; nothing is read from a
    /// provider.
    #[wasm_bindgen]
    pub async fn join_identity_from_log(
        &mut self,
        identity_id: String,
        member_label: String,
        events: Vec<String>,
    ) -> Result<(), crate::NookRejection> {
        let identity_id = IdentityId::parse(&identity_id)?;
        let app_key = self.unlocked_app_key()?;
        let events = events
            .into_iter()
            .map(|event| EventStorageBytes::from(event.into_bytes()))
            .collect::<Vec<_>>();
        if events.is_empty() {
            return Err(
                NookError::Database("The web app handed over no identity log.".to_owned()).into(),
            );
        }
        NookDatabase::ensure_local_identity_for_app_key(IdentityDbEnsureLocalIdentityForAppKey {
            app_key: &app_key,
            label: &member_label,
        })
        .await?;
        match self
            .complete_join_from_log(IdentityJoinLog {
                identity_id: &identity_id,
                app_key: &app_key,
                events: &events,
                label: nook_core::AdoptedIdentityLabel::Kept,
            })
            .await?
        {
            NookIdentityJoinCompletion::Approved => Ok(()),
            NookIdentityJoinCompletion::Pending | NookIdentityJoinCompletion::Denied => {
                Err(NookError::Database(
                    "The web app has not added this app to the keyring.".to_owned(),
                )
                .into())
            }
        }
    }

    /// Add an identity found at a source whose member key is the key in use
    /// here, which already holds the identity in use. One tap of the passkey
    /// that protects the key in use wraps a new key for the identity, and
    /// the key in use, a member, adds that key itself on this device. The
    /// identity is added under its original id beside the one in use, which
    /// stays selected; no other device answers. A key in use that is no
    /// member is refused before the passkey is asked for.
    #[wasm_bindgen]
    pub async fn add_identity_with_passkey_in_use(
        &mut self,
        source: &tsify::Ts<NookProviderSource>,
        identity_id: String,
        rp_id: &str,
    ) -> Result<tsify::Ts<NookIdentityAdded>, crate::NookRejection> {
        let source = source.decode()?;
        let identity_id = IdentityId::parse(&identity_id)?;
        let key_in_use = self.unlocked_app_key()?;
        let in_use_member = self.own_identity_member_keys(&key_in_use).await?;
        let key_in_use_signing = self.ensure_signing_identity().await?;
        let location = self.identity_source(&source).await?;
        let mut events = location.identity_events(&identity_id).await?;
        let membership = ProviderIdentityKeyInUse {
            identity_id: &identity_id,
            events: &events,
            key_in_use: &key_in_use,
        }
        .verify()?;
        let StoredIdentityProtection::Protected(entry) =
            NookDatabase::load_entry_for_app_id(key_in_use.app_id()).await?
        else {
            return Err(NookError::Database(
                "The key in use here has no passkey to protect another keyring.".to_owned(),
            )
            .into());
        };
        let credential_id = entry.wrapped_app_key().credential_id()?;
        let user_handle = entry.wrapped_app_key().user_handle()?;
        let prf_input = WebAuthnPrfInput::deterministic();
        let request_options =
            BrowserPasskeyClient::request_options(BrowserPasskeyRequestOptions {
                rp_id,
                credential_id: credential_id.as_ref(),
                prf_input: prf_input.as_ref(),
            })?;
        let credential = BrowserPasskeyClient::get_credential(&request_options).await?;
        let prf_output = Zeroizing::new(BrowserPasskeyClient::require_prf_output(&credential)?);
        let material = PasskeyRegistration::new(PasskeyRegistrationInput {
            credential_id: &credential_id,
            user_handle: &user_handle,
            prf_input: &prf_input,
            mode: PasskeyDeviceProtectionMode::AntiHacker,
        })
        .complete(&WebAuthnPrfOutput::try_from(prf_output.to_vec())?)?;
        let new_key = AppKey::from_secret_str(material.identity_secret())?;
        let (new_signing, new_signer) = SigningIdentity::generate()?;
        let new_member = IdentityMemberKeys {
            app_id: new_key.app_id().clone(),
            encryption_public_key: new_key.public_key(),
            signing_public_key: new_signing.public_key(),
            label: in_use_member.label,
        };
        let write = membership.addition(&KeyInUseAddition {
            member: &new_member,
            signing: &key_in_use_signing,
            created_at: &Self::identity_event_time()?,
        })?;
        events.push(write.bytes.clone());
        let identity_logs = [ProviderIdentityLogEvents {
            identity_id: identity_id.clone(),
            events,
        }];
        // Decide the addition here first: a refusal leaves the provider's log
        // as it was, with no member key nobody holds.
        PasskeyIdentityAddition {
            app_key: &new_key,
            signer: &new_signer,
            identity_id: &identity_id,
            identity_logs: &identity_logs,
            directory: &NookDatabase::load_identity_directory().await?,
        }
        .add()?;
        location
            .put_identity_event(IdentityEventPut {
                identity_id: &identity_id,
                publisher: key_in_use.device_id(),
                approved: &write.approved,
                event_id: &write.event_id,
                bytes: &write.bytes,
            })
            .await?;
        let selection =
            NookDatabase::save_added_passkey_identity(KeyringDbSaveAddedPasskeyIdentity {
                app_key: &new_key,
                record: material.record(),
                signer: &new_signer,
                identity_id: &identity_id,
                identity_logs: &identity_logs,
            })
            .await?;
        Ok(NookIdentityAdded {
            identity_id,
            selection,
        }
        .encode()?)
    }

    /// Approve a device asking to join this identity: it becomes a member
    /// with every vault's current DEK wrapped to it. Fails when this
    /// installation cannot open one of the identity's vaults.
    #[wasm_bindgen]
    pub async fn approve_identity_join(
        &mut self,
        app_id: String,
    ) -> Result<(), crate::NookRejection> {
        let app_id = AppId::parse(&app_id)?;
        let state = self.current_identity_state().await?;
        let app_key = self.unlocked_app_key()?;
        let operations = IdentityJoinAnswer {
            state: &state,
            approver: &app_key,
            app_id: &app_id,
        }
        .approval()?;
        self.append_identity_operations(operations).await?;
        Ok(())
    }

    /// Deny a device asking to join this identity.
    #[wasm_bindgen]
    pub async fn deny_identity_join(&mut self, app_id: String) -> Result<(), crate::NookRejection> {
        let app_id = AppId::parse(&app_id)?;
        let state = self.current_identity_state().await?;
        let app_key = self.unlocked_app_key()?;
        let denial = IdentityJoinAnswer {
            state: &state,
            approver: &app_key,
            app_id: &app_id,
        }
        .denial()?;
        self.append_identity_operations(vec![denial]).await?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::public_api::NookRemoteSource;
    use crate::storage::local_folder::LocalFolderHandles;
    use crate::test_fixtures::WasmFixture;
    use nook_core::LocalFolderHandleId;
    use nook_core::{AppKey, EventId, IdentityMemberKeys, MemberLabel, SigningIdentity};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    fn folder_source(handle_id: &str) -> anyhow::Result<tsify::Ts<NookProviderSource>> {
        let source = NookProviderSource::Remote(NookRemoteSource::LocalFolder {
            handle_id: LocalFolderHandleId::try_from(handle_id.to_owned())?,
        });
        Ok(source.encode()?)
    }

    /// The identity in use and its control log, as this browser stores it.
    async fn identity_in_use() -> anyhow::Result<(IdentityId, Vec<(EventId, EventStorageBytes)>)> {
        let identity_id = NookDatabase::load_identity_directory()
            .await?
            .selected()?
            .identity_id
            .clone();
        let events = NookDatabase::load_identity_log(&identity_id)
            .await?
            .storage_bytes()?;
        Ok((identity_id, events))
    }

    /// Another app asks to join the identity: its request, signed by its own
    /// key on the log's heads, lands in this browser's copy of the log.
    async fn asking_app(identity_id: &IdentityId) -> anyhow::Result<AppId> {
        let app = AppKey::generate()?;
        let signer = SigningIdentity::generate()?.0;
        let member = IdentityMemberKeys {
            app_id: app.app_id().clone(),
            encryption_public_key: app.public_key(),
            signing_public_key: signer.public_key(),
            label: MemberLabel::from_trusted("Phone".to_owned()),
        };
        let events: Vec<EventStorageBytes> = NookDatabase::load_identity_log(identity_id)
            .await?
            .storage_bytes()?
            .into_iter()
            .map(|(_, bytes)| bytes)
            .collect();
        let created_at = NookVaultManager::identity_event_time()?;
        let IdentityJoinRequestPlan::Write(write) = (ProviderIdentityJoinRequest {
            identity_id,
            events: &events,
            member: &member,
            signing: &signer,
            created_at: &created_at,
        })
        .plan()?
        else {
            anyhow::bail!("a new app's first request is written");
        };
        NookDatabase::save_identity_events(IdentityLogWrite {
            identity_id,
            events: &[(write.event_id, write.bytes)],
        })
        .await?;
        Ok(app.app_id().clone())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn failed_adoption_preserves_the_protected_key_and_retries_without_a_duplicate()
    -> anyhow::Result<()> {
        use nook_core::{
            IdentityControlOperation, IdentityEvent, IdentityEventSigning, IdentityGenesisRequest,
            MemberVaultDek, StoreId,
        };
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(
            manager
                .finish_pin_device_protection("original pin".to_owned())
                .await,
        )?;
        WasmFixture::js(manager.name_fresh_identity("Original".to_owned()).await)?;
        let (original, original_events) = identity_in_use().await?;
        WasmFixture::js(manager.begin_local_identity_creation("Joining").await)?;
        WasmFixture::js(
            manager
                .finish_pin_device_protection("second pin".to_owned())
                .await,
        )?;
        let app_key = manager.unlocked_app_key()?;
        let founder = manager.own_identity_member_keys(&app_key).await?;
        let signer = manager.ensure_signing_identity().await?;
        let identity_id = IdentityId::generate()?;
        let request = EventId::from_sha256_hex(&"a".repeat(64))?;
        JoinReservation::publish(app_key.app_id(), &[JoinReservation::Hold(&request)]).await?;
        let directory = NookDatabase::load_identity_directory().await?;
        let keyring = NookDatabase::load_keyring().await?;
        assert_eq!(directory.identities().len(), 2);
        let created_at = NookVaultManager::identity_event_time()?;
        let sign = || IdentityEventSigning {
            signing_key: signer.signing_key(),
            created_at: &created_at,
        };
        let genesis = IdentityEvent::genesis(IdentityGenesisRequest {
            identity_id: &identity_id,
            founder,
            signing: sign(),
        })?;
        let valid = IdentityControlLog::new(identity_id.clone())
            .insert(genesis)
            .map_err(|rejection| rejection.cause)?
            .log;
        let foreign = AppKey::generate()?;
        let bad_grant = IdentityControlOperation::VaultRegistered {
            store_id: StoreId::generate()?,
            key_epoch: EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?,
            recipients: vec![MemberVaultDek {
                app_id: app_key.app_id().clone(),
                secrets_key_ciphertext: foreign.seal_utf8("foreign secrets")?,
                members_key_ciphertext: foreign.seal_utf8("foreign members")?,
            }],
        };
        let bad_event = valid.build_append(vec![bad_grant], &sign())?;
        let invalid = valid
            .clone()
            .insert(bad_event)
            .map_err(|rejection| rejection.cause)?
            .log;
        let bytes = |log: &IdentityControlLog| -> anyhow::Result<Vec<EventStorageBytes>> {
            Ok(log
                .storage_bytes()?
                .into_iter()
                .map(|(_, value)| value)
                .collect())
        };
        let invalid_events = bytes(&invalid)?;
        assert_eq!(IdentityControlState::project(&invalid)?.vaults.len(), 1);
        assert!(
            manager
                .complete_join_from_log(IdentityJoinLog {
                    identity_id: &identity_id,
                    app_key: &app_key,
                    events: &invalid_events,
                    label: nook_core::AdoptedIdentityLabel::Kept,
                })
                .await
                .is_err()
        );
        assert_eq!(NookDatabase::load_identity_directory().await?, directory);
        assert!(NookDatabase::load_keyring().await? == keyring);
        assert!(
            NookDatabase::load_identity_log(&identity_id)
                .await?
                .is_empty()
        );
        let events = bytes(&valid)?;
        for _ in 0..2 {
            assert_eq!(
                manager
                    .complete_join_from_log(IdentityJoinLog {
                        identity_id: &identity_id,
                        app_key: &app_key,
                        events: &events,
                        label: nook_core::AdoptedIdentityLabel::Kept,
                    })
                    .await?,
                NookIdentityJoinCompletion::Approved
            );
            let joined = NookDatabase::load_identity_directory().await?;
            assert_eq!(joined.identities().len(), 2);
            assert_eq!(joined.selected()?.identity_id, identity_id);
            assert!(!joined.selected()?.has_reserved_join());
            assert_eq!(
                NookDatabase::load_identity_log(&original)
                    .await?
                    .storage_bytes()?,
                original_events
            );
            assert_eq!(
                NookDatabase::load_identity_log(&identity_id)
                    .await?
                    .storage_bytes()?,
                valid.storage_bytes()?
            );
        }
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
    async fn a_fresh_browser_asks_to_join_an_identity_in_a_folder_and_waits() -> anyhow::Result<()>
    {
        let folder = format!("join-{}", IdentityId::generate()?.as_str());
        let mut manager = NookVaultManager::new();
        // The identity's founder keeps its control log in the folder.
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(
            manager
                .finish_pin_device_protection("join founder pin".to_owned())
                .await,
        )?;
        WasmFixture::js(manager.ensure_identity_control_log().await)?;
        let (family, events) = identity_in_use().await?;
        let handles = LocalFolderHandles::current();
        handles.register_private_folder(&folder).await?;
        handles
            .write_identity_log(&folder, &family, &events)
            .await?;

        // Another browser, with a fresh key, finds it there and asks to join.
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(
            manager
                .finish_pin_device_protection("join asker pin".to_owned())
                .await,
        )?;
        handles.register_private_folder(&folder).await?;
        let start = WasmFixture::js(
            manager
                .begin_identity_join(family.as_str().to_owned(), "Family")
                .await,
        )?
        .decode()?;
        assert_eq!(start, NookIdentityConnectionStart::CurrentKey);
        let source = folder_source(&folder)?;
        let requested = WasmFixture::js(
            manager
                .request_identity_join(&source, family.as_str().to_owned())
                .await,
        )?
        .decode()?;
        assert_eq!(requested.identity_id, family.as_str());
        // Asking again reports the first request instead of writing another.
        let again = WasmFixture::js(
            manager
                .request_identity_join(&source, family.as_str().to_owned())
                .await,
        )?
        .decode()?;
        assert_eq!(again, requested);

        // A previous version left only the remote signed request. Discovery
        // restores its reservation even if we then leave this provider.
        let applicant = manager.unlocked_app_key()?;
        assert!(
            NookDatabase::load_identity_directory()
                .await?
                .selected()?
                .has_reserved_join()
        );
        let remote = source.decode()?;
        let events = manager
            .identity_source(&remote)
            .await?
            .identity_events(&family)
            .await?;
        let log = IdentityControlLog::new(family.clone())
            .union_storage_bytes(&events)
            .map_err(|r| r.cause)?;
        let requests = nook_core::ListedIdentityLog::applicant_events(&log, applicant.app_id())?;
        let first = requests
            .first()
            .ok_or_else(|| anyhow::anyhow!("missing request"))?;
        JoinReservation::publish(applicant.app_id(), &[JoinReservation::ReleaseDenied(first)])
            .await?;
        assert!(
            !NookDatabase::load_identity_directory()
                .await?
                .selected()?
                .has_reserved_join()
        );
        let location = source.decode()?;
        manager
            .identity_source(&location)
            .await?
            .listing(applicant.app_id().as_str())
            .await?;
        let directory = NookDatabase::load_identity_directory().await?;
        assert!(directory.selected()?.has_reserved_join());
        let applicant_id = directory.selected()?.identity_id.clone();
        assert!(
            manager
                .name_fresh_identity("Mine".to_owned())
                .await
                .is_err()
        );
        assert!(manager.ensure_identity_control_log().await.is_err());
        let mut manager = NookVaultManager::new();
        WasmFixture::js(
            manager
                .unlock_pin_device_identity("join asker pin".to_owned())
                .await,
        )?;
        for _ in 0..2 {
            assert_eq!(WasmFixture::js(manager.prepare_first_run_identity("Mine").await)?,
                crate::manager::local_identity::independent::NookFirstRunIdentityPreparation::ProtectSeparatePin);
            manager.cancel_local_identity_creation();
            assert_eq!(NookDatabase::load_identity_directory().await?, directory);
        }
        WasmFixture::js(manager.prepare_first_run_identity("Mine").await)?;
        WasmFixture::js(
            manager
                .finish_pin_device_protection("another pin".to_owned())
                .await,
        )?;
        WasmFixture::js(manager.name_fresh_identity("Mine".to_owned()).await)?;
        let (mine, _) = identity_in_use().await?;
        assert_ne!(mine, applicant_id);
        assert_ne!(manager.unlocked_app_key()?.app_id(), applicant.app_id());
        assert_eq!(
            NookDatabase::load_identity_directory()
                .await?
                .identities()
                .len(),
            2
        );
        let mut manager = NookVaultManager::new();
        WasmFixture::js(
            manager
                .activate_local_identity(applicant_id.to_string())
                .await,
        )?;
        WasmFixture::js(
            manager
                .unlock_pin_device_identity("join asker pin".to_owned())
                .await,
        )?;
        assert_eq!(manager.unlocked_app_key()?.app_id(), applicant.app_id());
        assert!(
            NookDatabase::load_identity_log(&applicant_id)
                .await?
                .is_empty()
        );
        assert!(!NookDatabase::load_identity_log(&mine).await?.is_empty());

        // No device answered yet: completing changes nothing.
        let completion = WasmFixture::js(
            manager
                .complete_identity_join(&source, family.as_str().to_owned())
                .await,
        )?
        .decode()?;
        assert_eq!(completion, NookIdentityJoinCompletion::Pending);
        // An identity the folder holds no log for cannot be completed.
        assert!(
            manager
                .complete_identity_join(&source, IdentityId::generate()?.as_str().to_owned())
                .await
                .is_err()
        );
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
    async fn a_device_of_the_identity_approves_one_asking_app_and_denies_another()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(
            manager
                .finish_pin_device_protection("join approver pin".to_owned())
                .await,
        )?;
        WasmFixture::js(manager.ensure_identity_control_log().await)?;
        let (family, _) = identity_in_use().await?;
        let approved = asking_app(&family).await?;
        let denied = asking_app(&family).await?;

        WasmFixture::js(
            manager
                .approve_identity_join(approved.as_str().to_owned())
                .await,
        )?;
        WasmFixture::js(manager.deny_identity_join(denied.as_str().to_owned()).await)?;

        let state =
            IdentityControlState::project(&NookDatabase::load_identity_log(&family).await?)?;
        assert!(state.member(&approved).is_some());
        assert!(state.pending_join(&approved).is_none());
        assert!(state.member(&denied).is_none());
        assert!(state.denied_joins.contains(&denied));
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
