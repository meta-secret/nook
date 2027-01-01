//! Vault authorization rows derived from a keyring's complete app-key roster.

use super::keyring::Keyring;
use super::multi_device::{AuthRecordIssuance, VaultKeys};
use crate::BuildMembersRecordsRequest;
use crate::{MultiDeviceError, MultiDeviceResult, StoredSecretRecord, VaultMember};

/// Authorize every member of a keyring in a new Simple vault.
/// Named values required by Keyring::keyring_vault_genesis_records.
pub struct KeyringVaultGenesisRecordsRequest<'a> {
    pub keyring: &'a Keyring,
    pub keys: &'a VaultKeys,
    pub enrolled_at: &'a str,
}

impl Keyring {
    pub fn keyring_vault_genesis_records(
        request: KeyringVaultGenesisRecordsRequest<'_>,
    ) -> MultiDeviceResult<Vec<StoredSecretRecord>> {
        let KeyringVaultGenesisRecordsRequest {
            keyring,
            keys,
            enrolled_at,
        } = request;
        if keyring.members.is_empty() {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "keyring must have at least one app key before vault genesis".to_owned(),
            ));
        }
        let mut records = Vec::with_capacity(keyring.members.len().saturating_mul(2));
        let mut roster = Vec::with_capacity(keyring.members.len());
        for member in &keyring.members {
            if member.public_key.try_app_id()? != member.app_id
                || member.public_key.auth_id()? != member.auth_id
            {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "keyring member key material does not match its identifiers".to_owned(),
                ));
            }
            records.push(
                AuthRecordIssuance::new(
                    &member.auth_id,
                    &keys.secrets_key,
                    &keys.members_key,
                    &member.public_key,
                )
                .issue()?,
            );
            roster.push(VaultMember {
                auth_id: member.auth_id.clone(),
                device_id: member.app_id.clone(),
                public_key: member.public_key.clone(),
                enrolled_at: enrolled_at.to_owned(),
                label: member.label.clone(),
            });
        }
        records.extend(VaultMember::build_members_records(
            BuildMembersRecordsRequest {
                roster: roster,
                members_key: &keys.members_key,
            },
        )?);
        Ok(records)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppKey, KeyringMember, MemberLabelState, VaultRecordView};

    #[test]
    fn genesis_authorizes_every_keyring_member() -> anyhow::Result<()> {
        let first = AppKey::generate()?;
        let second = AppKey::generate()?;
        let mut keyring =
            Keyring::create_with_app_key("Personal", &first, MemberLabelState::Unnamed)?;
        keyring = keyring.add_member(KeyringMember {
            app_id: second.app_id().clone(),
            auth_id: second.auth_id(),
            public_key: second.public_key(),
            signing_public_key: crate::DeviceSigningPublicKey::Unavailable,
            label: MemberLabelState::Named("Phone".to_owned()),
        })?;
        let keys = crate::VaultKeys::generate()?;
        let records = Keyring::keyring_vault_genesis_records(KeyringVaultGenesisRecordsRequest {
            keyring: &keyring,
            keys: &keys,
            enrolled_at: "genesis",
        })?;

        for app_key in [&first, &second] {
            assert_eq!(
                VaultRecordView::from(records.as_slice()).secrets_key(app_key)?,
                keys.secrets_key
            );
            assert_eq!(
                VaultRecordView::from(records.as_slice()).members_key(app_key)?,
                keys.members_key
            );
        }
        Ok(())
    }
}
