//! Build Simple-vault authorizations from the current keyring roster.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::{
    DeviceSigningPublicKey, KeyringMember, MemberLabel, MemberLabelState, VaultKeys,
    VaultMetaState, VaultOperation,
};
use nook_auth2::{Keyring, KeyringVaultGenesisRecordsRequest, MultiDeviceError};

/// Inputs for the immutable Simple-vault keyring roster written at genesis.
pub struct SimpleKeyringGenesisOperationsInput<'a> {
    pub keyring: &'a crate::Keyring,
    pub keys: &'a VaultKeys,
    pub current_app_id: &'a crate::AppId,
    pub current_signing_public_key: &'a crate::DeviceSigningPublicKey,
    pub created_at: &'a str,
}

impl SimpleKeyringGenesisOperationsInput<'_> {
    /// Build one signed-log authorization operation for every keyring app key.
    ///
    /// Keyring membership is portable ownership state. The event log must
    /// carry the complete roster because encrypted metadata projections are
    /// disposable.
    pub fn operations(&self) -> nook_auth2::MultiDeviceResult<Vec<VaultOperation>> {
        GenesisRoster::try_from(self)?.authorize()
    }
}

/// Only a roster that contains this installation and whose member identities
/// were checked by the keyring can supply grants for signed genesis.
struct GenesisRoster<'a> {
    request: &'a SimpleKeyringGenesisOperationsInput<'a>,
    grants: VaultMetaState,
}

impl<'a> TryFrom<&'a SimpleKeyringGenesisOperationsInput<'a>> for GenesisRoster<'a> {
    type Error = MultiDeviceError;

    fn try_from(request: &'a SimpleKeyringGenesisOperationsInput<'a>) -> Result<Self, Self::Error> {
        let current = request
            .keyring
            .members
            .iter()
            .find(|member| &member.app_id == request.current_app_id)
            .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
        match request.current_signing_public_key {
            DeviceSigningPublicKey::Unavailable => {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "the current app is missing its event signing public key".to_owned(),
                ));
            }
            DeviceSigningPublicKey::Ed25519Hex(_)
                if current.signing_public_key.is_empty()
                    || &current.signing_public_key == request.current_signing_public_key => {}
            DeviceSigningPublicKey::Ed25519Hex(_) => {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "the current signer does not match the enrolled app".to_owned(),
                ));
            }
        }
        // Issuance checks both app and auth ids against every public key.
        let records = Keyring::keyring_vault_genesis_records(KeyringVaultGenesisRecordsRequest {
            keyring: request.keyring,
            keys: request.keys,
            enrolled_at: request.created_at,
        })?;
        let grants = VaultMetaState::try_from(records.as_slice())?;
        Ok(Self { request, grants })
    }
}

impl GenesisRoster<'_> {
    fn authorize(self) -> nook_auth2::MultiDeviceResult<Vec<VaultOperation>> {
        self.request
            .keyring
            .members
            .iter()
            .map(|member| self.authorize_member(member))
            .collect()
    }

    fn authorize_member(
        &self,
        member: &KeyringMember,
    ) -> nook_auth2::MultiDeviceResult<VaultOperation> {
        let envelopes = self.grants.auth.get(&member.auth_id).ok_or_else(|| {
            MultiDeviceError::InvalidDeviceIdentity(
                "keyring genesis is missing a member authorization envelope".to_owned(),
            )
        })?;
        let signing_public_key = match &member.signing_public_key {
            key if key.is_empty() && &member.app_id == self.request.current_app_id => {
                // Older local rosters did not yet bind their own signer.
                self.request.current_signing_public_key
            }
            key if key.is_empty() => {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "keyring member is missing its event signing public key".to_owned(),
                ));
            }
            key => key,
        };
        Ok(VaultOperation::JoinApproved {
            device_id: member.app_id.clone(),
            encryption_public_key: member.public_key.clone(),
            signing_public_key: signing_public_key.clone(),
            label: MemberLabel::from(match &member.label {
                MemberLabelState::Named(label) => label.clone(),
                // This default label is part of the signed genesis operation.
                MemberLabelState::Unnamed => "Identity app key".to_owned(),
            }),
            secrets_key_ciphertext: envelopes.secrets_key.clone(),
            members_key_ciphertext: envelopes.members_key.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AppKey, IsoTimestamp, KeyringMemberSigningUpdate, SigningIdentity,
        VaultMetaOperationApplier, VaultMetaOperationRequest,
    };
    use std::io;

    #[test]
    fn simple_keyring_genesis_retains_every_app_key_authorization() -> anyhow::Result<()> {
        let current = AppKey::generate()?;
        let second = AppKey::generate()?;
        let (current_signing, _) = SigningIdentity::generate()?;
        let (second_signing, _) = SigningIdentity::generate()?;
        let mut keyring = Keyring::create_with_app_key(
            "Personal",
            &current,
            MemberLabelState::Named("Browser".to_owned()),
        )?;
        keyring = keyring.add_member(crate::KeyringMember {
            app_id: second.app_id().clone(),
            auth_id: second.auth_id(),
            public_key: second.public_key(),
            signing_public_key: DeviceSigningPublicKey::from(&second_signing),
            label: MemberLabelState::Named("Phone".to_owned()),
        })?;
        let keys = crate::VaultKeys::generate()?;
        let first_binding = SimpleKeyringGenesisOperationsInput {
            keyring: &keyring,
            keys: &keys,
            current_app_id: current.app_id(),
            current_signing_public_key: &DeviceSigningPublicKey::from(&current_signing),
            created_at: "2026-08-14T00:00:00Z",
        };
        assert!(matches!(
            SimpleKeyringGenesisOperationsInput {
                current_signing_public_key: &DeviceSigningPublicKey::Unavailable,
                ..first_binding
            }
            .operations(),
            Err(MultiDeviceError::InvalidDeviceIdentity(_))
        ));
        let operations = first_binding.operations()?;
        assert_eq!(operations.len(), 2);
        assert!(operations.iter().any(|operation| matches!(
            operation, VaultOperation::JoinApproved { device_id, signing_public_key, .. }
                if device_id == current.app_id() && signing_public_key == &DeviceSigningPublicKey::from(&current_signing)
        )));
        let bound = keyring.set_member_signing_public_key(KeyringMemberSigningUpdate {
            app_id: current.app_id(),
            signing_public_key: &DeviceSigningPublicKey::from(&current_signing),
        })?;
        let admitted = SimpleKeyringGenesisOperationsInput {
            keyring: &bound,
            keys: &keys,
            current_app_id: current.app_id(),
            current_signing_public_key: &DeviceSigningPublicKey::from(&current_signing),
            created_at: "2026-08-14T00:00:00Z",
        };
        assert_eq!(admitted.operations()?.len(), 2);
        assert!(matches!(
            SimpleKeyringGenesisOperationsInput {
                current_signing_public_key: &DeviceSigningPublicKey::from(&second_signing),
                ..admitted
            }
            .operations(),
            Err(MultiDeviceError::InvalidDeviceIdentity(_))
        ));
        assert!(operations.iter().any(|operation| matches!(
            operation,
            VaultOperation::JoinApproved {
                device_id,
                signing_public_key,
                ..
            } if device_id == second.app_id()
                && signing_public_key == &DeviceSigningPublicKey::from(&second_signing)
        )));
        let mut state = VaultMetaState::default();
        for operation in &operations {
            VaultMetaOperationApplier::from(&mut state).apply(&VaultMetaOperationRequest {
                operation,
                requested_at: &IsoTimestamp::parse("2026-08-14T00:00:00Z")?,
            })?;
        }
        assert_eq!(state.enrolled_devices.len(), 2);
        for app_key in [&current, &second] {
            let envelopes = state
                .auth
                .get(&app_key.auth_id())
                .ok_or_else(|| io::Error::other("member authorization must be replayable"))?;
            assert_eq!(
                app_key.decrypt_envelope(&envelopes.secrets_key)?,
                keys.secrets_key
            );
            assert_eq!(
                app_key.decrypt_envelope(&envelopes.members_key)?,
                keys.members_key
            );
        }
        Ok(())
    }
}
