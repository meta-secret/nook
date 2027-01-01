//! Project verified provider metadata. Only a member app key can open the
//! creator's device evidence or obtain a roster for the picker.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::vault_access_check::CheckedVaultSource;
use nook_auth2::{MemberLabel, ProviderDisplayName};
use nook_event_log::KeyringEventV2;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::errors::{EventError, ValidationError, VaultError, VaultResult};
use crate::{
    AppId, AppKey, CreationOrigin, CreationRpId, CreatorDevice, CreatorDeviceRequest,
    CredentialCheckReport, FilingKeyring, KeyringControlLog, KeyringControlOperation,
    KeyringControlState, KeyringControlVault, KeyringEvent, KeyringMemberKeys, KeyringMemberKind,
    KeyringProvenance, KeyringPublicName, KeyringVaultDekLookup, KnownVaultName, ObservedRpId,
    ProviderInstant, ProviderVaultName, ProviderVaultSummary, ProviderVaultTime, StoreId,
    SymmetricKey, VaultCheckOutcome,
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

impl From<&KeyringProvenance> for ProviderSiteHint {
    fn from(provenance: &KeyringProvenance) -> Self {
        match provenance {
            KeyringProvenance::Unrecorded => Self::Unrecorded,
            KeyringProvenance::Recorded { origin, rp_id, .. } => match rp_id.signed() {
                CreationRpId::Unrecorded => Self::Recorded {
                    origin: origin.clone(),
                },
                CreationRpId::Observed(id) => Self::RecordedWithPasskey {
                    origin: origin.clone(),
                    rp_id: id.clone(),
                },
            },
        }
    }
}

/// Creation facts for the unlocked overview, separate from the current
/// members. The original founder may have since left the keyring.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state")]
pub enum ProviderKeyringCreation {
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
    log: &'a KeyringControlLog,
    state: KeyringControlState,
    genesis: &'a KeyringEvent,
    founder: &'a KeyringMemberKeys,
}

impl From<VerifiedKeyring<'_>> for KeyringControlState {
    fn from(verified: VerifiedKeyring<'_>) -> Self {
        verified.state
    }
}

pub(super) enum MemberAccess<'a> {
    Granted(OpeningMember<'a>),
    Denied,
}

/// Member-only projections borrow the exact signed snapshot and the
/// matching app key. Neither can be replaced after checking membership.
pub(super) struct OpeningMember<'a> {
    verified: &'a VerifiedKeyring<'a>,
    app_key: &'a AppKey,
}

impl<'a> VerifiedKeyring<'a> {
    pub(crate) fn read(log: &'a KeyringControlLog) -> VaultResult<Self> {
        let state = KeyringControlState::project(log)?;
        let genesis = log
            .genesis_id()
            .and_then(|id| log.event(id))
            .ok_or_else(|| {
                EventError::KeyringControlInvalid("missing keyring genesis".to_owned())
            })?;
        let [KeyringControlOperation::KeyringCreated { founder }] =
            genesis.body.operations.as_slice()
        else {
            return Err(
                EventError::KeyringControlInvalid("invalid keyring genesis".to_owned()).into(),
            );
        };
        Ok(Self {
            log,
            state,
            genesis,
            founder,
        })
    }

    pub(crate) fn state(&self) -> &KeyringControlState {
        &self.state
    }

    pub(super) fn applicant_events(&self, app_id: &AppId) -> VaultResult<Vec<crate::EventId>> {
        crate::ListedKeyringLog::applicant_events(self.log, app_id)
    }

    fn registration(&self, vault: &KeyringControlVault) -> VaultResult<&KeyringEvent> {
        Ok(self
            .log
            .event(&vault.registered_in)
            .ok_or_else(|| EventError::MissingEvent {
                event_id: vault.registered_in.clone(),
            })?)
    }

    fn registrar(&self, event: &KeyringEvent) -> ProviderVaultRegistrar {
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

    pub(crate) fn locked_details(&self) -> VaultResult<ProviderKeyringDetails> {
        let mut vaults = Vec::with_capacity(self.state.vaults.len());
        for vault in &self.state.vaults {
            let registered = self.registration(vault)?;
            vaults.push(ProviderKeyringVault {
                store_id: vault.store_id.clone(),
                name: ProviderVaultName::Unknown,
                site: ProviderSiteHint::from(registered.provenance()),
            });
        }
        Ok(ProviderKeyringDetails {
            created_at: ProviderVaultTime::try_from(self.genesis)?,
            site: ProviderSiteHint::from(self.genesis.provenance()),
            devices: ProviderKeyringDevices::Locked,
            vaults,
        })
    }

    pub(super) fn access<'v>(&'v self, app_key: &'v AppKey) -> MemberAccess<'v> {
        match self.state.member(app_key.app_id()) {
            Some(member)
                if matches!(member.kind, KeyringMemberKind::App { .. })
                    && member.keys.encryption_public_key == app_key.public_key() =>
            {
                MemberAccess::Granted(OpeningMember {
                    verified: self,
                    app_key,
                })
            }
            Some(_) | None => MemberAccess::Denied,
        }
    }

    pub(crate) fn creation(&self, app_key: &AppKey) -> VaultResult<ProviderKeyringCreation> {
        match self.access(app_key) {
            MemberAccess::Granted(member) => member.try_into(),
            MemberAccess::Denied => Ok(ProviderKeyringCreation::Unavailable),
        }
    }
}

/// A grant can open a name only in the source for its own store.
pub(super) struct CheckedGrant {
    store_id: StoreId,
    key: SymmetricKey,
}

impl CheckedGrant {
    pub(super) fn check(&self, source: &CheckedVaultSource) -> VaultResult<VaultCheckOutcome> {
        match source {
            source if source.for_store(&self.store_id) => Ok(VaultCheckOutcome::Opens {
                name: source.name(&self.key)?,
            }),
            _ => Ok(VaultCheckOutcome::DoesNotOpen),
        }
    }
}

impl OpeningMember<'_> {
    fn state(&self) -> &KeyringControlState {
        self.verified.state()
    }

    pub(super) fn display_name(&self) -> VaultResult<ProviderVaultName> {
        let state = self.state();
        Ok(match &state.public_name {
            KeyringPublicName::Published(name) => ProviderDisplayName::from(name).into(),
            KeyringPublicName::Unpublished => {
                self.app_key.open_keyring_name(&state.sealed_name)?.into()
            }
        })
    }

    pub(super) fn vault_grants(&self) -> VaultResult<Vec<CheckedGrant>> {
        let mut keys = Vec::new();
        for vault in &self.state().vaults {
            if let KeyringVaultDekLookup::Granted(dek) =
                vault.current_dek_for(self.app_key.app_id())
            {
                keys.push(CheckedGrant {
                    store_id: vault.store_id.clone(),
                    key: self.app_key.decrypt_envelope(&dek.secrets_key_ciphertext)?,
                });
            }
        }
        Ok(keys)
    }

    fn creator_device(&self) -> CreatorDevice {
        CreatorDevice::open(CreatorDeviceRequest {
            provenance: self.verified.genesis.provenance(),
            app_key: self.app_key,
        })
    }

    fn registrations(&self) -> VaultResult<Vec<ProviderVaultRegistration>> {
        let mut registrations = Vec::with_capacity(self.state().vaults.len());
        for vault in &self.state().vaults {
            let event = self.verified.registration(vault)?;
            registrations.push(ProviderVaultRegistration {
                store_id: vault.store_id.clone(),
                site: ProviderSiteHint::from(event.provenance()),
                registered_at: ProviderVaultTime::try_from(event)?,
                registrar: self.verified.registrar(event),
                registrar_device: CreatorDevice::open(CreatorDeviceRequest {
                    provenance: event.provenance(),
                    app_key: self.app_key,
                }),
            });
        }
        Ok(registrations)
    }
}

impl TryFrom<OpeningMember<'_>> for ProviderKeyringCreation {
    type Error = VaultError;

    fn try_from(member: OpeningMember<'_>) -> VaultResult<Self> {
        Ok(Self::Verified {
            created_at: ProviderVaultTime::try_from(member.verified.genesis)?,
            site: ProviderSiteHint::from(member.verified.genesis.provenance()),
            creator: ProviderKeyringDevice::from(member.verified.founder),
            creator_device: member.creator_device(),
            registrations: member.registrations()?,
        })
    }
}

impl TryFrom<OpeningMember<'_>> for ProviderKeyringDevices {
    type Error = VaultError;

    fn try_from(member: OpeningMember<'_>) -> VaultResult<Self> {
        // An invalid genesis timestamp also invalidates a roster read.
        ProviderVaultTime::try_from(member.verified.genesis)?;
        Ok(Self::Listed {
            creator: ProviderKeyringDevice::from(member.verified.founder),
            creator_device: member.creator_device(),
            registrations: member.registrations()?,
            devices: member
                .state()
                .device_members()
                .map(|device| ProviderKeyringDevice::from(&device.keys))
                .collect(),
        })
    }
}

impl TryFrom<&KeyringEventV2> for ProviderVaultTime {
    type Error = ValidationError;

    fn try_from(event: &KeyringEventV2) -> Result<Self, Self::Error> {
        Ok(Self::Reported {
            at: ProviderInstant::parse_rfc3339(event.body.created_at.as_str())?,
        })
    }
}

/// A keyring discovered from its control log. Vault namespaces retain
/// lightweight filing keyrings, rather than repeating each keyring's roster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct ProviderListedKeyring {
    pub keyring: FilingKeyring,
    pub details: ProviderKeyringDetails,
}

impl ProviderListedKeyring {
    /// Only a check that opened this keyring can reveal its member details.
    /// A grant for an individual vault can still supply the vault's name.
    pub(crate) fn after_checks(&self, checks: &[CredentialCheckReport]) -> ProviderKeyringDetails {
        let mut details = self.details.clone();
        details.devices = checks
            .iter()
            .flat_map(|report| &report.keyrings)
            .find(|checked| {
                checked.keyring_id == self.keyring.keyring_id
                    && checked.outcome == crate::KeyringCheckOutcome::Opens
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

impl From<&[ProviderVaultSummary]> for ProviderKeyringDetails {
    fn from(vaults: &[ProviderVaultSummary]) -> Self {
        Self {
            vaults: vaults.iter().map(ProviderKeyringVault::from).collect(),
            ..Self::default()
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

impl From<&KeyringMemberKeys> for ProviderKeyringDevice {
    fn from(member: &KeyringMemberKeys) -> Self {
        Self {
            app_id: member.app_id.clone(),
            label: member.label.trimmed(),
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
                .flat_map(|report| &report.keyrings)
                .flat_map(|keyring| &keyring.vaults)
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
