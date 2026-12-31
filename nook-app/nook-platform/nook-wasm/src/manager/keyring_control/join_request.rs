//! Joining a keyring by request.
//!
//! A browser that cannot open a keyring it found on a sync provider writes
//! a self-signed join request for its fresh app key into that keyring's log
//! there. A device of the keyring approves it with every vault DEK or
//! denies it. The asking browser completes when the user lists again: once
//! its app key is a member, the keyring is added under its original id,
//! through the same adoption an invite join uses.
//!
//! The browser extension completes the same way, from the log the web app
//! hands it after adding it to the keyring: its key is a member already.
//!
//! A browser whose key in use is already a member of the keyring needs no
//! request: one tap of that key's passkey protects a new key for the
//! keyring, and the key in use adds it (`add_keyring_with_passkey_in_use`).

use crate::{TypedInput, TypedOutput};
use nook_core::{
    AppId, AppKey, EventStorageBytes, KeyInUseAddition, KeyringConnectionKey, KeyringControlLog,
    KeyringControlState, KeyringId, KeyringInvitationBinding, KeyringInvitationBindingRequest,
    KeyringJoinAnswer, KeyringJoinCompletion, KeyringJoinCompletionPlan, KeyringJoinKey,
    KeyringJoinRequestPlan, KeyringMemberKeys, PasskeyDeviceProtectionMode, PasskeyKeyringAddition,
    PasskeyRegistration, PasskeyRegistrationInput, ProviderKeyringJoinRequest,
    ProviderKeyringKeyInUse, ProviderKeyringLogEvents, SigningIdentity, WebAuthnPrfInput,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

use super::connection::NookKeyringConnectionStart;
use super::passkey_addition::NookKeyringAdded;
use crate::manager::NookVaultManager;
use crate::manager::PreparedProvider;
use crate::manager::access_check::NookProviderSource;
use crate::storage::keyring::{
    ApprovedKeyringJoin, JoinReservation, LocalKeyStoreDbSaveAddedPasskeyKeyring,
    StoredKeyringProtection,
};
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::storage::keyring_log::KeyringLogWrite;
use crate::storage::opened_location::OpenedLocation;
use crate::storage::provider_vault_listing::KeyringEventPut;
use crate::{
    BrowserPasskeyClient, BrowserPasskeyRequestOptions, KeyringDbEnsureLocalKeyringForAppKey,
    NookDatabase, NookError,
};

/// A join request written into a keyring's log at a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookKeyringJoinRequested {
    pub keyring_id: String,
    /// The asking app key, as the keyring's devices list it.
    pub app_id: String,
    /// When the request was written; asking again reports the first one.
    pub requested_at: String,
}

/// Where completing a join request left this browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum NookKeyringJoinCompletion {
    /// No device of the keyring answered yet; nothing changed.
    Pending,
    /// Approved: the keyring is on this browser under its original id.
    Approved,
    /// Denied: the answered request no longer reserves this key.
    Denied,
}

/// A keyring's control log, read and not yet verified, for the app key
/// that completes its join.
pub(super) struct KeyringJoinLog<'a> {
    pub(super) keyring_id: &'a KeyringId,
    pub(super) app_key: &'a nook_core::AppKey,
    pub(super) events: &'a [EventStorageBytes],
    /// The name the adopted local keyring takes.
    pub(super) label: nook_core::AdoptedKeyringLabel<'a>,
}

impl NookVaultManager {
    /// The location a keyring's log is read from and written to, opened
    /// once per operation. This browser's own store holds no provider log.
    pub(super) async fn keyring_source<'a>(
        &'a self,
        source: &'a NookProviderSource,
    ) -> Result<OpenedLocation<'a>, NookError> {
        match (source, &self.storage.provider) {
            (NookProviderSource::CurrentProvider, PreparedProvider::ThisBrowser) => Err(
                NookError::Precondition(nook_core::EnginePrecondition::ProviderRequired),
            ),
            (NookProviderSource::CurrentProvider, PreparedProvider::Remote(remote)) => {
                Ok(remote.location())
            }
            (NookProviderSource::Remote(source), _) => source.open().await,
        }
    }

    /// Verify the keyring's log and complete the join it records for this
    /// app key: once the key is a member, its local keyring takes the
    /// keyring's id and the membership and DEK grants are kept here.
    pub(super) async fn complete_join_from_log(
        &mut self,
        join: KeyringJoinLog<'_>,
    ) -> Result<NookKeyringJoinCompletion, NookError> {
        let KeyringJoinLog {
            keyring_id,
            app_key,
            events,
            label,
        } = join;
        let log = KeyringControlLog::new(keyring_id.clone())
            .union_storage_bytes(events)
            .map_err(|rejection| rejection.cause)?;
        let state = KeyringControlState::project(&log)?;
        let plan = KeyringJoinCompletion {
            signer: &self.ensure_signing_identity().await?,
            directory: &NookDatabase::load_keyring_directory().await?,
            app_key,
            state: &state,
            local_log: Self::local_keyring_log(app_key).await?,
        }
        .plan()?;
        Ok(match plan {
            KeyringJoinCompletionPlan::Pending => NookKeyringJoinCompletion::Pending,
            KeyringJoinCompletionPlan::Denied => {
                let requests =
                    nook_core::ListedKeyringLog::applicant_events(&log, app_key.app_id())?;
                let releases: Vec<_> = requests
                    .iter()
                    .map(JoinReservation::ReleaseDenied)
                    .collect();
                if !releases.is_empty() {
                    JoinReservation::publish(app_key.app_id(), &releases).await?;
                }
                NookKeyringJoinCompletion::Denied
            }
            KeyringJoinCompletionPlan::Join(binding) => {
                ApprovedKeyringJoin {
                    binding,
                    keyring_id,
                    app_key,
                    events,
                    label,
                }
                .commit()
                .await?;
                NookKeyringJoinCompletion::Approved
            }
        })
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Start asking to join a keyring. A fresh unlocked key asks itself; a
    /// key that already belongs to a keyring stages a new local keyring
    /// named `label`, whose protection ceremony creates the key that asks.
    /// A key already bound to the keyring, or a keyring another key here
    /// holds, is refused.
    #[wasm_bindgen]
    pub async fn begin_keyring_join(
        &mut self,
        keyring_id: String,
        label: &str,
    ) -> Result<tsify::Ts<NookKeyringConnectionStart>, crate::NookRejection> {
        let invited = KeyringId::parse(&keyring_id)?;
        let app_key = self.unlocked_app_key()?;
        let local_log = Self::local_keyring_log(&app_key).await?;
        let key = KeyringJoinKey {
            directory: &NookDatabase::load_keyring_directory().await?,
            app_key: &app_key,
            invited: &invited,
            local_log,
        }
        .choose()?;
        let start = match key {
            KeyringConnectionKey::CurrentAppKey => NookKeyringConnectionStart::CurrentKey,
            KeyringConnectionKey::NewAppKey => {
                self.stage_local_keyring_creation(label).await?;
                NookKeyringConnectionStart::NewKeyStaged
            }
        };
        Ok(start.encode()?)
    }

    /// Ask a keyring found at a source to let this browser in. The unlocked
    /// app key must be a fresh one, as an invite join needs: a browser whose
    /// key already belongs to a keyring first protects a new key for this
    /// one. The request carries public keys only and opens nothing until a
    /// device of the keyring approves it.
    #[wasm_bindgen]
    pub async fn request_keyring_join(
        &mut self,
        source: &tsify::Ts<NookProviderSource>,
        keyring_id: String,
    ) -> Result<tsify::Ts<NookKeyringJoinRequested>, crate::NookRejection> {
        let source = source.decode()?;
        let keyring_id = KeyringId::parse(&keyring_id)?;
        let app_key = self.unlocked_app_key()?;
        let local_log = Self::local_keyring_log(&app_key).await?;
        let binding = NookDatabase::load_keyring_directory()
            .await?
            .invitation_binding(&KeyringInvitationBindingRequest {
                app_key: &app_key,
                invited: &keyring_id,
                local_log,
            })
            .map_err(NookDatabase::map_domain_error)?;
        if binding == KeyringInvitationBinding::AlreadyBound {
            return Err(
                NookError::Precondition(nook_core::EnginePrecondition::AlreadyEnrolled).into(),
            );
        }
        let member = self.own_keyring_member_keys(&app_key).await?;
        let signing = self.ensure_signing_identity().await?;
        let location = self.keyring_source(&source).await?;
        let events = location.keyring_events(&keyring_id).await?;
        let created_at = Self::keyring_event_time()?;
        let plan = ProviderKeyringJoinRequest {
            keyring_id: &keyring_id,
            events: &events,
            member: &member,
            signing: &signing,
            created_at: &created_at,
        }
        .plan()?;
        // A lost provider response does not mean the signed write failed.
        // Reserve before upload. Already-pending requests reuse their event ID.
        let event_id = match &plan {
            KeyringJoinRequestPlan::Write(write) => &write.event_id,
            KeyringJoinRequestPlan::AlreadyPending { event_id, .. } => event_id,
        };
        JoinReservation::publish(app_key.app_id(), &[JoinReservation::Hold(event_id)]).await?;
        let requested_at = match plan {
            KeyringJoinRequestPlan::Write(write) => {
                location
                    .put_keyring_event(KeyringEventPut {
                        keyring_id: &keyring_id,
                        publisher: app_key.app_id(),
                        approved: &write.approved,
                        event_id: &write.event_id,
                        bytes: &write.bytes,
                    })
                    .await?;
                write.requested_at
            }
            KeyringJoinRequestPlan::AlreadyPending { requested_at, .. } => requested_at,
        };
        let requested = NookKeyringJoinRequested {
            keyring_id: keyring_id.as_str().to_owned(),
            app_id: app_key.app_id().as_str().to_owned(),
            requested_at: requested_at.as_str().to_owned(),
        };
        Ok(requested.encode()?)
    }

    /// Read the keyring's log at the source again. Once a device approved
    /// this browser's request, its fresh local keyring takes the keyring's
    /// original id beside any other keyring here, and the log, membership,
    /// and vault DEKs are stored locally. A denial releases only the signed
    /// requests covered by this snapshot. Neither outcome grants access.
    #[wasm_bindgen]
    pub async fn complete_keyring_join(
        &mut self,
        source: &tsify::Ts<NookProviderSource>,
        keyring_id: String,
    ) -> Result<tsify::Ts<NookKeyringJoinCompletion>, crate::NookRejection> {
        let source = source.decode()?;
        let keyring_id = KeyringId::parse(&keyring_id)?;
        let app_key = self.unlocked_app_key()?;
        let events = self
            .keyring_source(&source)
            .await?
            .keyring_events(&keyring_id)
            .await?;
        if events.is_empty() {
            return Err(
                NookError::Precondition(nook_core::EnginePrecondition::KeyringLogMissing).into(),
            );
        }
        let completion = self
            .complete_join_from_log(KeyringJoinLog {
                keyring_id: &keyring_id,
                app_key: &app_key,
                events: &events,
                label: nook_core::AdoptedKeyringLabel::Kept,
            })
            .await?;
        Ok(completion.encode()?)
    }

    /// Join the keyring the web app just added this app to, from the
    /// keyring's control log it handed over: this app's own key is a member
    /// there with every vault DEK, so its local keyring takes the
    /// keyring's id. The browser extension does this; nothing is read from a
    /// provider.
    #[wasm_bindgen]
    pub async fn join_keyring_from_log(
        &mut self,
        keyring_id: String,
        member_label: String,
        events: Vec<String>,
    ) -> Result<(), crate::NookRejection> {
        let keyring_id = KeyringId::parse(&keyring_id)?;
        let app_key = self.unlocked_app_key()?;
        let events = events
            .into_iter()
            .map(|event| EventStorageBytes::from(event.into_bytes()))
            .collect::<Vec<_>>();
        if events.is_empty() {
            return Err(
                NookError::Precondition(nook_core::EnginePrecondition::KeyringLogMissing).into(),
            );
        }
        NookDatabase::ensure_local_keyring_for_app_key(KeyringDbEnsureLocalKeyringForAppKey {
            app_key: &app_key,
            label: &member_label,
        })
        .await?;
        match self
            .complete_join_from_log(KeyringJoinLog {
                keyring_id: &keyring_id,
                app_key: &app_key,
                events: &events,
                label: nook_core::AdoptedKeyringLabel::Kept,
            })
            .await?
        {
            NookKeyringJoinCompletion::Approved => Ok(()),
            NookKeyringJoinCompletion::Pending | NookKeyringJoinCompletion::Denied => {
                Err(NookError::Precondition(nook_core::EnginePrecondition::NotKeyringMember).into())
            }
        }
    }

    /// Add a keyring found at a source whose member key is the key in use
    /// here, which already holds the keyring in use. One tap of the passkey
    /// that protects the key in use wraps a new key for the keyring, and
    /// the key in use, a member, adds that key itself on this device. The
    /// keyring is added under its original id beside the one in use, which
    /// stays selected; no other device answers. A key in use that is no
    /// member is refused before the passkey is asked for.
    #[wasm_bindgen]
    pub async fn add_keyring_with_passkey_in_use(
        &mut self,
        source: &tsify::Ts<NookProviderSource>,
        keyring_id: String,
        rp_id: &str,
    ) -> Result<tsify::Ts<NookKeyringAdded>, crate::NookRejection> {
        let source = source.decode()?;
        let keyring_id = KeyringId::parse(&keyring_id)?;
        let key_in_use = self.unlocked_app_key()?;
        let in_use_member = self.own_keyring_member_keys(&key_in_use).await?;
        let key_in_use_signing = self.ensure_signing_identity().await?;
        let location = self.keyring_source(&source).await?;
        let mut events = location.keyring_events(&keyring_id).await?;
        let membership = ProviderKeyringKeyInUse {
            keyring_id: &keyring_id,
            events: &events,
            key_in_use: &key_in_use,
        }
        .verify()?;
        let StoredKeyringProtection::Protected(entry) =
            NookDatabase::load_entry_for_app_id(key_in_use.app_id()).await?
        else {
            return Err(
                NookError::Precondition(nook_core::EnginePrecondition::PasskeyRequired).into(),
            );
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
        let prf_output = BrowserPasskeyClient::require_prf_output(&credential)?;
        let material = PasskeyRegistration::from(PasskeyRegistrationInput {
            credential_id: &credential_id,
            user_handle: &user_handle,
            prf_input: &prf_input,
            mode: PasskeyDeviceProtectionMode::AntiHacker,
        })
        .complete(&prf_output)?;
        let new_key = AppKey::from_secret_str(material.identity_secret())?;
        let (new_signing, new_signer) = SigningIdentity::generate()?;
        let new_member = KeyringMemberKeys {
            app_id: new_key.app_id().clone(),
            encryption_public_key: new_key.public_key(),
            signing_public_key: new_signing.public_key(),
            label: in_use_member.label,
        };
        let write = membership.addition(&KeyInUseAddition {
            member: &new_member,
            signing: &key_in_use_signing,
            created_at: &Self::keyring_event_time()?,
        })?;
        events.push(write.bytes.clone());
        let keyring_logs = [ProviderKeyringLogEvents {
            keyring_id: keyring_id.clone(),
            events,
        }];
        // Decide the addition here first: a refusal leaves the provider's log
        // as it was, with no member key nobody holds.
        PasskeyKeyringAddition {
            app_key: &new_key,
            signer: &new_signer,
            keyring_id: &keyring_id,
            keyring_logs: &keyring_logs,
            directory: &NookDatabase::load_keyring_directory().await?,
        }
        .add()?;
        location
            .put_keyring_event(KeyringEventPut {
                keyring_id: &keyring_id,
                publisher: key_in_use.app_id(),
                approved: &write.approved,
                event_id: &write.event_id,
                bytes: &write.bytes,
            })
            .await?;
        let selection =
            NookDatabase::save_added_passkey_keyring(LocalKeyStoreDbSaveAddedPasskeyKeyring {
                app_key: &new_key,
                record: material.record(),
                signer: &new_signer,
                keyring_id: &keyring_id,
                keyring_logs: &keyring_logs,
            })
            .await?;
        Ok(NookKeyringAdded {
            keyring_id,
            selection,
        }
        .encode()?)
    }

    /// Approve a device asking to join this keyring: it becomes a member
    /// with every vault's current DEK wrapped to it. Fails when this
    /// installation cannot open one of the keyring's vaults.
    #[wasm_bindgen]
    pub async fn approve_keyring_join(
        &mut self,
        app_id: String,
    ) -> Result<(), crate::NookRejection> {
        let app_id = AppId::parse(&app_id)?;
        let state = self.current_keyring_state().await?;
        let app_key = self.unlocked_app_key()?;
        let operations = KeyringJoinAnswer {
            state: &state,
            approver: &app_key,
            app_id: &app_id,
        }
        .approval()?;
        self.append_keyring_operations(operations).await?;
        Ok(())
    }

    /// Deny a device asking to join this keyring.
    #[wasm_bindgen]
    pub async fn deny_keyring_join(&mut self, app_id: String) -> Result<(), crate::NookRejection> {
        let app_id = AppId::parse(&app_id)?;
        let state = self.current_keyring_state().await?;
        let app_key = self.unlocked_app_key()?;
        let denial = KeyringJoinAnswer {
            state: &state,
            approver: &app_key,
            app_id: &app_id,
        }
        .denial()?;
        self.append_keyring_operations(vec![denial]).await?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::public_api::NookRemoteSource;
    use crate::storage::local_folder::LocalFolderHandles;
    use crate::test_fixtures::WasmFixture;
    use nook_auth2::JoinReservations;
    use nook_core::LocalFolderHandleId;
    use nook_core::{AppKey, EventId, KeyringMemberKeys, MemberLabel, SigningIdentity};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    fn folder_source(handle_id: &str) -> anyhow::Result<tsify::Ts<NookProviderSource>> {
        let source = NookProviderSource::Remote(NookRemoteSource::LocalFolder {
            handle_id: LocalFolderHandleId::try_from(handle_id.to_owned())?,
        });
        Ok(source.encode()?)
    }

    /// The keyring in use and its control log, as this browser stores it.
    async fn keyring_in_use() -> anyhow::Result<(KeyringId, Vec<(EventId, EventStorageBytes)>)> {
        let keyring_id = NookDatabase::load_keyring_directory()
            .await?
            .selected()?
            .keyring_id
            .clone();
        let events = NookDatabase::load_keyring_log(&keyring_id)
            .await?
            .storage_bytes()?;
        Ok((keyring_id, events))
    }

    /// Another app asks to join the keyring: its request, signed by its own
    /// key on the log's heads, lands in this browser's copy of the log.
    async fn asking_app(keyring_id: &KeyringId) -> anyhow::Result<AppId> {
        let app = AppKey::generate()?;
        let signer = SigningIdentity::generate()?.0;
        let member = KeyringMemberKeys {
            app_id: app.app_id().clone(),
            encryption_public_key: app.public_key(),
            signing_public_key: signer.public_key(),
            label: MemberLabel::from_trusted("Phone".to_owned()),
        };
        let events: Vec<EventStorageBytes> = NookDatabase::load_keyring_log(keyring_id)
            .await?
            .storage_bytes()?
            .into_iter()
            .map(|(_, bytes)| bytes)
            .collect();
        let created_at = NookVaultManager::keyring_event_time()?;
        let KeyringJoinRequestPlan::Write(write) = (ProviderKeyringJoinRequest {
            keyring_id,
            events: &events,
            member: &member,
            signing: &signer,
            created_at: &created_at,
        })
        .plan()?
        else {
            anyhow::bail!("a new app's first request is written");
        };
        NookDatabase::save_keyring_events(KeyringLogWrite {
            keyring_id,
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
            KeyringControlOperation, KeyringEvent, KeyringEventSigning, KeyringGenesisRequest,
            MemberVaultDek, StoreId,
        };
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        WasmFixture::js(manager.name_fresh_keyring("Original".to_owned()).await)?;
        let (original, original_events) = keyring_in_use().await?;
        WasmFixture::js(manager.begin_local_keyring_creation("Joining").await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        let app_key = manager.unlocked_app_key()?;
        let founder = manager.own_keyring_member_keys(&app_key).await?;
        let signer = manager.ensure_signing_identity().await?;
        let keyring_id = KeyringId::generate()?;
        let request = EventId::from_sha256_hex(&"a".repeat(64))?;
        JoinReservation::publish(app_key.app_id(), &[JoinReservation::Hold(&request)]).await?;
        let directory = NookDatabase::load_keyring_directory().await?;
        let key_store = NookDatabase::load_local_key_store().await?;
        assert_eq!(directory.keyrings().len(), 2);
        let created_at = NookVaultManager::keyring_event_time()?;
        let sign = || KeyringEventSigning {
            signing_key: signer.signing_key(),
            created_at: &created_at,
        };
        let genesis = KeyringEvent::genesis(KeyringGenesisRequest {
            keyring_id: &keyring_id,
            founder,
            signing: sign(),
        })?;
        let valid = KeyringControlLog::new(keyring_id.clone())
            .insert(genesis)
            .map_err(|rejection| rejection.cause)?
            .log;
        let foreign = AppKey::generate()?;
        let bad_grant = KeyringControlOperation::VaultRegistered {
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
        let bytes = |log: &KeyringControlLog| -> anyhow::Result<Vec<EventStorageBytes>> {
            Ok(log
                .storage_bytes()?
                .into_iter()
                .map(|(_, value)| value)
                .collect())
        };
        let invalid_events = bytes(&invalid)?;
        assert_eq!(KeyringControlState::project(&invalid)?.vaults.len(), 1);
        assert!(
            manager
                .complete_join_from_log(KeyringJoinLog {
                    keyring_id: &keyring_id,
                    app_key: &app_key,
                    events: &invalid_events,
                    label: nook_core::AdoptedKeyringLabel::Kept,
                })
                .await
                .is_err()
        );
        assert_eq!(NookDatabase::load_keyring_directory().await?, directory);
        assert!(NookDatabase::load_local_key_store().await? == key_store);
        assert!(
            NookDatabase::load_keyring_log(&keyring_id)
                .await?
                .is_empty()
        );
        let events = bytes(&valid)?;
        for _ in 0..2 {
            assert_eq!(
                manager
                    .complete_join_from_log(KeyringJoinLog {
                        keyring_id: &keyring_id,
                        app_key: &app_key,
                        events: &events,
                        label: nook_core::AdoptedKeyringLabel::Kept,
                    })
                    .await?,
                NookKeyringJoinCompletion::Approved
            );
            let joined = NookDatabase::load_keyring_directory().await?;
            assert_eq!(joined.keyrings().len(), 2);
            assert_eq!(joined.selected()?.keyring_id, keyring_id);
            assert!(matches!(
                joined.selected()?.reservations(),
                JoinReservations::Clear
            ));
            assert_eq!(
                NookDatabase::load_keyring_log(&original)
                    .await?
                    .storage_bytes()?,
                original_events
            );
            assert_eq!(
                NookDatabase::load_keyring_log(&keyring_id)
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
    async fn a_fresh_browser_asks_to_join_a_keyring_in_a_folder_and_waits() -> anyhow::Result<()> {
        let folder = format!("join-{}", KeyringId::generate()?.as_str());
        let mut manager = NookVaultManager::new();
        // The keyring's founder keeps its control log in the folder.
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        WasmFixture::js(manager.ensure_keyring_control_log().await)?;
        let (family, events) = keyring_in_use().await?;
        let handles = LocalFolderHandles::current();
        handles.register_private_folder(&folder).await?;
        handles.write_keyring_log(&folder, &family, &events).await?;

        // Another browser, with a fresh key, finds it there and asks to join.
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        handles.register_private_folder(&folder).await?;
        let start = WasmFixture::js(
            manager
                .begin_keyring_join(family.as_str().to_owned(), "Family")
                .await,
        )?
        .decode()?;
        assert_eq!(start, NookKeyringConnectionStart::CurrentKey);
        let source = folder_source(&folder)?;
        let requested = WasmFixture::js(
            manager
                .request_keyring_join(&source, family.as_str().to_owned())
                .await,
        )?
        .decode()?;
        assert_eq!(requested.keyring_id, family.as_str());
        // Asking again reports the first request instead of writing another.
        let again = WasmFixture::js(
            manager
                .request_keyring_join(&source, family.as_str().to_owned())
                .await,
        )?
        .decode()?;
        assert_eq!(again, requested);

        // A pending signed request still reserves its applicant when this
        // browser rediscovers it, even after the local reservation is lost.
        let applicant = manager.unlocked_app_key()?;
        assert!(matches!(
            NookDatabase::load_keyring_directory()
                .await?
                .selected()?
                .reservations(),
            JoinReservations::Pending(_)
        ));
        let remote = source.decode()?;
        let events = manager
            .keyring_source(&remote)
            .await?
            .keyring_events(&family)
            .await?;
        let log = KeyringControlLog::new(family.clone())
            .union_storage_bytes(&events)
            .map_err(|r| r.cause)?;
        let requests = nook_core::ListedKeyringLog::applicant_events(&log, applicant.app_id())?;
        let first = requests
            .first()
            .ok_or_else(|| anyhow::anyhow!("missing request"))?;
        JoinReservation::publish(applicant.app_id(), &[JoinReservation::ReleaseDenied(first)])
            .await?;
        assert!(matches!(
            NookDatabase::load_keyring_directory()
                .await?
                .selected()?
                .reservations(),
            JoinReservations::Clear
        ));
        let location = source.decode()?;
        manager
            .keyring_source(&location)
            .await?
            .listing(applicant.app_id().as_str())
            .await?;
        let directory = NookDatabase::load_keyring_directory().await?;
        assert!(matches!(
            directory.selected()?.reservations(),
            JoinReservations::Pending(_)
        ));
        let applicant_id = directory.selected()?.keyring_id.clone();
        assert!(manager.name_fresh_keyring("Mine".to_owned()).await.is_err());
        assert!(manager.ensure_keyring_control_log().await.is_err());
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.unlock_passkey_fixture().await)?;
        for _ in 0..2 {
            assert_eq!(WasmFixture::js(manager.prepare_first_run_keyring("Mine").await)?,
                crate::manager::local_keyring::independent::NookFirstRunKeyringPreparation::ProtectSeparateKey);
            manager.cancel_local_keyring_creation();
            assert_eq!(NookDatabase::load_keyring_directory().await?, directory);
        }
        WasmFixture::js(manager.prepare_first_run_keyring("Mine").await)?;
        let setup = nook_core::DeviceKeyProtectionSetup::generate()?;
        WasmFixture::js(
            manager
                .finish_device_protection_with_mode(
                    vec![11; 48],
                    setup.user_handle().as_ref().to_vec(),
                    setup.prf_input().as_ref().to_vec(),
                    vec![12; 32],
                    nook_core::DeviceMode::AntiHacker,
                )
                .await,
        )?;
        WasmFixture::js(manager.name_fresh_keyring("Mine".to_owned()).await)?;
        let (mine, _) = keyring_in_use().await?;
        assert_ne!(mine, applicant_id);
        assert_ne!(manager.unlocked_app_key()?.app_id(), applicant.app_id());
        assert_eq!(
            NookDatabase::load_keyring_directory()
                .await?
                .keyrings()
                .len(),
            2
        );
        let mut manager = NookVaultManager::new();
        WasmFixture::js(
            manager
                .activate_local_keyring(applicant_id.to_string())
                .await,
        )?;
        WasmFixture::js(manager.unlock_passkey_fixture().await)?;
        assert_eq!(manager.unlocked_app_key()?.app_id(), applicant.app_id());
        assert!(
            NookDatabase::load_keyring_log(&applicant_id)
                .await?
                .is_empty()
        );
        assert!(!NookDatabase::load_keyring_log(&mine).await?.is_empty());

        // No device answered yet: completing changes nothing.
        let completion = WasmFixture::js(
            manager
                .complete_keyring_join(&source, family.as_str().to_owned())
                .await,
        )?
        .decode()?;
        assert_eq!(completion, NookKeyringJoinCompletion::Pending);
        // A keyring the folder holds no log for cannot be completed.
        assert!(
            manager
                .complete_keyring_join(&source, KeyringId::generate()?.as_str().to_owned())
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
    async fn a_device_of_the_keyring_approves_one_asking_app_and_denies_another()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        WasmFixture::js(manager.ensure_keyring_control_log().await)?;
        let (family, _) = keyring_in_use().await?;
        let approved = asking_app(&family).await?;
        let denied = asking_app(&family).await?;

        WasmFixture::js(
            manager
                .approve_keyring_join(approved.as_str().to_owned())
                .await,
        )?;
        WasmFixture::js(manager.deny_keyring_join(denied.as_str().to_owned()).await)?;

        let state = KeyringControlState::project(&NookDatabase::load_keyring_log(&family).await?)?;
        assert!(state.member(&approved).is_some());
        assert!(state.pending_join(&approved).is_none());
        assert!(state.member(&denied).is_none());
        assert!(state.denied_joins.contains(&denied));
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
