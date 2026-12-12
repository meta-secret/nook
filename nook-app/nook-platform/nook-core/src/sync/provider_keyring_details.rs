//! Project verified provider metadata. Only a member app key can open the
//! creator's device evidence or obtain a roster for the picker.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_auth2::MemberLabel;
use nook_event_log::IdentityEventV2;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::errors::{EventError, ValidationError, VaultResult};
use crate::{
    AppId, AppKey, CreationOrigin, CreationRpId, CreatorDevice, CreatorDeviceRequest,
    CredentialCheckReport, FilingIdentity, IdentityControlLog, IdentityControlOperation,
    IdentityControlState, IdentityControlVault, IdentityEvent, IdentityMemberKeys,
    IdentityMemberKind, IdentityProvenance, KnownVaultName, ObservedRpId, ProviderInstant,
    ProviderVaultName, ProviderVaultSummary, ProviderVaultTime, StoreId, VaultCheckOutcome,
};

/// The recorded origin includes the port where relevant. A relying party
/// is independent evidence, never inferred from that origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state")]
pub enum ProviderSiteHint {
    Unrecorded,
    Recorded {
        #[tsify(type = "string")]
        origin: CreationOrigin,
    },
    RecordedWithPasskey {
        #[tsify(type = "string")]
        origin: CreationOrigin,
        #[tsify(type = "string")]
        rp_id: ObservedRpId,
    },
}

impl From<&IdentityProvenance> for ProviderSiteHint {
    fn from(provenance: &IdentityProvenance) -> Self {
        match provenance {
            IdentityProvenance::Unrecorded => Self::Unrecorded,
            IdentityProvenance::Recorded { origin, rp_id, .. } => {
                match rp_id.as_family().signed() {
                    CreationRpId::Unrecorded => Self::Recorded {
                        origin: origin.clone(),
                    },
                    CreationRpId::Observed(id) => Self::RecordedWithPasskey {
                        origin: origin.clone(),
                        rp_id: id.clone(),
                    },
                }
            }
        }
    }
}

/// Creation facts for the unlocked overview, separate from the current
/// members. The original founder may have since left the keyring.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state")]
pub enum KeyringCreation {
    Unavailable,
    Verified {
        created_at: ProviderVaultTime,
        site: ProviderSiteHint,
        creator: ProviderKeyringDevice,
        creator_device: CreatorDevice,
        registrations: Vec<ProviderVaultRegistration>,
    },
}

/// Registration can happen later and on a different site from creation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct ProviderVaultRegistration {
    pub store_id: StoreId,
    pub site: ProviderSiteHint,
    pub registered_at: ProviderVaultTime,
    pub registrar: ProviderVaultRegistrar,
    pub registrar_device: CreatorDevice,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state")]
pub enum ProviderVaultRegistrar {
    Unavailable,
    Member { member: ProviderKeyringDevice },
}

/// Keep the projected membership and the signed events it references
/// together for both public and member-only reads.
pub(crate) struct VerifiedKeyring<'a> {
    log: &'a IdentityControlLog,
    state: IdentityControlState,
    genesis: &'a IdentityEvent,
    founder: &'a IdentityMemberKeys,
}

pub(crate) enum MemberAccess {
    Granted,
    Denied,
}

impl<'a> VerifiedKeyring<'a> {
    pub(crate) fn read(log: &'a IdentityControlLog) -> VaultResult<Self> {
        let state = IdentityControlState::project(log)?;
        let genesis = log
            .genesis_id()
            .and_then(|id| log.event(id))
            .ok_or_else(|| {
                EventError::IdentityControlInvalid("missing identity genesis".to_owned())
            })?;
        let [IdentityControlOperation::IdentityCreated { founder }] =
            genesis.body.operations.as_slice()
        else {
            return Err(
                EventError::IdentityControlInvalid("invalid identity genesis".to_owned()).into(),
            );
        };
        Ok(Self {
            log,
            state,
            genesis,
            founder,
        })
    }

    pub(crate) fn state(&self) -> &IdentityControlState {
        &self.state
    }

    fn registration(&self, vault: &IdentityControlVault) -> VaultResult<&IdentityEvent> {
        Ok(self
            .log
            .event(&vault.registered_in)
            .ok_or_else(|| EventError::MissingEvent {
                event_id: vault.registered_in.as_str().to_owned(),
            })?)
    }

    fn registrar(&self, event: &IdentityEvent) -> ProviderVaultRegistrar {
        let mut matching = self.state.app_members().filter(|(member, _)| {
            member.keys.signing_public_key == event.body.actor_signing_public_key
        });
        match matching.next() {
            Some((member, _)) if matching.next().is_none() => ProviderVaultRegistrar::Member {
                member: ProviderKeyringDevice::from(&member.keys),
            },
            Some(_) | None => ProviderVaultRegistrar::Unavailable,
        }
    }

    fn registrations(&self, app_key: &AppKey) -> VaultResult<Vec<ProviderVaultRegistration>> {
        let mut registrations = Vec::with_capacity(self.state.vaults.len());
        for vault in &self.state.vaults {
            let event = self.registration(vault)?;
            registrations.push(ProviderVaultRegistration {
                store_id: vault.store_id.clone(),
                site: ProviderSiteHint::from(event.provenance()?),
                registered_at: ProviderVaultTime::try_from(event)?,
                registrar: self.registrar(event),
                registrar_device: CreatorDevice::open(CreatorDeviceRequest {
                    provenance: event.provenance()?,
                    app_key,
                }),
            });
        }
        Ok(registrations)
    }

    pub(crate) fn locked_details(&self) -> VaultResult<ProviderKeyringDetails> {
        let mut vaults = Vec::with_capacity(self.state.vaults.len());
        for vault in &self.state.vaults {
            let registered = self.registration(vault)?;
            vaults.push(ProviderKeyringVault {
                store_id: vault.store_id.clone(),
                name: ProviderVaultName::Unknown,
                site: ProviderSiteHint::from(registered.provenance()?),
            });
        }
        Ok(ProviderKeyringDetails {
            created_at: ProviderVaultTime::try_from(self.genesis)?,
            site: ProviderSiteHint::from(self.genesis.provenance()?),
            devices: ProviderKeyringDevices::Locked,
            vaults,
        })
    }

    pub(crate) fn access(&self, app_key: &AppKey) -> MemberAccess {
        match self.state.member(app_key.app_id()) {
            Some(member)
                if matches!(member.kind, IdentityMemberKind::App { .. })
                    && member.keys.encryption_public_key == app_key.public_key() =>
            {
                MemberAccess::Granted
            }
            Some(_) | None => MemberAccess::Denied,
        }
    }

    pub(crate) fn creation(&self, app_key: &AppKey) -> VaultResult<KeyringCreation> {
        if let MemberAccess::Denied = self.access(app_key) {
            return Ok(KeyringCreation::Unavailable);
        }
        let provenance = self.genesis.provenance()?;
        Ok(KeyringCreation::Verified {
            created_at: ProviderVaultTime::try_from(self.genesis)?,
            site: ProviderSiteHint::from(provenance),
            creator: ProviderKeyringDevice::from(self.founder),
            creator_device: CreatorDevice::open(CreatorDeviceRequest {
                provenance,
                app_key,
            }),
            registrations: self.registrations(app_key)?,
        })
    }

    pub(crate) fn devices(&self, app_key: &AppKey) -> VaultResult<ProviderKeyringDevices> {
        match self.creation(app_key)? {
            KeyringCreation::Unavailable => Ok(ProviderKeyringDevices::Locked),
            KeyringCreation::Verified {
                creator,
                creator_device,
                registrations,
                ..
            } => Ok(ProviderKeyringDevices::Listed {
                creator,
                creator_device,
                registrations,
                devices: self
                    .state
                    .device_members()
                    .map(|member| ProviderKeyringDevice::from(&member.keys))
                    .collect(),
            }),
        }
    }
}

impl TryFrom<&IdentityEventV2> for ProviderVaultTime {
    type Error = ValidationError;

    fn try_from(event: &IdentityEventV2) -> Result<Self, Self::Error> {
        Ok(Self::Reported {
            at: ProviderInstant::parse_rfc3339(event.body.created_at.as_str())?,
        })
    }
}

/// A keyring discovered from its control log. Vault namespaces retain
/// lightweight filing identities, rather than repeating each keyring's roster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct ProviderListedIdentity {
    pub identity: FilingIdentity,
    pub details: ProviderKeyringDetails,
}

impl ProviderListedIdentity {
    /// Only a check that opened this keyring can reveal its member details.
    /// A grant for an individual vault can still supply the vault's name.
    pub(crate) fn after_checks(&self, checks: &[CredentialCheckReport]) -> ProviderKeyringDetails {
        let mut details = self.details.clone();
        details.devices = checks
            .iter()
            .flat_map(|report| &report.identities)
            .find(|checked| {
                checked.identity_id == self.identity.identity_id
                    && checked.outcome == crate::IdentityCheckOutcome::Opens
            })
            .map_or(ProviderKeyringDevices::Locked, |checked| {
                checked.devices.clone()
            });
        for vault in &mut details.vaults {
            vault.name = ProviderVaultNameLookup {
                store_id: &vault.store_id,
                name: &vault.name,
            }
            .after_checks(checks);
        }
        details
    }
}

/// The verified device and vault links. A namespace without a control log
/// can name a vault it files but cannot establish the device roster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct ProviderKeyringDetails {
    pub created_at: ProviderVaultTime,
    pub site: ProviderSiteHint,
    pub devices: ProviderKeyringDevices,
    pub vaults: Vec<ProviderKeyringVault>,
}

impl Default for ProviderKeyringDetails {
    fn default() -> Self {
        Self {
            created_at: ProviderVaultTime::Unreported,
            site: ProviderSiteHint::Unrecorded,
            devices: ProviderKeyringDevices::Unavailable,
            vaults: Vec::new(),
        }
    }
}

impl ProviderKeyringDetails {
    pub(crate) fn named(&self, names: &[KnownVaultName]) -> Self {
        let mut details = self.clone();
        for vault in &mut details.vaults {
            vault.name = ProviderVaultName::of(&vault.store_id, names);
        }
        details
    }

    pub(crate) fn from_namespaces(vaults: &[ProviderVaultSummary]) -> Self {
        Self {
            vaults: vaults.iter().map(ProviderKeyringVault::from).collect(),
            ..Self::default()
        }
    }
}

/// The distinction between a verified roster and a missing control log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify, Default)]
#[serde(tag = "state")]
pub enum ProviderKeyringDevices {
    #[default]
    Unavailable,
    Locked,
    Listed {
        creator: ProviderKeyringDevice,
        creator_device: CreatorDevice,
        registrations: Vec<ProviderVaultRegistration>,
        devices: Vec<ProviderKeyringDevice>,
    },
}

/// An active device, represented by the app key that brought it to the
/// keyring. Its id and label are read from the signed member record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct ProviderKeyringDevice {
    #[tsify(type = "string")]
    pub app_id: AppId,
    #[tsify(type = "string")]
    pub label: MemberLabel,
}

impl From<&IdentityMemberKeys> for ProviderKeyringDevice {
    fn from(member: &IdentityMemberKeys) -> Self {
        Self {
            app_id: member.app_id.clone(),
            label: MemberLabel::from_trusted(member.label.as_str().trim().to_owned()),
        }
    }
}

/// A vault link with a local or decrypted label, when known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct ProviderKeyringVault {
    pub store_id: StoreId,
    pub name: ProviderVaultName,
    pub site: ProviderSiteHint,
}

impl From<&ProviderVaultSummary> for ProviderKeyringVault {
    fn from(vault: &ProviderVaultSummary) -> Self {
        Self {
            store_id: vault.store_id.clone(),
            name: vault.name.clone(),
            site: ProviderSiteHint::Unrecorded,
        }
    }
}

pub(crate) struct ProviderVaultNameLookup<'a> {
    pub(crate) store_id: &'a StoreId,
    pub(crate) name: &'a ProviderVaultName,
}

impl ProviderVaultNameLookup<'_> {
    /// Keep a locally known name, otherwise use a check that opened this vault.
    pub(crate) fn after_checks(self, checks: &[CredentialCheckReport]) -> ProviderVaultName {
        match self.name {
            ProviderVaultName::Named { .. } => self.name.clone(),
            ProviderVaultName::Unknown => checks
                .iter()
                .flat_map(|report| &report.identities)
                .flat_map(|identity| &identity.vaults)
                .filter(|vault| &vault.store_id == self.store_id)
                .find_map(|vault| match &vault.outcome {
                    VaultCheckOutcome::Opens {
                        name: name @ ProviderVaultName::Named { .. },
                    } => Some(name.clone()),
                    VaultCheckOutcome::Opens {
                        name: ProviderVaultName::Unknown,
                    }
                    | VaultCheckOutcome::DoesNotOpen => None,
                })
                .unwrap_or(ProviderVaultName::Unknown),
        }
    }
}
