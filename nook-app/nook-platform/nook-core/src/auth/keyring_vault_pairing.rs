//! Which vaults of its keyring a member installation still has to pair.
//!
//! The browser extension keeps one pairing grant per vault. After it joins
//! a keyring, vaults other members create later reach it through the
//! keyring log; it pairs each vault the keyring grants it and it has no
//! grant for. A vault the keyring has not granted it yet stays listed, so
//! the extension can say so instead of skipping it.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::keyring_control_snapshot::{
    KeyringControlSnapshot, KeyringControlStanding, KeyringVaultView,
};

/// This installation's keyring and the vaults it already pairs.
pub struct KeyringVaultPairingRequest<'a> {
    pub snapshot: &'a KeyringControlSnapshot,
    /// Store ids of the vaults this installation holds pairing grants for.
    pub paired_store_ids: &'a [String],
}

/// The vaults of the keyring left to pair here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct KeyringVaultPairingPlan {
    pub keyring_id: String,
    pub keyring_label: String,
    pub standing: KeyringControlStanding,
    /// Vaults whose key the keyring grants this installation and that it
    /// does not pair yet.
    pub to_pair: Vec<String>,
    /// Vaults it does not pair whose key the keyring has not granted it.
    pub awaiting_grant: Vec<String>,
}

/// Detached snapshots can contain previously cached grants. Only current
/// membership admits the vault rows into a pairing decision.
enum PairingScope<'a> {
    Member {
        vaults: &'a [KeyringVaultView],
        paired: &'a [String],
    },
    Inactive,
}

impl<'a> From<&KeyringVaultPairingRequest<'a>> for PairingScope<'a> {
    fn from(request: &KeyringVaultPairingRequest<'a>) -> Self {
        match request.snapshot.standing {
            KeyringControlStanding::Member => Self::Member {
                vaults: &request.snapshot.vaults,
                paired: request.paired_store_ids,
            },
            KeyringControlStanding::NotReplicated
            | KeyringControlStanding::PendingJoin
            | KeyringControlStanding::Revoked
            | KeyringControlStanding::NotListed => Self::Inactive,
        }
    }
}

impl KeyringVaultPairingRequest<'_> {
    #[must_use]
    pub fn plan(&self) -> KeyringVaultPairingPlan {
        let mut plan = KeyringVaultPairingPlan {
            keyring_id: self.snapshot.keyring_id.clone(),
            keyring_label: self.snapshot.keyring_label.clone(),
            standing: self.snapshot.standing,
            to_pair: Vec::new(),
            awaiting_grant: Vec::new(),
        };
        let PairingScope::Member { vaults, paired } = PairingScope::from(self) else {
            return plan;
        };
        for vault in vaults
            .iter()
            .filter(|vault| !paired.contains(&vault.store_id))
        {
            let destination = match vault {
                KeyringVaultView {
                    granted_to_current_installation: true,
                    ..
                } => &mut plan.to_pair,
                KeyringVaultView {
                    granted_to_current_installation: false,
                    ..
                } => &mut plan.awaiting_grant,
            };
            destination.push(vault.store_id.clone());
        }
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(store_id: &str, granted: bool) -> KeyringVaultView {
        KeyringVaultView {
            store_id: store_id.to_owned(),
            granted_to_current_installation: granted,
            members_missing_dek: Vec::new(),
        }
    }

    fn snapshot(
        standing: KeyringControlStanding,
        vaults: Vec<KeyringVaultView>,
    ) -> KeyringControlSnapshot {
        KeyringControlSnapshot {
            keyring_id: "keyring-1".to_owned(),
            keyring_label: "Family".to_owned(),
            standing,
            creation: crate::ProviderKeyringCreation::Unavailable,
            members: Vec::new(),
            devices: Vec::new(),
            device_count: 0,
            extension_on_this_device: crate::BrowserExtensionMembership::NotJoined,
            join_requests: Vec::new(),
            vaults,
            mounts: Vec::new(),
            recovery_passphrases: Vec::new(),
        }
    }

    fn plan(snapshot: &KeyringControlSnapshot, paired: &[&str]) -> KeyringVaultPairingPlan {
        let paired_store_ids = paired.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        KeyringVaultPairingRequest {
            snapshot,
            paired_store_ids: &paired_store_ids,
        }
        .plan()
    }

    #[test]
    fn a_member_pairs_vaults_created_after_it_joined() {
        let keyring = snapshot(
            KeyringControlStanding::Member,
            vec![
                vault("approved", true),
                vault("later", true),
                vault("not-shared-yet", false),
                vault("stale", false),
            ],
        );

        let planned = plan(&keyring, &["approved", "stale"]);

        assert_eq!(planned.to_pair, ["later"]);
        assert_eq!(planned.awaiting_grant, ["not-shared-yet"]);
        assert_eq!(planned.keyring_label, "Family");
    }

    #[test]
    fn an_installation_that_is_not_an_active_member_pairs_nothing() {
        for standing in [
            KeyringControlStanding::NotReplicated,
            KeyringControlStanding::PendingJoin,
            KeyringControlStanding::Revoked,
            KeyringControlStanding::NotListed,
        ] {
            let keyring = snapshot(
                standing,
                vec![vault("granted", true), vault("other", false)],
            );

            let planned = plan(&keyring, &[]);

            assert_eq!(planned.standing, standing);
            assert!(planned.to_pair.is_empty());
            assert!(planned.awaiting_grant.is_empty());
        }
    }
}
