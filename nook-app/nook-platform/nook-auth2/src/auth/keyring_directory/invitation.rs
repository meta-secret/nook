//! Which local app key joins an invited keyring.
//!
//! The directory binds one app key to one local keyring. A local keyring
//! that has no vaults, no other members and no replicated log yet is still
//! fresh: it can take the invited keyring's id. Once its keyring is
//! replicated, joining a second keyring needs a second app key, as a second
//! keyring on the web app has its own key. A key that only holds vaults
//! paired one by one, with no keyring log, keeps pairing vaults that way.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{AppKeyMembership, KeyringDirectory, KeyringDirectoryV1};
use crate::errors::{MultiDeviceError, MultiDeviceResult};
use crate::{AppKey, Keyring, KeyringId, KeyringVaultEventId};
use std::cmp::Ordering;

/// Whether the local keyring already has a replicated control log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalKeyringLog {
    Empty,
    Replicated,
}

/// An app key and the keyring an invite asks it to join.
pub struct KeyringInvitationBindingRequest<'a> {
    pub app_key: &'a AppKey,
    pub invited: &'a KeyringId,
    /// The control log of the app key's current local keyring.
    pub local_log: LocalKeyringLog,
}

/// What joining the invited keyring does to the local directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyringInvitationBinding {
    /// The app key's local keyring already is the invited keyring.
    AlreadyBound,
    /// The app key's fresh local keyring takes the invited keyring's id.
    Adopt { local_keyring_id: KeyringId },
}

/// Which app key connects this installation to one more keyring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringConnectionKey {
    /// The app key belongs to no replicated keyring yet; it connects the
    /// next vault or keyring itself.
    CurrentAppKey,
    /// The app key belongs to a replicated keyring; the next keyring needs
    /// its own app key.
    NewAppKey,
}

/// An app key and its local keyring's log, to choose the connection key.
pub struct KeyringConnectionKeyRequest<'a> {
    pub app_key: &'a AppKey,
    pub local_log: LocalKeyringLog,
}

/// A name for the app key's local keyring, given while it is still fresh.
pub struct FreshKeyringNaming<'a> {
    pub app_key: &'a AppKey,
    /// Already trimmed and checked by the caller.
    pub label: &'a str,
    /// The control log of the app key's current local keyring.
    pub local_log: LocalKeyringLog,
}

/// Only a sole installation without a vault or replicated log can change
/// the local keyring's identity. Pending requests do not prevent adoption.
pub enum LocalKeyringState<'a> {
    Provisional(ProvisionalKeyring<'a>),
    Established(&'a KeyringId),
}

pub struct ProvisionalKeyring<'a> {
    record: &'a Keyring,
    member: &'a crate::AppId,
}

/// A reservation belongs to its provisional key, even across providers.
pub enum JoinReservations<'a> {
    Clear,
    Pending(&'a KeyringId),
}

/// A snapshot of the selected, provisional keyring for this applicant.
/// Recheck the control log in the transaction before publishing changes.
pub struct JoinApplicant {
    record: Keyring,
}

impl Keyring {
    #[must_use]
    pub fn reservations(&self) -> JoinReservations<'_> {
        match self.reserved_joins.as_slice() {
            [] => JoinReservations::Clear,
            [_, ..] => JoinReservations::Pending(&self.keyring_id),
        }
    }

    #[must_use]
    pub fn local_state(&self, log: LocalKeyringLog) -> LocalKeyringState<'_> {
        let LocalKeyringLog::Empty = log else {
            return LocalKeyringState::Established(&self.keyring_id);
        };
        let [member] = self.members.as_slice() else {
            return LocalKeyringState::Established(&self.keyring_id);
        };
        match self.vault_deks.as_slice() {
            [] => LocalKeyringState::Provisional(ProvisionalKeyring {
                record: self,
                member: &member.app_id,
            }),
            [_, ..] => LocalKeyringState::Established(&self.keyring_id),
        }
    }
}

impl<'a> ProvisionalKeyring<'a> {
    pub fn applicant(self, app: &crate::AppId) -> MultiDeviceResult<JoinApplicant> {
        match self.member.cmp(app) {
            Ordering::Equal => Ok(JoinApplicant {
                record: self.record.clone(),
            }),
            Ordering::Less | Ordering::Greater => Err(MultiDeviceError::KeyringEnrollmentRequired),
        }
    }

    fn for_naming(self) -> MultiDeviceResult<&'a KeyringId> {
        match self.record.reservations() {
            JoinReservations::Clear => Ok(&self.record.keyring_id),
            JoinReservations::Pending(_) => Err(MultiDeviceError::KeyringAlreadyInUse),
        }
    }
}

impl JoinApplicant {
    /// Keep this key available to complete an outstanding join.
    #[must_use]
    pub fn reserve_join(mut self, event: KeyringVaultEventId) -> Self {
        match self.record.reserved_joins.as_slice() {
            existing if existing.contains(&event) => self,
            _ => {
                self.record.reserved_joins.push(event);
                self
            }
        }
    }

    /// An earlier denial cannot release a later request.
    #[must_use]
    pub fn release_denied_join(mut self, event: &KeyringVaultEventId) -> Self {
        self.record.reserved_joins.retain(|id| id != event);
        self
    }
}

impl From<JoinApplicant> for Keyring {
    fn from(applicant: JoinApplicant) -> Self {
        applicant.record
    }
}

impl KeyringDirectoryV1 {
    fn local_keyring_for_app_key(&self, app_key: &AppKey) -> MultiDeviceResult<&Keyring> {
        let AppKeyMembership::Enrolled(keyring_id) = self.keyring_for_app_key(app_key)? else {
            return Err(MultiDeviceError::KeyringEnrollmentRequired);
        };
        self.keyrings
            .iter()
            .find(|record| record.keyring_id == keyring_id)
            .ok_or(MultiDeviceError::KeyringNotFound)
    }

    /// Decide how an app key joins the keyring an invite names. The app key
    /// must already have a local keyring; another keyring it belongs to, or
    /// an invited keyring another local app key already holds, refuses the
    /// join instead of merging keyrings.
    pub fn invitation_binding(
        &self,
        request: &KeyringInvitationBindingRequest<'_>,
    ) -> MultiDeviceResult<KeyringInvitationBinding> {
        let local = self.local_keyring_for_app_key(request.app_key)?;
        if &local.keyring_id == request.invited {
            return Ok(KeyringInvitationBinding::AlreadyBound);
        }
        if self
            .keyrings
            .iter()
            .any(|record| &record.keyring_id == request.invited)
        {
            return Err(MultiDeviceError::ReplicatedKeyringAlreadyLocal);
        }
        match local.local_state(request.local_log) {
            LocalKeyringState::Provisional(provisional) => Ok(KeyringInvitationBinding::Adopt {
                local_keyring_id: provisional.record.keyring_id.clone(),
            }),
            LocalKeyringState::Established(_) => {
                Err(MultiDeviceError::AppKeyBelongsToAnotherKeyring)
            }
        }
    }

    /// Name the app key's local keyring while nothing ties it to a keyring
    /// yet. A keyring with a
    /// log, a vault, or another member keeps the name it has. A key with no
    /// local keyring has nothing to name.
    pub fn name_fresh_keyring(
        self,
        request: &FreshKeyringNaming<'_>,
    ) -> MultiDeviceResult<KeyringDirectory> {
        let keyring_id = self.fresh_keyring_for_naming(request)?.clone();
        let mut named = self;
        for record in &mut named.keyrings {
            if record.keyring_id == keyring_id {
                request.label.clone_into(&mut record.label);
            }
        }
        Ok(named)
    }

    /// Check that explicit naming may found the app key's fresh keyring.
    pub fn fresh_keyring_for_naming(
        &self,
        request: &FreshKeyringNaming<'_>,
    ) -> MultiDeviceResult<&KeyringId> {
        if request.label.trim().is_empty() {
            return Err(MultiDeviceError::KeyringLabelEmpty);
        }
        let local = self.local_keyring_for_app_key(request.app_key)?;
        match local.local_state(request.local_log) {
            LocalKeyringState::Provisional(provisional) => provisional.for_naming(),
            LocalKeyringState::Established(_) => Err(MultiDeviceError::KeyringAlreadyInUse),
        }
    }

    /// Choose the app key that connects this installation to one more
    /// keyring. An app key with no local keyring yet joins with its first.
    pub fn connection_key(
        &self,
        request: &KeyringConnectionKeyRequest<'_>,
    ) -> MultiDeviceResult<KeyringConnectionKey> {
        Ok(match self.keyring_for_app_key(request.app_key)? {
            AppKeyMembership::Unenrolled => KeyringConnectionKey::CurrentAppKey,
            AppKeyMembership::Enrolled(_) => match request.local_log {
                LocalKeyringLog::Empty => KeyringConnectionKey::CurrentAppKey,
                LocalKeyringLog::Replicated => KeyringConnectionKey::NewAppKey,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DeviceSigningPublicKey, KeyringCreation, KeyringMember, KeyringPublicName,
        MemberLabelState, ReplicatedKeyringMembership, ReplicatedVaultGrant, StoreId, VaultKeys,
    };

    /// A browser with one local keyring per app key it protects.
    struct Installation {
        directory: KeyringDirectory,
    }

    impl Installation {
        fn new() -> Self {
            Self {
                directory: KeyringDirectory::empty(),
            }
        }

        fn protect(mut self, app_key: &AppKey) -> anyhow::Result<(Self, KeyringId)> {
            let created = self.directory.create_keyring(KeyringCreation {
                label: "Extension",
                app_key,
                member_label: MemberLabelState::Unnamed,
            })?;
            self.directory = created.directory;
            Ok((self, created.keyring_id))
        }

        /// The keyring log made the app key a member with a vault grant.
        fn join_with_vault(
            mut self,
            app_key: &AppKey,
            keyring_id: &KeyringId,
        ) -> anyhow::Result<Self> {
            let other = AppKey::generate();
            let keys = VaultKeys::generate()?;
            let grant = ReplicatedVaultGrant {
                store_id: StoreId::generate()?,
                secrets_envelope: keys.secrets_key.seal_for(&app_key.public_key())?,
                members_envelope: keys.members_key.seal_for(&app_key.public_key())?,
            };
            self.directory =
                self.directory
                    .apply_replicated_membership(&ReplicatedKeyringMembership {
                        public_name: &KeyringPublicName::Unpublished,
                        keyring_id,
                        app_key,
                        members: vec![Self::member(app_key), Self::member(&other)],
                        revoked: Vec::new(),
                        own_grants: vec![grant],
                        removed_vaults: Vec::new(),
                    })?;
            Ok(self)
        }

        fn member(app_key: &AppKey) -> KeyringMember {
            KeyringMember {
                app_id: app_key.app_id().clone(),
                auth_id: app_key.auth_id(),
                public_key: app_key.public_key(),
                signing_public_key: DeviceSigningPublicKey::Unavailable,
                label: MemberLabelState::Unnamed,
            }
        }
    }

    fn binding(
        directory: &KeyringDirectory,
        app_key: &AppKey,
        invited: &KeyringId,
        local_log: LocalKeyringLog,
    ) -> MultiDeviceResult<KeyringInvitationBinding> {
        directory.invitation_binding(&KeyringInvitationBindingRequest {
            app_key,
            invited,
            local_log,
        })
    }

    fn connection(
        directory: &KeyringDirectory,
        app_key: &AppKey,
        local_log: LocalKeyringLog,
    ) -> MultiDeviceResult<KeyringConnectionKey> {
        directory.connection_key(&KeyringConnectionKeyRequest { app_key, local_log })
    }

    #[test]
    fn a_member_key_joining_its_own_keyring_again_is_already_bound() -> anyhow::Result<()> {
        let key = AppKey::generate();
        let (installation, local) = Installation::new().protect(&key)?;
        let installation = installation.join_with_vault(&key, &local)?;

        assert_eq!(
            binding(
                &installation.directory,
                &key,
                &local,
                LocalKeyringLog::Replicated
            )?,
            KeyringInvitationBinding::AlreadyBound
        );
        Ok(())
    }

    #[test]
    fn a_key_with_vaults_paired_one_by_one_keeps_pairing_them() -> anyhow::Result<()> {
        let key = AppKey::generate();
        let (installation, local) = Installation::new().protect(&key)?;
        let installation = installation.join_with_vault(&key, &local)?;

        assert_eq!(
            connection(&installation.directory, &key, LocalKeyringLog::Empty)?,
            KeyringConnectionKey::CurrentAppKey
        );
        // Its vaults belong to a keyring already, so it cannot become
        // another keyring's member.
        assert!(matches!(
            binding(
                &installation.directory,
                &key,
                &KeyringId::generate()?,
                LocalKeyringLog::Empty
            ),
            Err(MultiDeviceError::AppKeyBelongsToAnotherKeyring)
        ));
        Ok(())
    }

    #[test]
    fn a_replicated_log_alone_ties_a_key_to_its_keyring() -> anyhow::Result<()> {
        let key = AppKey::generate();
        let (installation, local) = Installation::new().protect(&key)?;

        assert_eq!(
            connection(&installation.directory, &key, LocalKeyringLog::Replicated)?,
            KeyringConnectionKey::NewAppKey
        );
        assert!(matches!(
            binding(
                &installation.directory,
                &key,
                &KeyringId::generate()?,
                LocalKeyringLog::Replicated
            ),
            Err(MultiDeviceError::AppKeyBelongsToAnotherKeyring)
        ));
        assert_eq!(
            installation.directory.keyring_for_app_key(&key)?,
            AppKeyMembership::Enrolled(local)
        );
        Ok(())
    }

    #[test]
    fn a_second_key_joins_a_second_keyring_beside_the_first() -> anyhow::Result<()> {
        let first_key = AppKey::generate();
        let (installation, first) = Installation::new().protect(&first_key)?;
        let installation = installation.join_with_vault(&first_key, &first)?;
        let second_key = AppKey::generate();
        let (installation, second_local) = installation.protect(&second_key)?;
        let second = KeyringId::generate()?;
        let LocalKeyringState::Provisional(slot) = installation
            .directory
            .selected()?
            .local_state(LocalKeyringLog::Empty)
        else {
            anyhow::bail!("a second protected key should still be provisional");
        };
        assert!(matches!(
            slot.applicant(first_key.app_id()),
            Err(MultiDeviceError::KeyringEnrollmentRequired)
        ));

        assert_eq!(
            connection(&installation.directory, &second_key, LocalKeyringLog::Empty)?,
            KeyringConnectionKey::CurrentAppKey
        );
        assert_eq!(
            binding(
                &installation.directory,
                &second_key,
                &second,
                LocalKeyringLog::Empty
            )?,
            KeyringInvitationBinding::Adopt {
                local_keyring_id: second_local
            }
        );
        Ok(())
    }

    #[test]
    fn a_keyring_another_local_key_holds_is_not_joined_twice() -> anyhow::Result<()> {
        let first_key = AppKey::generate();
        let (installation, first) = Installation::new().protect(&first_key)?;
        let installation = installation.join_with_vault(&first_key, &first)?;
        let second_key = AppKey::generate();
        let (installation, _) = installation.protect(&second_key)?;

        let refused = binding(
            &installation.directory,
            &second_key,
            &first,
            LocalKeyringLog::Empty,
        );
        assert!(matches!(
            refused,
            Err(MultiDeviceError::ReplicatedKeyringAlreadyLocal)
        ));
        assert_eq!(
            installation.directory.keyring_for_app_key(&first_key)?,
            AppKeyMembership::Enrolled(first)
        );
        Ok(())
    }

    #[test]
    fn a_key_without_a_local_keyring_cannot_bind_an_invite() -> anyhow::Result<()> {
        let key = AppKey::generate();
        let directory = KeyringDirectory::empty();

        assert_eq!(
            connection(&directory, &key, LocalKeyringLog::Empty)?,
            KeyringConnectionKey::CurrentAppKey
        );
        assert!(matches!(
            binding(
                &directory,
                &key,
                &KeyringId::generate()?,
                LocalKeyringLog::Empty
            ),
            Err(MultiDeviceError::KeyringEnrollmentRequired)
        ));
        assert!(matches!(
            named(directory, &key, "Family", LocalKeyringLog::Empty),
            Err(MultiDeviceError::KeyringEnrollmentRequired)
        ));
        Ok(())
    }

    fn named(
        directory: KeyringDirectory,
        app_key: &AppKey,
        label: &str,
        local_log: LocalKeyringLog,
    ) -> MultiDeviceResult<KeyringDirectory> {
        directory.name_fresh_keyring(&FreshKeyringNaming {
            app_key,
            label,
            local_log,
        })
    }

    fn label_of(directory: &KeyringDirectory, keyring_id: &KeyringId) -> anyhow::Result<String> {
        directory
            .keyrings()
            .iter()
            .find(|record| &record.keyring_id == keyring_id)
            .map(|record| record.label.clone())
            .ok_or_else(|| anyhow::anyhow!("no keyring {keyring_id}"))
    }

    #[test]
    fn pending_keys_remain_adoptable_but_cannot_found_a_keyring() -> anyhow::Result<()> {
        let key = AppKey::generate();
        let (installation, local) = Installation::new().protect(&key)?;
        let target = KeyringId::generate()?;
        let first = KeyringVaultEventId::parse(&format!("sha256u:{}", "a".repeat(43)))?;
        let second = KeyringVaultEventId::parse(&format!("sha256u:{}", "b".repeat(43)))?;
        let record = installation.directory.selected()?;
        let original = serde_json::to_string(record)?;
        assert!(!original.contains("reserved_joins"));
        let LocalKeyringState::Provisional(slot) = record.local_state(LocalKeyringLog::Empty)
        else {
            anyhow::bail!("the first key should be provisional");
        };
        let applicant = slot
            .applicant(key.app_id())?
            .reserve_join(first.clone())
            .reserve_join(first.clone())
            .reserve_join(second.clone());
        let record: Keyring =
            serde_json::from_str(&serde_json::to_string(&Keyring::from(applicant))?)?;
        assert_eq!(record.reserved_joins, [first.clone(), second.clone()]);
        let LocalKeyringState::Provisional(slot) = record.local_state(LocalKeyringLog::Empty)
        else {
            anyhow::bail!("reserved keys remain provisional");
        };
        let applicant = slot
            .applicant(key.app_id())?
            .release_denied_join(&first)
            .release_denied_join(&first);
        let record = Keyring::from(applicant);
        let directory = installation
            .directory
            .replace_selected(record.clone())
            .map_err(MultiDeviceError::from)?;
        assert!(named(directory.clone(), &key, "Mine", LocalKeyringLog::Empty).is_err());
        assert_eq!(
            directory.invitation_binding(&KeyringInvitationBindingRequest {
                app_key: &key,
                invited: &target,
                local_log: LocalKeyringLog::Empty,
            })?,
            KeyringInvitationBinding::Adopt {
                local_keyring_id: local
            }
        );
        let LocalKeyringState::Provisional(slot) = record.local_state(LocalKeyringLog::Empty)
        else {
            anyhow::bail!("the remaining request should still be releasable");
        };
        let record = Keyring::from(slot.applicant(key.app_id())?.release_denied_join(&second));
        assert_eq!(serde_json::to_string(&record)?, original);
        Ok(())
    }

    #[test]
    fn a_fresh_keyring_takes_the_name_setup_gives_it() -> anyhow::Result<()> {
        let key = AppKey::generate();
        let (installation, local) = Installation::new().protect(&key)?;

        let directory = named(
            installation.directory,
            &key,
            "Family",
            LocalKeyringLog::Empty,
        )?;

        assert_eq!(label_of(&directory, &local)?, "Family");
        Ok(())
    }

    #[test]
    fn a_keyring_with_a_log_or_a_vault_keeps_its_name() -> anyhow::Result<()> {
        let key = AppKey::generate();
        let (installation, local) = Installation::new().protect(&key)?;

        let with_log = named(
            installation.directory.clone(),
            &key,
            "Family",
            LocalKeyringLog::Replicated,
        );
        assert!(matches!(
            with_log,
            Err(MultiDeviceError::KeyringAlreadyInUse)
        ));

        assert_eq!(
            installation.directory.keyring_for_app_key(&key)?,
            AppKeyMembership::Enrolled(local.clone())
        );
        assert_eq!(label_of(&installation.directory, &local)?, "Extension");
        let installation = installation.join_with_vault(&key, &local)?;
        let with_vault = named(
            installation.directory,
            &key,
            "Family",
            LocalKeyringLog::Empty,
        );
        assert!(matches!(
            with_vault,
            Err(MultiDeviceError::KeyringAlreadyInUse)
        ));
        Ok(())
    }

    #[test]
    fn naming_an_established_keyring_does_not_report_its_persisted_identifier() -> anyhow::Result<()>
    {
        let key = AppKey::generate();
        let id = "idn_abcdefghijk";
        let mut record = Keyring::create_with_app_key("Personal", &key, MemberLabelState::Unnamed)?;
        record.keyring_id = KeyringId::parse(id)?;
        let selection = crate::KeyringSelection::Selected(record.keyring_id.clone());
        let directory = KeyringDirectory::from_records(vec![record], selection)?;
        let marker = "untrusted-persisted-keyring-id";
        let wire = directory.encode()?.replace(id, marker);
        assert!(wire.contains(marker));
        let loaded = KeyringDirectory::try_from(KeyringDirectoryV1::decode(&wire)?)?;
        let Err(error) = loaded.fresh_keyring_for_naming(&FreshKeyringNaming {
            app_key: &key,
            label: "Family",
            local_log: LocalKeyringLog::Replicated,
        }) else {
            anyhow::bail!("an established keyring was available for naming");
        };
        assert!(matches!(error, MultiDeviceError::KeyringAlreadyInUse));
        assert_eq!(
            serde_json::to_string(&crate::MultiDeviceErrorKind::from(&error))?,
            r#""identityAlreadyInUse""#
        );
        assert!(!format!("{error:?}").contains(marker));
        assert!(!error.to_string().contains(marker));
        Ok(())
    }

    #[test]
    fn a_blank_name_is_refused() -> anyhow::Result<()> {
        let key = AppKey::generate();
        let (installation, _) = Installation::new().protect(&key)?;

        assert!(matches!(
            named(installation.directory, &key, "   ", LocalKeyringLog::Empty),
            Err(MultiDeviceError::KeyringLabelEmpty)
        ));
        Ok(())
    }
}
