//! Joining a keyring by request: a member's answer, and how the asking
//! installation completes once it is answered. A member can also add an app
//! it was shown directly, as the web app adds the browser extension that
//! connects to it; that app completes the same way.
//!
//! A member approves a pending request with every vault of the keyring at
//! its current key epoch, each DEK opened through the member's own envelope
//! and wrapped to the joiner, or denies it. The asking installation reads the
//! log again: once its app key is a member, its fresh local keyring takes
//! the keyring's original id, the same adoption an invite join uses.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_auth2::{
    AppId, AppKey, KeyringConnectionKey, KeyringDirectory, KeyringId, KeyringInvitationBinding,
    KeyringInvitationBindingRequest, KeyringPublicName, LocalKeyringLog, MultiDeviceError,
};
use nook_event_log::{
    EventError, KeyringApprovalRequest, KeyringControlOperation, KeyringControlState,
    KeyringMemberAddition, KeyringMemberKeys, KeyringNaming, MemberDevice, SigningIdentity,
};

use super::keyring_control::ReplicatedKeyringStanding;
use super::opened_keyring_vaults::OpenedKeyringVaults;
use crate::errors::VaultResult;

/// A member's answer to one installation asking to join its keyring.
pub struct KeyringJoinAnswer<'a> {
    pub state: &'a KeyringControlState,
    /// The answering member's own app key.
    pub approver: &'a AppKey,
    /// The app key that asked to join.
    pub app_id: &'a AppId,
}

impl KeyringJoinAnswer<'_> {
    fn require_member(&self) -> VaultResult<()> {
        if self.state.member(self.approver.app_id()).is_none() {
            return Err(EventError::KeyringControlInvalid(
                "only a member of the keyring answers its join requests".to_owned(),
            )
            .into());
        }
        Ok(())
    }

    /// Approve the request: admit the app key with every vault DEK wrapped
    /// to it, and re-seal the keyring's name so the joiner reads it too.
    pub fn approval(&self) -> VaultResult<Vec<KeyringControlOperation>> {
        self.require_member()?;
        let opened = OpenedKeyringVaults::open(self.state, self.approver)?;
        let vaults = opened.deks();
        let mut operations = vec![self.state.approval_operation(&KeyringApprovalRequest {
            app_id: self.app_id,
            vaults: &vaults,
        })?];
        if let KeyringPublicName::Unpublished = self.state.public_name
            && let Some(sealed) = self.state.sealed_name_for(self.approver.app_id())
        {
            let name = self.approver.open_utf8(sealed)?;
            let joining = self
                .state
                .pending_join(self.app_id)
                .map(|request| &request.member);
            operations.push(self.state.naming_operation(&KeyringNaming {
                name: name.as_str(),
                joining,
            })?);
        }
        Ok(operations)
    }

    /// Deny the request. The app key stays outside the keyring.
    pub fn denial(&self) -> VaultResult<KeyringControlOperation> {
        self.require_member()?;
        Ok(self.state.denial_operation(self.app_id)?)
    }
}

/// A member adding an app it was shown directly, with no request from it.
pub struct KeyringMemberAdd<'a> {
    pub state: &'a KeyringControlState,
    /// The adding member's own app key.
    pub approver: &'a AppKey,
    /// The app's keys, as its connect request carried them.
    pub member: &'a KeyringMemberKeys,
}

impl KeyringMemberAdd<'_> {
    /// Add the app with every vault DEK encrypted to its key, and re-seal
    /// the keyring's name so it reads it too. An app shown directly runs on
    /// the adding member's device, as the browser extension runs in the
    /// browser of the web app it connects to, so it adds no device.
    pub fn addition(&self) -> VaultResult<Vec<KeyringControlOperation>> {
        let answer = KeyringJoinAnswer {
            state: self.state,
            approver: self.approver,
            app_id: &self.member.app_id,
        };
        answer.require_member()?;
        let opened = OpenedKeyringVaults::open(self.state, self.approver)?;
        let vaults = opened.deks();
        let mut operations = vec![self.state.addition_operation(&KeyringMemberAddition {
            member: self.member,
            vaults: &vaults,
            device: &MemberDevice::SameAs {
                app_id: self.approver.app_id().clone(),
            },
        })?];
        if let KeyringPublicName::Unpublished = self.state.public_name
            && let Some(sealed) = self.state.sealed_name_for(self.approver.app_id())
        {
            let name = self.approver.open_utf8(sealed)?;
            operations.push(self.state.naming_operation(&KeyringNaming {
                name: name.as_str(),
                joining: Some(self.member),
            })?);
        }
        Ok(operations)
    }
}

/// Which app key asks to join a keyring.
pub struct KeyringJoinKey<'a> {
    pub directory: &'a KeyringDirectory,
    /// The unlocked app key.
    pub app_key: &'a AppKey,
    /// The keyring to ask.
    pub invited: &'a KeyringId,
    /// The control log of the app key's current local keyring.
    pub local_log: LocalKeyringLog,
}

impl KeyringJoinKey<'_> {
    /// A fresh key asks itself, as an invite join needs. A key that already
    /// belongs to a keyring needs a new one, protected for this keyring.
    /// A key already bound to the keyring, or a keyring another key here
    /// holds, is refused.
    pub fn choose(&self) -> VaultResult<KeyringConnectionKey> {
        match self
            .directory
            .invitation_binding(&KeyringInvitationBindingRequest {
                app_key: self.app_key,
                invited: self.invited,
                local_log: self.local_log,
            }) {
            Ok(KeyringInvitationBinding::Adopt { .. }) => Ok(KeyringConnectionKey::CurrentAppKey),
            Ok(KeyringInvitationBinding::AlreadyBound) => Err(EventError::KeyringControlInvalid(
                "this browser already belongs to the keyring".to_owned(),
            )
            .into()),
            Err(MultiDeviceError::AppKeyBelongsToAnotherKeyring { .. }) => {
                Ok(KeyringConnectionKey::NewAppKey)
            }
            Err(refused) => Err(refused.into()),
        }
    }
}

/// Where one app key's request to join a keyring stands in its log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringJoinProgress {
    /// No member answered the request yet.
    Pending,
    /// A member approved it: the app key is a member.
    Approved,
    /// A member denied it.
    Denied,
    /// The app key was a member and was removed.
    Revoked,
    /// The log holds no request from the app key.
    NotRequested,
}

impl KeyringJoinProgress {
    #[must_use]
    pub fn of(state: &KeyringControlState, app_id: &AppId) -> Self {
        match ReplicatedKeyringStanding::of(state, app_id) {
            ReplicatedKeyringStanding::ActiveMember => Self::Approved,
            ReplicatedKeyringStanding::Revoked => Self::Revoked,
            ReplicatedKeyringStanding::PendingJoin => Self::Pending,
            ReplicatedKeyringStanding::NotListed if state.denied_joins.contains(app_id) => {
                Self::Denied
            }
            ReplicatedKeyringStanding::NotListed => Self::NotRequested,
        }
    }
}

/// The asking installation reads the keyring's log again.
pub struct KeyringJoinCompletion<'a> {
    pub directory: &'a KeyringDirectory,
    /// The app key that asked; its fresh local keyring holds it.
    pub app_key: &'a AppKey,
    /// The local signer must match the approved member before rebinding.
    pub signer: &'a SigningIdentity,
    /// The keyring's log, as the provider holds it now.
    pub state: &'a KeyringControlState,
    /// The control log of the app key's current local keyring.
    pub local_log: LocalKeyringLog,
}

/// What completing a join changes on this browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyringJoinCompletionPlan {
    /// No member answered yet; nothing changes.
    Pending,
    /// A member denied the request; nothing changes.
    Denied,
    /// The app key is a member: bind its local keyring to the keyring's
    /// original id, then cache the replicated membership and DEK grants.
    Join(KeyringInvitationBinding),
}

impl KeyringJoinCompletion<'_> {
    /// Decide the completion. A removed key, a log without its request, or a
    /// local keyring that already belongs elsewhere is refused.
    pub fn plan(&self) -> VaultResult<KeyringJoinCompletionPlan> {
        match KeyringJoinProgress::of(self.state, self.app_key.app_id()) {
            KeyringJoinProgress::Pending => Ok(KeyringJoinCompletionPlan::Pending),
            KeyringJoinProgress::Denied => Ok(KeyringJoinCompletionPlan::Denied),
            KeyringJoinProgress::Approved => {
                let member = self
                    .state
                    .member(self.app_key.app_id())
                    .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
                if member.keys.signing_public_key != self.signer.public_key() {
                    return Err(MultiDeviceError::PasskeySignerNotListed {
                        keyring_id: self.state.keyring_id.to_string(),
                    }
                    .into());
                }
                Ok(KeyringJoinCompletionPlan::Join(
                    self.directory
                        .invitation_binding(&KeyringInvitationBindingRequest {
                            app_key: self.app_key,
                            invited: &self.state.keyring_id,
                            local_log: self.local_log,
                        })?,
                ))
            }
            KeyringJoinProgress::Revoked => Err(EventError::KeyringControlInvalid(
                "this app key was removed from the keyring".to_owned(),
            )
            .into()),
            KeyringJoinProgress::NotRequested => Err(EventError::KeyringControlInvalid(
                "the keyring log holds no join request from this app key".to_owned(),
            )
            .into()),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::too_many_lines)]

    use super::*;
    use crate::errors::VaultError;
    use crate::{
        EventStorageBytes, KeyringControlLog, KeyringControlSnapshot,
        KeyringControlSnapshotRequest, KeyringControlStanding, KeyringEvent, KeyringEventSigning,
        KeyringGenesisRequest, KeyringJoinRequestPlan, KeyringMemberKeys, KeyringVaultRegistration,
        ProviderKeyringJoinRequest, ReplicatedMembershipRequest, SigningIdentity,
    };
    use nook_auth2::{
        AdoptedKeyringLabel, IsoTimestamp, KeyringCreation, KeyringVaultKeyOpening, MemberLabel,
        MemberLabelState, ReplicatedKeyringAdoption, ReplicatedKeyringMembership,
    };
    use nook_auth2::{StoreId, VaultKeys};
    use nook_event_log::MemberVaultDek;
    use nook_event_log::{EventId, KeyringVaultDekLookup, OpenedVaultDek};

    struct Device {
        app: AppKey,
        signer: SigningIdentity,
    }

    impl Device {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                app: AppKey::generate()?,
                signer: SigningIdentity::generate()?.0,
            })
        }

        fn keys(&self, label: &str) -> KeyringMemberKeys {
            KeyringMemberKeys {
                app_id: self.app.app_id().clone(),
                encryption_public_key: self.app.public_key(),
                signing_public_key: self.signer.public_key(),
                label: MemberLabel::from_trusted(label.to_owned()),
            }
        }
    }

    /// A keyring at a provider: its founder, two vaults, and its log.
    struct JoiningKeyring {
        founder: Device,
        log: KeyringControlLog,
        vaults: Vec<(StoreId, VaultKeys)>,
        at: IsoTimestamp,
    }

    impl JoiningKeyring {
        fn with_two_vaults() -> anyhow::Result<Self> {
            let founder = Device::new()?;
            let at = IsoTimestamp::from_trusted("2026-10-27T09:00:00Z".to_owned());
            let keyring_id = KeyringId::generate()?;
            let log = KeyringControlLog::new(keyring_id.clone())
                .insert(KeyringEvent::genesis(KeyringGenesisRequest {
                    keyring_id: &keyring_id,
                    founder: founder.keys("Laptop"),
                    signing: KeyringEventSigning {
                        signing_key: founder.signer.signing_key(),
                        created_at: &at,
                    },
                })?)?
                .log;
            let mut keyring = Self {
                founder,
                log,
                vaults: Vec::new(),
                at,
            };
            let epochs = [
                "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo",
                "sha256u:zMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMw",
            ];
            for epoch in epochs {
                let store_id = StoreId::generate()?;
                let keys = VaultKeys::generate()?;
                let key_epoch = EventId::parse(epoch)?;
                let register =
                    keyring
                        .state()?
                        .vault_registration_operation(KeyringVaultRegistration {
                            dek: OpenedVaultDek {
                                store_id: &store_id,
                                key_epoch: &key_epoch,
                                keys: &keys,
                            },
                        })?;
                keyring.append_by_founder(vec![register])?;
                keyring.vaults.push((store_id, keys));
            }
            Ok(keyring)
        }

        fn state(&self) -> anyhow::Result<KeyringControlState> {
            Ok(KeyringControlState::project(&self.log)?)
        }

        fn append_by_founder(
            &mut self,
            operations: Vec<KeyringControlOperation>,
        ) -> anyhow::Result<()> {
            let event = self.log.build_append(
                operations,
                &KeyringEventSigning {
                    signing_key: self.founder.signer.signing_key(),
                    created_at: &self.at,
                },
            )?;
            self.log = self.log.clone().insert(event)?.log;
            Ok(())
        }

        fn name(&mut self, name: &str) -> anyhow::Result<()> {
            let naming = self.state()?.naming_operation(&KeyringNaming {
                name,
                joining: None,
            })?;
            self.append_by_founder(vec![naming])
        }

        /// The asking device writes its self-signed request at the provider.
        fn receive_request(&mut self, asking: &Device) -> anyhow::Result<()> {
            let events = self
                .log
                .storage_bytes()?
                .into_iter()
                .map(|(_, bytes)| bytes)
                .collect::<Vec<EventStorageBytes>>();
            let KeyringJoinRequestPlan::Write(write) = (ProviderKeyringJoinRequest {
                keyring_id: self.log.keyring_id(),
                events: &events,
                member: &asking.keys("Phone"),
                signing: &asking.signer,
                created_at: &self.at,
            })
            .plan()?
            else {
                anyhow::bail!("a device outside the keyring must write its request");
            };
            let event = KeyringEvent::parse_storage_bytes(&write.bytes)?;
            self.log = self.log.clone().insert(event)?.log;
            Ok(())
        }

        fn answer<'a>(
            &'a self,
            state: &'a KeyringControlState,
            asking: &'a Device,
        ) -> KeyringJoinAnswer<'a> {
            KeyringJoinAnswer {
                state,
                approver: &self.founder.app,
                app_id: asking.app.app_id(),
            }
        }
    }

    /// A browser whose keyring in use already has a vault, and a fresh local
    /// keyring protecting the app key that asks to join another keyring.
    struct Browser {
        directory: KeyringDirectory,
        in_use: KeyringId,
        in_use_vault: StoreId,
        in_use_key: AppKey,
        asking_local: KeyringId,
    }

    impl Browser {
        fn with_keyring_in_use_and(asking: &Device) -> anyhow::Result<Self> {
            let in_use_key = AppKey::generate()?;
            let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
                label: "Personal",
                app_key: &in_use_key,
                member_label: MemberLabelState::Unnamed,
            })?;
            let in_use = created.keyring_id;
            let keys = VaultKeys::generate()?;
            let in_use_vault = StoreId::generate()?;
            let directory =
                created
                    .directory
                    .apply_replicated_membership(&ReplicatedKeyringMembership {
                        public_name: &KeyringPublicName::Unpublished,
                        keyring_id: &in_use,
                        app_key: &in_use_key,
                        members: vec![nook_auth2::KeyringMember {
                            app_id: in_use_key.app_id().clone(),
                            auth_id: in_use_key.auth_id(),
                            public_key: in_use_key.public_key(),
                            signing_public_key: SigningIdentity::generate()?.0.public_key(),
                            label: MemberLabelState::Unnamed,
                        }],
                        revoked: Vec::new(),
                        own_grants: vec![nook_auth2::ReplicatedVaultGrant {
                            store_id: in_use_vault.clone(),
                            secrets_envelope: in_use_key
                                .public_key()
                                .seal_bytes(keys.secrets_key.as_str().as_bytes())?,
                            members_envelope: in_use_key
                                .public_key()
                                .seal_bytes(keys.members_key.as_str().as_bytes())?,
                        }],
                        removed_vaults: Vec::new(),
                    })?;
            let fresh = directory.create_keyring(KeyringCreation {
                label: "Work",
                app_key: &asking.app,
                member_label: MemberLabelState::Unnamed,
            })?;
            Ok(Self {
                directory: fresh.directory,
                in_use,
                in_use_vault,
                in_use_key,
                asking_local: fresh.keyring_id,
            })
        }

        fn completion(
            &self,
            asking: &Device,
            state: &KeyringControlState,
        ) -> anyhow::Result<KeyringJoinCompletionPlan> {
            Ok(KeyringJoinCompletion {
                directory: &self.directory,
                app_key: &asking.app,
                signer: &asking.signer,
                state,
                local_log: LocalKeyringLog::Empty,
            }
            .plan()?)
        }

        /// What the browser does with a `Join` plan: the same adoption an
        /// invite join uses, then the replicated membership.
        fn join(
            mut self,
            asking: &Device,
            state: &KeyringControlState,
            binding: &KeyringInvitationBinding,
        ) -> anyhow::Result<Self> {
            if let KeyringInvitationBinding::Adopt { local_keyring_id } = binding {
                self.directory =
                    self.directory
                        .adopt_replicated_keyring(&ReplicatedKeyringAdoption {
                            local_keyring_id,
                            replicated_keyring_id: &state.keyring_id,
                            label: AdoptedKeyringLabel::Kept,
                        })?;
            }
            let projection = ReplicatedMembershipRequest {
                state,
                app_key: &asking.app,
            }
            .project()?;
            self.directory =
                self.directory
                    .apply_replicated_membership(&ReplicatedKeyringMembership {
                        public_name: &KeyringPublicName::Unpublished,
                        keyring_id: &state.keyring_id,
                        app_key: &asking.app,
                        members: projection.members,
                        revoked: projection.revoked,
                        own_grants: projection.own_grants,
                        removed_vaults: projection.removed_vaults,
                    })?;
            Ok(self)
        }
    }

    #[test]
    fn a_join_request_is_approved_with_every_vault_dek_of_the_keyring() -> anyhow::Result<()> {
        let mut keyring = JoiningKeyring::with_two_vaults()?;
        keyring.name("Family")?;
        let asking = Device::new()?;
        keyring.receive_request(&asking)?;

        let state = keyring.state()?;
        let approval = keyring.answer(&state, &asking).approval()?;
        keyring.append_by_founder(approval)?;

        let state = keyring.state()?;
        assert!(state.member(asking.app.app_id()).is_some());
        assert!(state.pending_joins.is_empty());
        for (store_id, keys) in &keyring.vaults {
            let vault = state
                .vault(store_id)
                .ok_or_else(|| anyhow::anyhow!("the vault stays registered"))?;
            let KeyringVaultDekLookup::Granted(dek) = vault.current_dek_for(asking.app.app_id())
            else {
                anyhow::bail!("the joiner must hold the DEK of {store_id}");
            };
            assert_eq!(
                asking.app.decrypt_envelope(&dek.secrets_key_ciphertext)?,
                keys.secrets_key
            );
            assert_eq!(
                asking.app.decrypt_envelope(&dek.members_key_ciphertext)?,
                keys.members_key
            );
        }
        // The keyring's name is sealed to the joiner as well.
        let sealed = state
            .sealed_name_for(asking.app.app_id())
            .ok_or_else(|| anyhow::anyhow!("the joiner must hold the keyring name"))?;
        assert_eq!(asking.app.open_utf8(sealed)?.as_str(), "Family");
        Ok(())
    }

    #[test]
    fn a_member_adds_an_app_it_was_shown_and_the_app_completes_its_join() -> anyhow::Result<()> {
        let mut keyring = JoiningKeyring::with_two_vaults()?;
        keyring.name("Family")?;
        // The browser extension's keys came with its connect request; it
        // asked nothing in the log.
        let extension = Device::new()?;
        let keys = extension.keys("Nook extension");

        let state = keyring.state()?;
        let addition = KeyringMemberAdd {
            state: &state,
            approver: &keyring.founder.app,
            member: &keys,
        }
        .addition()?;
        keyring.append_by_founder(addition)?;

        let state = keyring.state()?;
        assert!(state.member(extension.app.app_id()).is_some());
        for (store_id, vault_keys) in &keyring.vaults {
            let vault = state
                .vault(store_id)
                .ok_or_else(|| anyhow::anyhow!("the vault stays registered"))?;
            let KeyringVaultDekLookup::Granted(dek) = vault.current_dek_for(extension.app.app_id())
            else {
                anyhow::bail!("the added app must hold the DEK of {store_id}");
            };
            assert_eq!(
                extension
                    .app
                    .decrypt_envelope(&dek.secrets_key_ciphertext)?,
                vault_keys.secrets_key
            );
        }
        let sealed = state
            .sealed_name_for(extension.app.app_id())
            .ok_or_else(|| anyhow::anyhow!("the added app must hold the keyring name"))?;
        assert_eq!(extension.app.open_utf8(sealed)?.as_str(), "Family");
        assert_eq!(
            KeyringJoinProgress::of(&state, extension.app.app_id()),
            KeyringJoinProgress::Approved
        );

        // Only a member adds apps.
        let stranger = Device::new()?;
        let refused = KeyringMemberAdd {
            state: &state,
            approver: &stranger.app,
            member: &Device::new()?.keys("Another"),
        }
        .addition();
        assert!(refused.is_err());
        Ok(())
    }

    #[test]
    fn a_member_sees_the_request_to_answer_and_the_asking_device_does_not() -> anyhow::Result<()> {
        let mut keyring = JoiningKeyring::with_two_vaults()?;
        let asking = Device::new()?;
        keyring.receive_request(&asking)?;
        let view = |app_key: &AppKey| {
            KeyringControlSnapshot::project(&KeyringControlSnapshotRequest {
                log: &keyring.log,
                keyring_label: "Family",
                app_key,
                providers: &[],
            })
        };

        let member = view(&keyring.founder.app)?;
        let [request] = member.join_requests.as_slice() else {
            anyhow::bail!("the member must see exactly one request");
        };
        assert_eq!(request.app_id, asking.app.app_id().as_str());
        assert_eq!(request.label, "Phone");
        assert_eq!(request.requested_at, keyring.at.as_str());

        let asking_view = view(&asking.app)?;
        assert_eq!(asking_view.standing, KeyringControlStanding::PendingJoin);
        assert!(asking_view.members.is_empty());
        assert_eq!(
            asking_view.creation,
            crate::ProviderKeyringCreation::Unavailable
        );
        assert!(asking_view.join_requests.is_empty());
        Ok(())
    }

    #[test]
    fn only_a_member_holding_every_vault_dek_can_approve() -> anyhow::Result<()> {
        let mut keyring = JoiningKeyring::with_two_vaults()?;
        let asking = Device::new()?;
        keyring.receive_request(&asking)?;
        let state = keyring.state()?;

        // An outsider answers nothing.
        let stranger = Device::new()?;
        let by_stranger = KeyringJoinAnswer {
            state: &state,
            approver: &stranger.app,
            app_id: asking.app.app_id(),
        };
        assert!(by_stranger.approval().is_err());
        assert!(by_stranger.denial().is_err());

        // A vault whose current epoch the approver holds no envelope for
        // refuses the approval instead of admitting a member without it.
        let store_id = keyring
            .vaults
            .first()
            .map(|(store_id, _)| store_id.clone())
            .ok_or_else(|| anyhow::anyhow!("the keyring keeps two vaults"))?;
        let rotated = VaultKeys::generate()?;
        let other = AppKey::generate()?;
        keyring.append_by_founder(vec![KeyringControlOperation::VaultDekGranted {
            store_id: store_id.clone(),
            key_epoch: EventId::parse("sha256u:7777777777777777777777777777777777777777770")?,
            recipients: vec![MemberVaultDek {
                app_id: other.app_id().clone(),
                secrets_key_ciphertext: other
                    .public_key()
                    .seal_bytes(rotated.secrets_key.as_str().as_bytes())?,
                members_key_ciphertext: other
                    .public_key()
                    .seal_bytes(rotated.members_key.as_str().as_bytes())?,
            }],
        }])?;
        let state = keyring.state()?;
        let refused = keyring.answer(&state, &asking).approval();
        assert!(matches!(
            refused,
            Err(VaultError::Event(
                EventError::KeyringApprovalIncomplete { store_id: refused }
            )) if refused == store_id.as_str()
        ));
        Ok(())
    }

    #[test]
    fn a_denied_request_adds_nothing() -> anyhow::Result<()> {
        let mut keyring = JoiningKeyring::with_two_vaults()?;
        let asking = Device::new()?;
        keyring.receive_request(&asking)?;
        let browser = Browser::with_keyring_in_use_and(&asking)?;
        assert_eq!(
            browser.completion(&asking, &keyring.state()?)?,
            KeyringJoinCompletionPlan::Pending
        );

        let state = keyring.state()?;
        let denial = keyring.answer(&state, &asking).denial()?;
        keyring.append_by_founder(vec![denial])?;

        let state = keyring.state()?;
        assert_eq!(
            KeyringJoinProgress::of(&state, asking.app.app_id()),
            KeyringJoinProgress::Denied
        );
        assert_eq!(
            browser.completion(&asking, &state)?,
            KeyringJoinCompletionPlan::Denied
        );
        assert!(state.member(asking.app.app_id()).is_none());
        assert!(
            ReplicatedMembershipRequest {
                state: &state,
                app_key: &asking.app,
            }
            .project()?
            .own_grants
            .is_empty()
        );
        Ok(())
    }

    #[test]
    fn repeated_join_removes_only_the_joined_keyrings_existing_grants() -> anyhow::Result<()> {
        let keyring = JoiningKeyring::with_two_vaults()?;
        let member = &keyring.founder;
        let state = keyring.state()?;
        let browser = Browser::with_keyring_in_use_and(member)?;
        let KeyringJoinCompletionPlan::Join(binding) = browser.completion(member, &state)? else {
            anyhow::bail!("the founder should be admitted");
        };
        let Some((owned, _)) = keyring.vaults.first() else {
            anyhow::bail!("missing vault")
        };
        let mut membership = ReplicatedMembershipRequest {
            app_key: &member.app,
            state: &state,
        }
        .project()?;
        membership.removed_vaults = vec![
            browser.in_use_vault.clone(),
            owned.clone(),
            StoreId::generate()?,
        ];
        assert!(
            membership
                .locally_owned_removals(&browser.directory, &state.keyring_id)
                .is_empty()
        );
        let joined = browser.join(member, &state, &binding)?;
        assert_eq!(
            membership.locally_owned_removals(&joined.directory, &state.keyring_id),
            vec![owned.clone()]
        );
        let after = joined
            .directory
            .apply_replicated_membership(&ReplicatedKeyringMembership {
                keyring_id: &state.keyring_id,
                app_key: &member.app,
                members: membership.members.clone(),
                revoked: membership.revoked.clone(),
                own_grants: membership.own_grants.clone(),
                public_name: &state.public_name,
                removed_vaults: membership.removed_vaults.clone(),
            })?;
        assert!(
            membership
                .locally_owned_removals(&after, &state.keyring_id)
                .is_empty()
        );
        assert!(
            after
                .open_vault_dek(KeyringVaultKeyOpening {
                    app_key: &joined.in_use_key,
                    store_id: joined.in_use_vault
                })
                .is_ok()
        );
        Ok(())
    }

    #[test]
    fn discovery_adopts_only_the_active_members_own_signer() -> anyhow::Result<()> {
        let keyring = JoiningKeyring::with_two_vaults()?;
        let state = keyring.state()?;
        let member = &keyring.founder;
        let browser = Browser::with_keyring_in_use_and(member)?;
        let wrong = SigningIdentity::generate()?.0;
        let plan = KeyringJoinCompletion {
            directory: &browser.directory,
            app_key: &member.app,
            signer: &wrong,
            state: &state,
            local_log: LocalKeyringLog::Empty,
        };
        assert!(plan.plan().is_err());
        let KeyringJoinCompletionPlan::Join(binding) = browser.completion(member, &state)? else {
            anyhow::bail!("an active key should finish setup without a request");
        };
        assert_eq!(
            binding,
            KeyringInvitationBinding::Adopt {
                local_keyring_id: browser.asking_local.clone()
            }
        );
        Ok(())
    }

    #[test]
    fn completion_adds_the_keyring_under_its_original_id_beside_the_one_in_use()
    -> anyhow::Result<()> {
        let mut keyring = JoiningKeyring::with_two_vaults()?;
        let asking = Device::new()?;
        keyring.receive_request(&asking)?;
        let state = keyring.state()?;
        let approval = keyring.answer(&state, &asking).approval()?;
        keyring.append_by_founder(approval)?;
        let state = keyring.state()?;

        let browser = Browser::with_keyring_in_use_and(&asking)?;
        let KeyringJoinCompletionPlan::Join(binding) = browser.completion(&asking, &state)? else {
            anyhow::bail!("an approved request must join");
        };
        assert_eq!(
            binding,
            KeyringInvitationBinding::Adopt {
                local_keyring_id: browser.asking_local.clone(),
            }
        );
        let in_use = browser.in_use.clone();
        let in_use_vault = browser.in_use_vault.clone();
        let in_use_key = browser.in_use_key.clone();
        let asking_local = browser.asking_local.clone();
        let joined = browser.join(&asking, &state, &binding)?;

        let ids = joined
            .directory
            .keyrings()
            .iter()
            .map(|record| record.keyring_id.clone())
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&in_use));
        assert!(ids.contains(&state.keyring_id));
        assert!(!ids.contains(&asking_local));
        // The keyring in use keeps its own vault and key.
        assert!(
            joined
                .directory
                .open_vault_dek(KeyringVaultKeyOpening {
                    app_key: &in_use_key,
                    store_id: in_use_vault,
                })
                .is_ok()
        );
        // The joined keyring opens every vault it keeps with the asking key.
        for (store_id, keys) in &keyring.vaults {
            let opened = joined.directory.open_vault_dek(KeyringVaultKeyOpening {
                app_key: &asking.app,
                store_id: store_id.clone(),
            })?;
            assert_eq!(opened.secrets_key, keys.secrets_key);
        }

        // Completing again changes nothing more: the key is already bound.
        assert_eq!(
            joined.completion(&asking, &state)?,
            KeyringJoinCompletionPlan::Join(KeyringInvitationBinding::AlreadyBound)
        );
        Ok(())
    }

    #[test]
    fn a_log_without_this_keys_request_completes_nothing() -> anyhow::Result<()> {
        let keyring = JoiningKeyring::with_two_vaults()?;
        let asking = Device::new()?;
        let browser = Browser::with_keyring_in_use_and(&asking)?;
        assert!(browser.completion(&asking, &keyring.state()?).is_err());
        Ok(())
    }

    #[test]
    fn a_fresh_key_asks_itself_and_a_key_in_use_needs_a_new_one() -> anyhow::Result<()> {
        let keyring = JoiningKeyring::with_two_vaults()?;
        let asking = Device::new()?;
        let browser = Browser::with_keyring_in_use_and(&asking)?;
        let key = |app_key: &AppKey, invited: &KeyringId| {
            KeyringJoinKey {
                directory: &browser.directory,
                app_key,
                invited,
                local_log: LocalKeyringLog::Empty,
            }
            .choose()
        };
        let invited = keyring.log.keyring_id();

        assert_eq!(
            key(&asking.app, invited)?,
            KeyringConnectionKey::CurrentAppKey
        );
        // The keyring in use keeps its vaults: it asks with a new key.
        assert_eq!(
            key(&browser.in_use_key, invited)?,
            KeyringConnectionKey::NewAppKey
        );
        // A keyring this browser already holds is not asked for again.
        assert!(key(&asking.app, &browser.in_use).is_err());
        Ok(())
    }
}
