//! Reconciliation takes its authority exclusively from one admitted vault graph.

#[cfg(test)]
mod fixtures_test;
mod history;
mod issuer;
mod transition;

use crate::{AppKey, EventGraph, EventId, KeyringVaultEventId, StoreId};
pub use issuer::VerifiedVaultReconciliation;

/// The expected vault, epoch and causal head are assertions to check against
/// signed history. None of them supplies membership or key material.
#[derive(Clone, Copy)]
pub struct VaultReconciliationRequest<'a> {
    pub graph: &'a EventGraph,
    pub app_key: &'a AppKey,
    pub store_id: &'a StoreId,
    pub key_epoch: &'a EventId,
    pub checkpoint: &'a EventId,
}

/// A persisted recovery marker is only a claim about a past rotation.
#[derive(Clone, Copy)]
pub struct VaultReconciliationCommit<'a> {
    pub store_id: &'a StoreId,
    pub previous_key_epoch: &'a KeyringVaultEventId,
    pub previous_checkpoint: &'a KeyringVaultEventId,
    pub key_epoch: &'a KeyringVaultEventId,
    pub checkpoint: &'a KeyringVaultEventId,
}

pub enum VaultReconciliation<'a> {
    /// No current full-key grant for this app. Only local keyring setup is allowed.
    LocalOnly,
    Verified(VerifiedVaultReconciliation<'a>),
}

#[cfg(test)]
mod tests {
    use super::fixtures_test::SignedVault;
    use super::*;
    use crate::{
        EventInsertStatus, MemberLabel, MultiDeviceError, SigningIdentity, SymmetricKey,
        ValidationError, VaultOperation,
    };

    #[test]
    fn only_the_current_signed_pair_can_authorize_the_app() -> anyhow::Result<()> {
        let mut vault = SignedVault::new()?;
        let peer = AppKey::generate()?;
        assert!(matches!(
            VerifiedVaultReconciliation::verify(VaultReconciliationRequest {
                app_key: &peer,
                ..vault.request()
            })?,
            VaultReconciliation::LocalOnly
        ));
        vault.approve(&peer)?;
        let prior_keys = vault.keys.clone();
        vault.revoke(&peer)?;
        assert!(matches!(
            VerifiedVaultReconciliation::verify(VaultReconciliationRequest {
                app_key: &peer,
                ..vault.request()
            })?,
            VaultReconciliation::LocalOnly
        ));
        let proof = vault.verified()?;
        assert_eq!(proof.keys(), &vault.keys);
        assert_ne!(proof.keys(), &prior_keys);

        let mut approval = vault.approval(&vault.app, &vault.signing)?;
        let VaultOperation::JoinApproved {
            members_key_ciphertext,
            ..
        } = &mut approval
        else {
            anyhow::bail!("expected an approval")
        };
        *members_key_ciphertext = vault.keys.members_key.seal_for(&peer.public_key())?;
        vault.append(vec![approval])?;
        assert!(vault.verified().is_err());
        vault.keys.secrets_key = SymmetricKey::try_from("ab".repeat(32))?;
        vault.keys.members_key = SymmetricKey::try_from("AB".repeat(32))?;
        vault.append(vec![vault.approval(&vault.app, &vault.signing)?])?;
        assert!(matches!(
            VerifiedVaultReconciliation::verify(vault.request()),
            Err(MultiDeviceError::Validation(
                ValidationError::SymmetricKeyInvalid
            ))
        ));
        Ok(())
    }

    #[test]
    fn merging_a_rotation_cannot_replay_a_grant_from_its_sibling_branch() -> anyhow::Result<()> {
        let old = SignedVault::new()?;
        let mut rotated = old.clone();
        rotated.rotate()?;
        // This old-epoch branch descends from the trigger but skips its commit.
        // The extra generation makes the stale approval sort after the commit.
        let sibling = old.sign(vec![rotated.key_epoch.clone()], vec![])?;
        let branch = sibling.id()?;
        assert_eq!(rotated.insert(sibling)?, EventInsertStatus::Applied);

        let mut neutral = rotated.clone();
        neutral.advance_checkpoint()?;
        assert_eq!(neutral.verified()?.keys(), &rotated.keys);

        let peer = AppKey::generate()?;
        let (signer, _) = SigningIdentity::generate()?;
        for approval in [
            old.approval(&old.app, &old.signing)?,
            old.approval(&peer, &signer)?,
        ] {
            let mut fork = rotated.clone();
            let grant = old.sign(vec![branch.clone()], vec![approval])?;
            let grant_id = grant.id()?;
            assert_eq!(fork.insert(grant)?, EventInsertStatus::Applied);
            assert!(fork.graph.are_concurrent(&grant_id, &fork.checkpoint));
            fork.advance_checkpoint()?;
            assert!(matches!(
                VerifiedVaultReconciliation::verify(fork.request()),
                Err(MultiDeviceError::InvalidDeviceIdentity(_))
            ));
        }
        Ok(())
    }

    #[test]
    fn commitments_must_match_the_actual_rotation_even_after_later_epochs() -> anyhow::Result<()> {
        let mut vault = SignedVault::new()?;
        let prior = KeyringVaultEventId::try_from(&vault.key_epoch)?;
        let parent = KeyringVaultEventId::try_from(&vault.checkpoint)?;
        vault.rotate()?;
        let epoch = KeyringVaultEventId::try_from(&vault.key_epoch)?;
        let commit = KeyringVaultEventId::try_from(&vault.checkpoint)?;
        vault.advance_checkpoint()?;
        let later = KeyringVaultEventId::try_from(&vault.checkpoint)?;
        vault.rotate()?;
        let proof = vault.verified()?;
        let marker = VaultReconciliationCommit {
            store_id: &vault.store_id,
            previous_key_epoch: &prior,
            previous_checkpoint: &parent,
            key_epoch: &epoch,
            checkpoint: &commit,
        };
        proof.validate_commit(marker)?;
        for forged in [
            VaultReconciliationCommit {
                previous_key_epoch: &parent,
                ..marker
            },
            VaultReconciliationCommit {
                previous_checkpoint: &prior,
                ..marker
            },
            VaultReconciliationCommit {
                key_epoch: &parent,
                ..marker
            },
            VaultReconciliationCommit {
                checkpoint: &later,
                ..marker
            },
            VaultReconciliationCommit {
                store_id: &StoreId::generate()?,
                ..marker
            },
        ] {
            assert!(proof.validate_commit(forged).is_err());
        }
        Ok(())
    }

    #[test]
    fn no_proof_for_a_mismatched_store_head_or_uncommitted_epoch() -> anyhow::Result<()> {
        let mut vault = SignedVault::new()?;
        let root = vault.checkpoint.clone();
        vault.advance_checkpoint()?;
        for request in [
            VaultReconciliationRequest {
                store_id: &StoreId::generate()?,
                ..vault.request()
            },
            VaultReconciliationRequest {
                checkpoint: &root,
                ..vault.request()
            },
            VaultReconciliationRequest {
                key_epoch: &root,
                ..vault.request()
            },
        ] {
            assert!(VerifiedVaultReconciliation::verify(request).is_err());
        }
        let mut fork = vault.clone();
        let branch = fork.sign(
            vec![root.clone()],
            vec![VaultOperation::MemberRenamed {
                device_id: vault.app.app_id().clone(),
                label: MemberLabel::from("Other".to_owned()),
            }],
        )?;
        assert_eq!(fork.insert(branch)?, EventInsertStatus::Applied);
        assert!(fork.verified().is_err());

        let mut invalid = vault.clone();
        invalid.key_epoch = root;
        invalid.advance_checkpoint()?;
        assert!(invalid.verified().is_err());

        let missing = vault.sign(vec![vault.key_epoch.clone()], vec![])?;
        let mut pending = vault.clone();
        assert!(matches!(
            pending.insert(missing)?,
            EventInsertStatus::Pending(_)
        ));
        assert!(pending.verified().is_err());

        vault.append(vec![VaultOperation::DeviceRevoked {
            device_id: AppKey::generate()?.app_id().clone(),
        }])?;
        assert!(vault.verified().is_err());
        Ok(())
    }
}
