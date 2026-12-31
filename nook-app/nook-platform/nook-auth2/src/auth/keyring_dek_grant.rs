//! Semantic comparison for keyring-held vault DEK grants.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::keyring::{
    KeyringMember, KeyringVaultAppEnvelopes, KeyringVaultDek, KeyringVaultDekEpoch,
    MemberDekEnvelope,
};
use super::multi_device::{AppKey, VaultKeys};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringVaultGrantReconciliation {
    Current,
    RewrapRequired,
}

/// Comparison alone cannot authorize or apply a keyring transition.
pub struct KeyringVaultGrantComparison<'a> {
    pub app_key: &'a AppKey,
    pub members: &'a [KeyringMember],
    pub keys: &'a VaultKeys,
    pub key_epoch: &'a KeyringVaultDekEpoch,
}

/// Only the two envelopes belonging to the checked app survive admission.
struct CoveredGrant<'a> {
    app_key: &'a AppKey,
    expected: &'a VaultKeys,
    secrets: &'a MemberDekEnvelope,
    members: &'a MemberDekEnvelope,
}

enum GrantCoverage<'a> {
    Incomplete,
    Covered(CoveredGrant<'a>),
}

impl<'a> KeyringVaultGrantComparison<'a> {
    fn coverage(self, grant: &'a KeyringVaultDek) -> GrantCoverage<'a> {
        let Self {
            app_key,
            members,
            keys,
            key_epoch,
        } = self;
        let recipients: HashSet<_> = members.iter().map(|member| &member.app_id).collect();
        match (&grant.key_epoch, recipients.len()) {
            (epoch, distinct) if epoch == key_epoch && distinct == members.len() => {}
            _ => return GrantCoverage::Incomplete,
        }
        for envelopes in [&grant.secrets_envelopes, &grant.members_envelopes] {
            let supplied: HashSet<_> = envelopes.iter().map(|entry| &entry.app_id).collect();
            match supplied {
                ids if ids == recipients && envelopes.len() == members.len() => {}
                _ => return GrantCoverage::Incomplete,
            }
        }
        match grant.app_envelopes(app_key.app_id()) {
            KeyringVaultAppEnvelopes::NotGranted => GrantCoverage::Incomplete,
            KeyringVaultAppEnvelopes::Granted { secrets, members } => {
                GrantCoverage::Covered(CoveredGrant {
                    app_key,
                    expected: keys,
                    secrets,
                    members,
                })
            }
        }
    }
}

impl CoveredGrant<'_> {
    fn compare(self) -> KeyringVaultGrantReconciliation {
        match self.app_key.decrypt_envelope(&self.secrets.envelope) {
            Ok(key) if key == self.expected.secrets_key => {}
            Ok(_) | Err(_) => return KeyringVaultGrantReconciliation::RewrapRequired,
        }
        match self.app_key.decrypt_envelope(&self.members.envelope) {
            Ok(key) if key == self.expected.members_key => KeyringVaultGrantReconciliation::Current,
            Ok(_) | Err(_) => KeyringVaultGrantReconciliation::RewrapRequired,
        }
    }
}

impl KeyringVaultDek {
    #[must_use]
    pub fn compare_grant(
        &self,
        comparison: KeyringVaultGrantComparison<'_>,
    ) -> KeyringVaultGrantReconciliation {
        match comparison.coverage(self) {
            GrantCoverage::Incomplete => KeyringVaultGrantReconciliation::RewrapRequired,
            GrantCoverage::Covered(grant) => grant.compare(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::KeyringVaultGrantReconciliation::{self, Current, RewrapRequired};
    use super::{AppKey, KeyringMember, KeyringVaultDek, KeyringVaultDekEpoch, VaultKeys};
    use crate::{Keyring, KeyringVaultEventId, MemberLabelState, StoreId};
    use std::mem;

    struct GrantFixture {
        app: AppKey,
        members: Vec<KeyringMember>,
        keys: VaultKeys,
        grant: KeyringVaultDek,
    }

    impl GrantFixture {
        fn new() -> anyhow::Result<Self> {
            let app = AppKey::generate()?;
            let second = AppKey::generate()?;
            let mut keyring =
                Keyring::create_with_app_key("Personal", &app, MemberLabelState::Unnamed)?;
            let peer = Keyring::create_with_app_key("Peer", &second, MemberLabelState::Unnamed)?;
            keyring.members.extend(peer.members);
            let opened_keyring =
                keyring.generate_vault_dek(StoreId::parse("store_abcdefghijk")?)?;
            keyring = opened_keyring.keyring;
            let keys = opened_keyring.keys;
            let grant = keyring
                .vault_deks
                .pop()
                .ok_or_else(|| anyhow::anyhow!("missing grant"))?;
            Ok(Self {
                app,
                members: keyring.members,
                keys,
                grant,
            })
        }

        fn compare(&self, grant: &KeyringVaultDek) -> KeyringVaultGrantReconciliation {
            grant.compare_grant(super::KeyringVaultGrantComparison {
                app_key: &self.app,
                members: &self.members,
                keys: &self.keys,
                key_epoch: &KeyringVaultDekEpoch::PendingCheckpoint,
            })
        }
    }

    #[test]
    fn matching_grant_covers_each_member_and_both_keys() -> anyhow::Result<()> {
        let fixture = GrantFixture::new()?;
        assert_eq!(fixture.compare(&fixture.grant), Current);
        let mut reordered = fixture.grant.clone();
        reordered.secrets_envelopes.reverse();
        reordered.members_envelopes.reverse();
        assert_eq!(fixture.compare(&reordered), Current);
        Ok(())
    }

    #[test]
    fn missing_and_duplicate_envelopes_do_not_cover_members() -> anyhow::Result<()> {
        let mut fixture = GrantFixture::new()?;
        let mut missing = fixture.grant.clone();
        missing.secrets_envelopes.clear();
        assert_eq!(fixture.compare(&missing), RewrapRequired);
        let mut missing = fixture.grant.clone();
        missing.members_envelopes.clear();
        assert_eq!(fixture.compare(&missing), RewrapRequired);
        let mut duplicate = fixture.grant.clone();
        let first = duplicate
            .secrets_envelopes
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("fixture must contain a secrets envelope"))?;
        *duplicate
            .secrets_envelopes
            .get_mut(1)
            .ok_or_else(|| anyhow::anyhow!("fixture must contain two secrets envelopes"))? = first;
        assert_eq!(fixture.compare(&duplicate), RewrapRequired);
        let mut duplicate = fixture.grant.clone();
        let first = duplicate
            .members_envelopes
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("fixture must contain a members envelope"))?;
        *duplicate
            .members_envelopes
            .get_mut(1)
            .ok_or_else(|| anyhow::anyhow!("fixture must contain two members envelopes"))? = first;
        assert_eq!(fixture.compare(&duplicate), RewrapRequired);
        let [owner, peer] = fixture.members.as_mut_slice() else {
            anyhow::bail!("fixture must have two distinct members");
        };
        *peer = owner.clone();
        assert_eq!(fixture.compare(&fixture.grant), RewrapRequired);
        Ok(())
    }

    #[test]
    fn epoch_or_either_key_mismatch_requires_rewrapping() -> anyhow::Result<()> {
        let mut fixture = GrantFixture::new()?;
        let epoch = KeyringVaultDekEpoch::Known {
            key_epoch: KeyringVaultEventId::parse(&format!("sha256u:{}", "a".repeat(43)))?,
            checkpoint: KeyringVaultEventId::parse(&format!("sha256u:{}", "b".repeat(43)))?,
        };
        assert_eq!(
            fixture
                .grant
                .compare_grant(super::KeyringVaultGrantComparison {
                    app_key: &fixture.app,
                    members: &fixture.members,
                    keys: &fixture.keys,
                    key_epoch: &epoch,
                }),
            super::KeyringVaultGrantReconciliation::RewrapRequired
        );
        let different = crate::VaultKeys::generate()?;
        let original = mem::replace(&mut fixture.keys.secrets_key, different.secrets_key);
        assert_eq!(fixture.compare(&fixture.grant), RewrapRequired);
        fixture.keys.secrets_key = original;
        fixture.keys.members_key = different.members_key;
        assert_eq!(fixture.compare(&fixture.grant), RewrapRequired);
        Ok(())
    }

    #[test]
    fn undecryptable_current_app_envelope_is_not_a_matching_grant() -> anyhow::Result<()> {
        let fixture = GrantFixture::new()?;
        let other = AppKey::generate()?;
        let encrypted_for_other = fixture.keys.secrets_key.seal_for(&other.public_key())?;
        let mut unreadable = fixture.grant.clone();
        unreadable
            .secrets_envelopes
            .first_mut()
            .ok_or_else(|| anyhow::anyhow!("fixture must contain a secrets envelope"))?
            .envelope = encrypted_for_other;
        assert_eq!(fixture.compare(&unreadable), RewrapRequired);
        let mut unreadable = fixture.grant.clone();
        unreadable
            .members_envelopes
            .first_mut()
            .ok_or_else(|| anyhow::anyhow!("fixture must contain a members envelope"))?
            .envelope = fixture.keys.members_key.seal_for(&other.public_key())?;
        assert_eq!(fixture.compare(&unreadable), RewrapRequired);
        Ok(())
    }
}
