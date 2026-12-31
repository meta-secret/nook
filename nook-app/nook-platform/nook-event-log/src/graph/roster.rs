//! Signed vault roster derived from approvals and revocations.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::collections::BTreeMap;

use nook_auth2::{AppId, DevicePublicKey, DeviceSigningPublicKey, MemberLabel};

use super::EventGraph;
use crate::event::VaultOperation;
use crate::{EventId, EventResult};

/// One device authorized by the vault's signed event graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultRosterMember {
    pub device_id: AppId,
    pub encryption_public_key: DevicePublicKey,
    pub signing_public_key: DeviceSigningPublicKey,
    pub label: MemberLabel,
}

/// Active and revoked devices of one vault.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultAuthorizedRoster {
    pub members: Vec<VaultRosterMember>,
    pub revoked: Vec<AppId>,
}

impl EventGraph {
    /// Devices whose `join-approved` causally follows every revocation of the
    /// same device. A revocation concurrent with an approval wins.
    pub fn authorized_roster(&self) -> EventResult<VaultAuthorizedRoster> {
        let mut approvals: Vec<(EventId, VaultRosterMember)> = Vec::new();
        let mut revocations: Vec<(EventId, AppId)> = Vec::new();
        let mut labels: BTreeMap<AppId, MemberLabel> = BTreeMap::new();
        for id in self.topological_order()? {
            let Some(event) = self.events.get(&id) else {
                continue;
            };
            for operation in &event.body.operations {
                match operation {
                    VaultOperation::JoinApproved {
                        device_id,
                        encryption_public_key,
                        signing_public_key,
                        label,
                        ..
                    } if !signing_public_key.is_empty() => approvals.push((
                        id.clone(),
                        VaultRosterMember {
                            device_id: device_id.clone(),
                            encryption_public_key: encryption_public_key.clone(),
                            signing_public_key: signing_public_key.clone(),
                            label: label.clone(),
                        },
                    )),
                    VaultOperation::DeviceRevoked { device_id } => {
                        revocations.push((id.clone(), device_id.clone()));
                    }
                    VaultOperation::MemberRenamed { device_id, label } => {
                        labels.insert(device_id.clone(), label.clone());
                    }
                    _ => {}
                }
            }
        }
        let mut members: BTreeMap<AppId, VaultRosterMember> = BTreeMap::new();
        for (approval, member) in approvals {
            let survives = revocations
                .iter()
                .filter(|(_, revoked)| *revoked == member.device_id)
                .all(|(revocation, _)| self.is_ancestor(revocation, &approval));
            if survives {
                members.insert(member.device_id.clone(), member);
            }
        }
        for (device_id, label) in labels {
            if let Some(member) = members.get_mut(&device_id) {
                member.label = label;
            }
        }
        let mut revoked = revocations
            .into_iter()
            .map(|(_, device_id)| device_id)
            .filter(|device_id| !members.contains_key(device_id))
            .collect::<Vec<_>>();
        revoked.sort();
        revoked.dedup();
        Ok(VaultAuthorizedRoster {
            members: members.into_values().collect(),
            revoked,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::authorization::tests::signed_operation;
    use super::*;
    use crate::VaultEvent;
    use crate::keyring_control::test_fixtures::Installation;
    use crate::test_support::signing_key;

    #[test]
    fn roster_keeps_approved_devices_and_drops_revoked_ones() -> anyhow::Result<()> {
        let owner = signing_key();
        let phone = Installation::new()?;
        let tablet = Installation::new()?;
        let genesis = VaultEvent::fixture_genesis(&owner)?;
        let genesis_id = genesis.id()?;
        let approve = signed_operation(vec![genesis_id], phone.keys("").join_approval()?, &owner)?;
        let approve_id = approve.id()?;
        let approve_tablet =
            signed_operation(vec![approve_id], tablet.keys("").join_approval()?, &owner)?;
        let approve_tablet_id = approve_tablet.id()?;
        let rename = signed_operation(
            vec![approve_tablet_id],
            VaultOperation::MemberRenamed {
                device_id: phone.app.app_id().clone(),
                label: MemberLabel::from("Phone".to_owned()),
            },
            &owner,
        )?;
        let rename_id = rename.id()?;
        let revoke = signed_operation(
            vec![rename_id],
            VaultOperation::DeviceRevoked {
                device_id: tablet.app.app_id().clone(),
            },
            &owner,
        )?;
        let mut graph = EventGraph::new();
        for event in [genesis, approve, approve_tablet, rename, revoke] {
            graph = graph.insert_fixture_event(event)?.graph;
        }
        let roster = graph.authorized_roster()?;
        assert_eq!(roster.members.len(), 1);
        let member = roster
            .members
            .first()
            .ok_or_else(|| crate::EventError::MissingEvent {
                event_id: "roster member".to_owned(),
            })?;
        assert_eq!(&member.device_id, phone.app.app_id());
        assert_eq!(member.encryption_public_key, phone.app.public_key());
        assert_eq!(member.label.as_str(), "Phone");
        assert_eq!(
            member.signing_public_key,
            nook_auth2::DeviceSigningPublicKey::from(&phone.signer)
        );
        assert_eq!(roster.revoked, vec![tablet.app.app_id().clone()]);
        Ok(())
    }
}
