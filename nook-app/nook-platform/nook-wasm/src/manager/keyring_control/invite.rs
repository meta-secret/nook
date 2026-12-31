//! One-time keyring invites: a member issues a passphrase-encrypted code
//! that carries the invite key and every owned vault's DEK; its holder signs
//! itself into the keyring with them. No member approves the join.

use crate::TypedInput;
use crate::error::{InviteJoinError, SwitchBack};
use crate::manager::session::DeviceAuthentication;
use crate::manager::{PreparedProvider, ProviderPreparation};
use crate::storage::drive::DriveStorageClient;
use crate::storage::drive::invite::InviteCleanup;
use crate::storage::keyring::ProtectedKeyringLookup;
use crate::types::TypedBoundaryError;
use nook_core::{DriveInvite, DriveInvitePassphrase, ProviderSecretText};
use nook_core::{InviteGrant, InviteJoinStep, ProviderJoinStep};
use std::mem;

use js_sys::Date;
use nook_core::{
    CheckedEnrollmentEnvelope, CheckedEnrollmentIssuance, EnrollmentInvite, EnrollmentInviteVault,
    EnrollmentIssuance, EnrollmentLinkInput, EventId, InviteSigningSeed, IsoTimestamp,
    KeyringControlOperation, KeyringControlState, KeyringEventInsertStatus, KeyringEventSigning,
    KeyringId, KeyringInviteId, KeyringInviteIssue, KeyringInviteJoin, KeyringMemberKeys,
    KeyringVaultEventId, OpenedVaultDek, ReplicatedKeyringStanding, StorageMode, VaultKeys,
};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::manager::NookVaultManager;
use crate::storage::keyring_log::KeyringLogWrite;
use crate::{NookDatabase, NookEnrollmentIssueInput, NookError};

/// How long an issued invite may be used. The joining client enforces it;
/// the keyring log enforces that an invite is used once.
const INVITE_LIFETIME_MILLISECONDS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// Named values a joiner needs to sign itself in at the current provider.
struct InviteJoinAtProvider<'a> {
    invite: &'a EnrollmentInvite,
}

struct JoinContext {
    grant: InviteGrant,
    switch_back: SwitchBack,
}

struct JoinFailure {
    step: InviteJoinStep,
    source: NookError,
}

impl JoinFailure {
    fn at(step: ProviderJoinStep) -> impl FnOnce(NookError) -> Self {
        move |source| Self {
            step: InviteJoinStep::Provider(step),
            source,
        }
    }

    fn with_grant(self, context: JoinContext) -> NookError {
        let JoinContext { grant, switch_back } = context;
        NookError::InviteJoin(Box::new(InviteJoinError {
            grant,
            step: self.step,
            source: self.source,
            switch_back,
        }))
    }
}

impl<E: Into<NookError>> From<E> for JoinFailure {
    fn from(error: E) -> Self {
        Self::at(ProviderJoinStep::KeyringJoin)(error.into())
    }
}

/// The join an invite holder signs: its own member keys, proven with the
/// invite key, and the vault DEKs the invite carries wrapped to it.
pub(super) struct InviteJoinOperation<'a> {
    pub(super) keyring_id: &'a KeyringId,
    pub(super) invite: &'a EnrollmentInvite,
    pub(super) member: &'a KeyringMemberKeys,
}

impl InviteJoinOperation<'_> {
    pub(super) fn operation(&self) -> Result<KeyringControlOperation, NookError> {
        let invite_key = self.invite.signing_seed.signing_key()?;
        let epochs = self
            .invite
            .vaults
            .iter()
            .map(|vault| EventId::parse(vault.key_epoch.as_str()))
            .collect::<Result<Vec<_>, _>>()?;
        let keys = self
            .invite
            .vaults
            .iter()
            .map(EnrollmentInviteVault::keys)
            .collect::<Vec<VaultKeys>>();
        let vaults = self
            .invite
            .vaults
            .iter()
            .zip(epochs.iter().zip(keys.iter()))
            .map(|(vault, (key_epoch, keys))| OpenedVaultDek {
                store_id: &vault.store_id,
                key_epoch,
                keys,
            })
            .collect::<Vec<_>>();
        Ok(KeyringInviteJoin {
            keyring_id: self.keyring_id,
            invite_id: &self.invite.invite_id,
            invite_key: &invite_key,
            member: self.member,
            vaults: &vaults,
        }
        .operation()?)
    }
}

impl NookVaultManager {
    /// Bind and join both recheck the unlocked app and its stored protection.
    /// A session reporting "unlocked" alone can also be a device passphrase session.
    pub(in crate::manager) async fn require_drive_invite_passkey(&self) -> Result<(), NookError> {
        let app = self.unlocked_app_key()?;
        if self.device.authentication == DeviceAuthentication::Passkey
            && let ProtectedKeyringLookup::Configured(identity) =
                self.load_protected_local_keyring().await?
            && &identity.app_id == app.app_id()
            && DeviceAuthentication::from(&identity.wrapped_identity)
                == DeviceAuthentication::Passkey
        {
            return Ok(());
        }
        Err(NookError::Refusal(
            nook_core::Refusal::DeviceProtectionAuthorizationRequired,
        ))
    }

    fn invite_expiry() -> Result<IsoTimestamp, NookError> {
        let expires = Date::new_0();
        expires.set_time(Date::now() + INVITE_LIFETIME_MILLISECONDS);
        IsoTimestamp::parse(&String::from(expires.to_iso_string())).map_err(Into::into)
    }

    async fn join_by_invite_at_current_provider(
        &mut self,
        request: InviteJoinAtProvider<'_>,
    ) -> Result<(), JoinFailure> {
        let invite = request.invite;
        let app_key = self.unlocked_app_key()?;
        let keyring_id = Self::current_keyring_id(&app_key).await?;
        let (log, _) = self
            .union_keyring_log_with_current_provider(&keyring_id)
            .await
            .map_err(JoinFailure::at(ProviderJoinStep::RemoteKeyringFetch))?;
        if log.is_empty() {
            return Err(JoinFailure::at(ProviderJoinStep::RemoteKeyringFetch)(
                NookError::Refusal(nook_core::Refusal::Invite(
                    nook_core::InviteRefusal::KeyringNotVisible,
                )),
            ));
        }
        let state = KeyringControlState::project(&log)?;
        match ReplicatedKeyringStanding::of(&state, app_key.app_id()) {
            ReplicatedKeyringStanding::ActiveMember => return Ok(()),
            ReplicatedKeyringStanding::Revoked => {
                return Err(NookError::Refusal(nook_core::Refusal::Invite(
                    nook_core::InviteRefusal::InstallationRemoved,
                ))
                .into());
            }
            ReplicatedKeyringStanding::PendingJoin | ReplicatedKeyringStanding::NotListed => {}
        }
        if log
            .invite_claimant(&invite.invite_id)
            .is_some_and(|claimant| claimant != app_key.app_id())
        {
            return Err(NookError::Refusal(nook_core::Refusal::Invite(
                nook_core::InviteRefusal::AlreadyUsed,
            ))
            .into());
        }
        let issued = log
            .issued_invite_now(&invite.invite_id)
            .ok_or(NookError::Refusal(nook_core::Refusal::Invite(
                nook_core::InviteRefusal::NotPublished,
            )))?;
        // An unreadable expiry counts as expired.
        let expires_at = Date::parse(issued.expires_at.as_str());
        if expires_at.is_nan() || Date::now() > expires_at {
            return Err(NookError::Refusal(nook_core::Refusal::Invite(
                nook_core::InviteRefusal::Expired,
            ))
            .into());
        }
        let member = self.own_keyring_member_keys(&app_key).await?;
        let signing = self.ensure_signing_identity().await?;
        let now = Self::keyring_event_time()?;
        let operation = InviteJoinOperation {
            keyring_id: &keyring_id,
            invite,
            member: &member,
        }
        .operation()?;
        let event = log.build_append(
            vec![operation],
            &KeyringEventSigning {
                signing_key: signing.signing_key(),
                created_at: &now,
            },
        )?;
        let event_id = event.id()?;
        let bytes = event.serialize_storage_yaml()?;
        let inserted = log.insert(event).map_err(|rejection| rejection.cause)?;
        if inserted.status != KeyringEventInsertStatus::Applied {
            return Err(NookError::Refusal(nook_core::Refusal::Invite(
                nook_core::InviteRefusal::NotAccepted,
            ))
            .into());
        }
        NookDatabase::save_keyring_events(KeyringLogWrite {
            keyring_id: &keyring_id,
            events: &[(event_id, bytes)],
        })
        .await
        .map_err(JoinFailure::at(ProviderJoinStep::LocalSave))?;
        let (merged, _) = self
            .union_keyring_log_with_current_provider(&keyring_id)
            .await
            .map_err(JoinFailure::at(ProviderJoinStep::JoinConfirmation))?;
        match merged.invite_claimant(&invite.invite_id) {
            Some(claimant) if claimant == app_key.app_id() => Ok(()),
            Some(_) => Err(NookError::Refusal(nook_core::Refusal::Invite(
                nook_core::InviteRefusal::AlreadyUsed,
            ))),
            None => Err(NookError::Refusal(nook_core::Refusal::Invite(
                nook_core::InviteRefusal::NotAccepted,
            ))),
        }
        .map_err(JoinFailure::at(ProviderJoinStep::JoinConfirmation))
    }
}

/// The sender consumes this handle only after the signed keyring event has
/// synced. Dropping it before publication wipes the credential and phrase.
#[wasm_bindgen]
pub struct NookPreparedDriveInvite {
    code: String,
    passphrase: DriveInvitePassphrase,
    credential: ProviderSecretText,
}

#[wasm_bindgen]
impl NookPreparedDriveInvite {
    #[wasm_bindgen]
    pub async fn publish(self) -> Result<NookDriveInvite, crate::NookRejection> {
        let drive = DriveStorageClient::new(&self.credential);
        let previous = drive.invite_slot().await?;
        let cleanup = drive.publish_invite(previous, &self.code).await?;
        Ok(NookDriveInvite {
            code: self.code,
            passphrase: self.passphrase,
            cleanup,
        })
    }
}

#[wasm_bindgen]
pub struct NookDriveInvite {
    code: String,
    passphrase: DriveInvitePassphrase,
    cleanup: InviteCleanup,
}

#[wasm_bindgen]
impl NookDriveInvite {
    #[wasm_bindgen(getter, js_name = cleanupWarning)]
    pub fn cleanup_warning(&self) -> bool {
        self.cleanup == InviteCleanup::PreviousFileRetained
    }

    #[wasm_bindgen(getter)]
    pub fn code(&self) -> String {
        self.code.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn passphrase(&self) -> String {
        self.passphrase.as_str().to_owned()
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen]
    pub async fn issue_drive_invite(
        &mut self,
        input: &NookEnrollmentIssueInput,
        access_token: String,
    ) -> Result<NookPreparedDriveInvite, crate::NookRejection> {
        let credential = DriveStorageClient::access_token(&zeroize::Zeroizing::new(access_token))?;
        let drive = DriveStorageClient::new(&credential);
        let account = drive.invite_account().await?;
        DriveInvite::check_recipient(input.drive_providers(), &account)?;
        let invite = self.record_keyring_invite().await?;
        let (code, passphrase) = DriveInvite::issue(
            input.to_core(invite)?,
            &account,
            &Self::keyring_event_time()?,
        )?;
        Ok(NookPreparedDriveInvite {
            code,
            passphrase,
            credential,
        })
    }

    /// Issue a one-time invite into this keyring: record it in the keyring
    /// log, then seal the invite key and every owned vault's current DEK into
    /// a passphrase-encrypted enrollment code. Fails when this installation
    /// cannot open an owned vault.
    #[wasm_bindgen]
    pub async fn issue_keyring_invite_code(
        &mut self,
        input: &NookEnrollmentIssueInput,
        passphrase: String,
    ) -> Result<String, crate::NookRejection> {
        let passphrase = zeroize::Zeroizing::new(passphrase);
        let invite = self.record_keyring_invite().await?;
        Ok(EnrollmentIssuance {
            input: &input.to_core(invite)?,
            password: &passphrase,
            entry_label: "",
        }
        .check()
        .and_then(CheckedEnrollmentIssuance::issue)?)
    }

    async fn record_keyring_invite(&mut self) -> Result<EnrollmentInvite, NookError> {
        let state = self.current_keyring_state().await?;
        let opened = self.opened_keyring_vault_keys(&state)?;
        let invite_id = KeyringInviteId::generate()?;
        let signing_seed = InviteSigningSeed::generate()?;
        let invite_key = signing_seed.signing_key()?;
        let expires_at = Self::invite_expiry()?;
        let vaults = opened
            .into_iter()
            .map(|(store_id, key_epoch, keys)| {
                Ok(EnrollmentInviteVault {
                    store_id,
                    key_epoch: KeyringVaultEventId::parse(key_epoch.as_str())?,
                    secrets_key: keys.secrets_key,
                    members_key: keys.members_key,
                })
            })
            .collect::<Result<Vec<_>, NookError>>()?;
        self.append_keyring_operations(vec![
            KeyringInviteIssue {
                invite_id: &invite_id,
                invite_key: &invite_key,
                expires_at: &expires_at,
            }
            .into(),
        ])
        .await?;
        Ok(EnrollmentInvite {
            invite_id,
            signing_seed,
            vaults,
        })
    }

    #[wasm_bindgen]
    pub async fn bind_local_keyring_to_drive_invitation(
        &mut self,
        keyring_id: String,
        keyring_label: String,
    ) -> Result<(), crate::NookRejection> {
        self.require_drive_invite_passkey().await?;
        self.bind_local_keyring_to_invitation(keyring_id, keyring_label)
            .await
    }

    #[wasm_bindgen]
    pub async fn join_keyring_with_drive_invite(
        &mut self,
        code: String,
        passphrase: String,
        connection: &tsify::Ts<crate::NookStorageConnection>,
        grant: &tsify::Ts<InviteGrant>,
    ) -> Result<(), crate::NookRejection> {
        let passphrase = DriveInvitePassphrase::from(passphrase);
        self.require_drive_invite_passkey().await?;
        if !matches!(
            grant.decode()?,
            InviteGrant::SharedSignIn {
                provider: StorageMode::GoogleDrive,
                ..
            }
        ) {
            return Err(TypedBoundaryError::Input.into());
        }
        self.join_with_phrase(&code, InvitePhrase::Drive(passphrase), connection, grant)
            .await
    }

    /// The joining installation signs itself into the invited keyring with
    /// the code's invite key and vault DEKs, through the mount the code names.
    /// The code is decrypted here, so its keys never reach JavaScript.
    #[wasm_bindgen]
    pub async fn join_keyring_with_invite(
        &mut self,
        code: String,
        passphrase: String,
        connection: &tsify::Ts<crate::NookStorageConnection>,
        grant: &tsify::Ts<InviteGrant>,
    ) -> Result<(), crate::NookRejection> {
        let phrase = InvitePhrase::Manual(zeroize::Zeroizing::new(passphrase));
        self.join_with_phrase(&code, phrase, connection, grant)
            .await
    }
}

enum InvitePhrase {
    Manual(zeroize::Zeroizing<String>),
    Drive(DriveInvitePassphrase),
}

impl NookVaultManager {
    async fn join_with_phrase(
        &mut self,
        code: &str,
        phrase: InvitePhrase,
        connection: &tsify::Ts<crate::NookStorageConnection>,
        grant: &tsify::Ts<InviteGrant>,
    ) -> Result<(), crate::NookRejection> {
        let connection = connection.decode()?;
        let grant = grant.decode()?;
        match grant {
            InviteGrant::ProviderKey { provider } | InviteGrant::SharedSignIn { provider, .. }
                if provider == StorageMode::from(&connection) => {}
            _ => return Err(TypedBoundaryError::Input.into()),
        }
        let payload = match phrase {
            InvitePhrase::Drive(words) => words.decrypt(code),
            InvitePhrase::Manual(password) => {
                let normalized = EnrollmentLinkInput { input: code }.normalize();
                CheckedEnrollmentEnvelope::parse(&normalized)
                    .and_then(|envelope| envelope.decrypt(&password))
            }
        }
        .map_err(|source| {
            JoinFailure {
                step: InviteJoinStep::PayloadDecryption,
                source: source.into(),
            }
            .with_grant(JoinContext {
                grant,
                switch_back: SwitchBack::NotRequired,
            })
        })?;

        // Validate before changing the active session. A 401 here leaves
        // both the previous provider and the outbox untouched.
        let prepared = PreparedProvider::prepare(ProviderPreparation {
            connection: &connection,
            status: &self.status.tx,
        })
        .await
        .map_err(|source| {
            JoinFailure::at(ProviderJoinStep::TokenValidation)(source).with_grant(JoinContext {
                grant,
                switch_back: SwitchBack::NotRequired,
            })
        })?;
        let original_mode = StorageMode::from(&self.storage);
        let original_outbox = mem::take(&mut self.sync_outbox);
        let vault_name = self.vault.vault_name.clone();
        let original_provider = self.install_storage(crate::manager::StorageInstallation {
            prepared,
            connection: &connection,
        });
        self.vault.vault_name = vault_name;
        let result = self
            .join_by_invite_at_current_provider(InviteJoinAtProvider {
                invite: &payload.invite,
            })
            .await;
        // Move the exact prior handle back. This cannot fail or substitute
        // a second provider failure for the cause that stopped the join.
        if result.is_err() || original_mode == StorageMode::Local {
            self.storage.provider = original_provider;
        }
        if result.is_err() || StorageMode::from(&connection) == StorageMode::Local {
            self.sync_outbox = original_outbox;
        }
        let switch_back = match (original_mode, StorageMode::from(&connection)) {
            (StorageMode::Local, StorageMode::Local) => SwitchBack::NotRequired,
            _ => SwitchBack::Restored,
        };
        result.map_err(|failure| {
            failure
                .with_grant(JoinContext { grant, switch_back })
                .into()
        })
    }
}
