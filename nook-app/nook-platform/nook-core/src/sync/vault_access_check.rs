//! Which vaults a passkey opens, proven by decryption.
//!
//! A passkey check re-derives one device's app key from the passkey. The key
//! opens a vault when the identity log it is a member of wraps the vault's
//! current key to it, or when the vault's own log enrolled it; the check
//! proves it by decrypting the key envelope and the vault's name. Results
//! are for the person checking, in memory only: nothing is stored, imported,
//! or written to any source.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::errors::VaultResult;
use crate::provider_keyring_details::{MemberAccess, VerifiedKeyring};
use crate::{
    AgeArmoredCiphertext, AppKey, EventGraph, IdentityControlLog, IdentityId, IdentityPublicName,
    IdentityVaultDekLookup, IdentityWords, LocalEventStore, LocalEventWrite, ProjectedVaultName,
    ProviderIdentityLogEvents, ProviderKeyringDevices, ProviderVaultName, ProviderVaultSummary,
    StoreId, SymmetricKey, VaultCrypto, VaultMetaGraphProjection, VaultMetaState, VaultProjection,
    VaultRecordView,
};

/// One vault a check covers, with the identity whose folder files it and
/// the events its own log holds.
pub struct CheckedVaultEvents {
    pub store_id: StoreId,
    pub filed_under: IdentityId,
    pub events: Vec<LocalEventWrite>,
}

/// Whether a key opened one vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum VaultCheckOutcome {
    /// Its key decrypted; the name is what the vault's log carries.
    Opens { name: ProviderVaultName },
    /// Nothing wraps the vault's key to the checked passkey.
    DoesNotOpen,
}

/// One vault's result in a check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct VaultCheck {
    pub store_id: StoreId,
    /// The first characters of the store token, to tell vaults apart.
    pub short_id: String,
    pub outcome: VaultCheckOutcome,
}

/// Whether a check opened an identity. A passkey belongs to an identity, so
/// it opens every vault the identity keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum IdentityCheckOutcome {
    /// The checked passkey's key is a member of the identity.
    Opens,
    /// The identity does not open, but some of its vaults do: a vault that
    /// enrolled the key on its own.
    VaultsOnly,
    DoesNotOpen,
}

/// One identity of the source, its result, and its vaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct IdentityCheck {
    #[tsify(type = "string")]
    pub identity_id: IdentityId,
    pub words: IdentityWords,
    /// The identity's name, once the checked passkey opened it.
    pub name: ProviderVaultName,
    pub outcome: IdentityCheckOutcome,
    /// A roster is returned only for the keyring the checked key opened.
    pub devices: ProviderKeyringDevices,
    pub vaults: Vec<VaultCheck>,
}

/// The checked passkey, told apart by a non-secret fingerprint of its
/// credential id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct CheckedCredential {
    pub fingerprint: String,
}

/// What one passkey opens in one source, identity by identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct CredentialCheckReport {
    pub credential: CheckedCredential,
    pub identities: Vec<IdentityCheck>,
}

impl CredentialCheckReport {
    /// The keyring this credential proved it belongs to. A grant on an
    /// individual vault does not open its keyring.
    #[must_use]
    pub fn opened_keyring(&self) -> Option<&IdentityId> {
        self.identities
            .iter()
            .find(|identity| identity.outcome == IdentityCheckOutcome::Opens)
            .map(|identity| &identity.identity_id)
    }
}

/// One passkey's re-derived app key against a source's identity logs and
/// vaults.
pub struct PasskeyAccessCheck<'a> {
    pub app_key: &'a AppKey,
    /// A non-secret fingerprint of the passkey's credential id.
    pub fingerprint: String,
    pub identity_logs: Vec<ProviderIdentityLogEvents>,
    pub vaults: Vec<CheckedVaultEvents>,
}

/// The identity the checked app key is a member of, its sealed name, and
/// the vault keys its log wraps to the app key.
struct IdentityGrants {
    member: CheckedMembership,
    keys: Vec<(StoreId, SymmetricKey)>,
}

enum CheckedMembership {
    NoMembership,
    Member {
        identity_id: IdentityId,
        name: ProviderVaultName,
        devices: ProviderKeyringDevices,
    },
}

#[derive(Clone, Copy)]
enum CheckPurpose {
    AccessOnly,
    KeyringPicker,
}

impl PasskeyAccessCheck<'_> {
    /// Report access without opening creator evidence or exposing a roster.
    pub fn report(self) -> VaultResult<CredentialCheckReport> {
        self.report_for(CheckPurpose::AccessOnly)
    }

    /// The recovery picker can also display the opening member's keyring.
    pub fn keyring_report(self) -> VaultResult<CredentialCheckReport> {
        self.report_for(CheckPurpose::KeyringPicker)
    }

    fn report_for(self, purpose: CheckPurpose) -> VaultResult<CredentialCheckReport> {
        let grants = self.identity_grants(purpose)?;
        let mut checked = Vec::with_capacity(self.vaults.len());
        for vault in self.vaults {
            let source = CheckedVaultSource::load(&vault.store_id, vault.events)?;
            let granted = grants
                .keys
                .iter()
                .find(|(store_id, _)| store_id == &vault.store_id)
                .map(|(_, key)| key.clone());
            let secrets_key = match granted {
                Some(key) => Some(key),
                None => source.enrolled_key(self.app_key)?,
            };
            let outcome = match secrets_key {
                Some(key) => VaultCheckOutcome::Opens {
                    name: source.name(&key)?,
                },
                None => VaultCheckOutcome::DoesNotOpen,
            };
            checked.push((vault.filed_under, VaultCheck::of(&vault.store_id, outcome)));
        }
        let listed = self
            .identity_logs
            .iter()
            .map(|log| log.identity_id.clone())
            .collect::<Vec<_>>();
        Ok(CredentialCheckReport {
            credential: CheckedCredential {
                fingerprint: self.fingerprint,
            },
            identities: IdentityCheck::group(IdentityGrouping {
                listed: &listed,
                vaults: checked,
                member: &grants.member,
            }),
        })
    }

    fn identity_grants(&self, purpose: CheckPurpose) -> VaultResult<IdentityGrants> {
        let app_id = self.app_key.app_id();
        for listed in &self.identity_logs {
            if listed.events.is_empty() {
                continue;
            }
            let log = IdentityControlLog::new(listed.identity_id.clone())
                .union_storage_bytes(&listed.events)
                .map_err(|rejection| rejection.cause)?;
            let verified = VerifiedKeyring::read(&log)?;
            let state = verified.state();
            if let MemberAccess::Denied = verified.access(self.app_key) {
                continue;
            }
            let name = match &state.public_name {
                IdentityPublicName::Published(name) => ProviderVaultName::named(name.as_str()),
                IdentityPublicName::Unpublished => match state.sealed_name_for(app_id) {
                    Some(sealed) => {
                        ProviderVaultName::named(self.app_key.open_utf8(sealed)?.as_str())
                    }
                    None => ProviderVaultName::Unknown,
                },
            };
            let mut keys = Vec::new();
            for vault in &state.vaults {
                if let IdentityVaultDekLookup::Granted(dek) = vault.current_dek_for(app_id) {
                    keys.push((
                        vault.store_id.clone(),
                        self.app_key.decrypt_envelope(&dek.secrets_key_ciphertext)?,
                    ));
                }
            }
            return Ok(IdentityGrants {
                member: CheckedMembership::Member {
                    identity_id: listed.identity_id.clone(),
                    name,
                    devices: match purpose {
                        CheckPurpose::AccessOnly => ProviderKeyringDevices::Locked,
                        CheckPurpose::KeyringPicker => verified.devices(self.app_key)?,
                    },
                },
                keys,
            });
        }
        Ok(IdentityGrants {
            member: CheckedMembership::NoMembership,
            keys: Vec::new(),
        })
    }
}

impl VaultCheck {
    fn of(store_id: &StoreId, outcome: VaultCheckOutcome) -> Self {
        Self {
            store_id: store_id.clone(),
            short_id: ProviderVaultSummary::short_id(store_id),
            outcome,
        }
    }
}

/// The checked vaults with the identities filing them, and the identity the
/// key is a member of.
struct IdentityGrouping<'a> {
    listed: &'a [IdentityId],
    vaults: Vec<(IdentityId, VaultCheck)>,
    member: &'a CheckedMembership,
}

impl IdentityCheck {
    /// One entry per identity, in the order the source lists them, each with
    /// its own vaults.
    fn group(grouping: IdentityGrouping<'_>) -> Vec<Self> {
        let IdentityGrouping {
            listed,
            vaults,
            member,
        } = grouping;
        let mut identities: Vec<Self> = Vec::new();
        let order = listed
            .iter()
            .chain(vaults.iter().map(|(identity_id, _)| identity_id));
        for identity_id in order {
            if identities
                .iter()
                .any(|seen| &seen.identity_id == identity_id)
            {
                continue;
            }
            let own = vaults
                .iter()
                .filter(|(filed_under, _)| filed_under == identity_id)
                .map(|(_, vault)| vault.clone())
                .collect::<Vec<_>>();
            identities.push(member.check(CheckedIdentityVaults {
                identity_id,
                vaults: own,
            }));
        }
        identities
    }
}

struct CheckedIdentityVaults<'a> {
    identity_id: &'a IdentityId,
    vaults: Vec<VaultCheck>,
}

impl CheckedMembership {
    fn check(&self, checked: CheckedIdentityVaults<'_>) -> IdentityCheck {
        let CheckedIdentityVaults {
            identity_id,
            vaults,
        } = checked;
        let words = IdentityWords::of(identity_id);
        match self {
            Self::Member {
                identity_id: member_id,
                name,
                devices,
            } if member_id == identity_id => IdentityCheck {
                words,
                identity_id: identity_id.clone(),
                name: name.clone(),
                devices: devices.clone(),
                outcome: IdentityCheckOutcome::Opens,
                vaults,
            },
            Self::Member { .. } | Self::NoMembership => IdentityCheck {
                words,
                identity_id: identity_id.clone(),
                name: ProviderVaultName::Unknown,
                devices: ProviderKeyringDevices::Locked,
                outcome: match vaults
                    .iter()
                    .find(|vault| matches!(vault.outcome, VaultCheckOutcome::Opens { .. }))
                {
                    Some(_) => IdentityCheckOutcome::VaultsOnly,
                    None => IdentityCheckOutcome::DoesNotOpen,
                },
                vaults,
            },
        }
    }
}

/// What reading a granted vault's name found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum GrantedVaultNameRead {
    /// The vault's events were read; a vault never named has no name.
    Read { name: ProviderVaultName },
    /// No provider this browser saved replicates the vault yet, as right
    /// after joining its keyring: the name is read once one does.
    NotReplicatedHereYet,
}

/// One vault the keyring granted this browser, as its provider holds it.
/// Its name lives inside the vault, sealed with its secrets key: a browser
/// that never opened the vault reads it with the key the keyring granted.
pub struct GrantedVaultEvents {
    pub store_id: StoreId,
    pub events: Vec<LocalEventWrite>,
}

impl GrantedVaultEvents {
    /// The name the vault's own log carries, decrypted with its secrets key;
    /// a vault its log never named has none. Nothing is stored or opened.
    pub fn name(self, secrets_key: &SymmetricKey) -> VaultResult<ProviderVaultName> {
        CheckedVaultSource::load(&self.store_id, self.events)?.name(secrets_key)
    }
}

/// One vault's causal graph and projection, built in memory.
pub(crate) struct CheckedVaultSource {
    graph: EventGraph,
    projection: VaultProjection,
}

impl CheckedVaultSource {
    pub(crate) fn load(store_id: &StoreId, events: Vec<LocalEventWrite>) -> VaultResult<Self> {
        let graph = events
            .into_iter()
            .fold(LocalEventStore::new(), LocalEventStore::put_event)
            .load_graph(store_id.as_str())?;
        let projection = VaultProjection::from_graph(&graph, store_id.as_str())?;
        Ok(Self { graph, projection })
    }

    /// The vault's secrets key, when its own log enrolled the app key.
    fn enrolled_key(&self, app_key: &AppKey) -> VaultResult<Option<SymmetricKey>> {
        let mut meta = VaultMetaState::default();
        VaultMetaGraphProjection::new(&self.graph).materialize(&mut meta)?;
        if !meta.enrolled_devices.contains_key(app_key.app_id()) {
            return Ok(None);
        }
        let records = meta.to_stored_records();
        Ok(Some(VaultRecordView::new(&records).secrets_key(app_key)?))
    }

    /// The vault's name, decrypted with its secrets key.
    pub(crate) fn name(&self, secrets_key: &SymmetricKey) -> VaultResult<ProviderVaultName> {
        let crypto = VaultCrypto::new(secrets_key)?;
        Ok(match &self.projection.vault_name {
            ProjectedVaultName::Unnamed => ProviderVaultName::Unknown,
            ProjectedVaultName::Named(ciphertext) => {
                let armored =
                    AgeArmoredCiphertext::from_trusted_armored(ciphertext.as_str().to_owned());
                ProviderVaultName::named(crypto.decrypt_value(&armored)?.as_str())
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        EventId, GenesisImportPayload, GenesisImportRequest, IdentityControlState, IdentityEvent,
        IdentityEventSigning, IdentityGenesisRequest, IdentityMemberKeys, IdentityNaming,
        IdentityVaultRegistration, IsoTimestamp, MemberLabel, OpaqueCiphertext, OpenedVaultDek,
        SigningIdentity, VaultEvent, VaultEventBody, VaultEventSchemaVersion, VaultKeys,
        VaultOperation,
    };

    /// An identity named "Personal" whose founder registered one vault that
    /// its own log names "Family".
    struct NamedIdentity {
        app_key: AppKey,
        identity_id: IdentityId,
        store_id: StoreId,
        identity_logs: Vec<ProviderIdentityLogEvents>,
        vault_events: Vec<LocalEventWrite>,
        keys: VaultKeys,
    }

    impl NamedIdentity {
        fn new() -> anyhow::Result<Self> {
            let app_key = AppKey::generate()?;
            let signer = SigningIdentity::generate()?.0;
            let at = IsoTimestamp::parse("2026-10-27T17:28:00Z")?;
            let identity_id = IdentityId::generate()?;
            let store_id = StoreId::generate()?;
            let keys = VaultKeys::generate()?;
            let epoch = EventId::from_sha256_hex(
                nook_auth2::Sha256Hex::from_trusted("1".repeat(64)).as_str(),
            )?;
            let signing = IdentityEventSigning {
                signing_key: signer.signing_key(),
                created_at: &at,
            };
            let mut log = IdentityControlLog::new(identity_id.clone())
                .insert(IdentityEvent::genesis(IdentityGenesisRequest {
                    identity_id: &identity_id,
                    founder: IdentityMemberKeys {
                        app_id: app_key.app_id().clone(),
                        encryption_public_key: app_key.public_key(),
                        signing_public_key: signer.public_key(),
                        label: MemberLabel::from_trusted(String::new()),
                    },
                    signing: IdentityEventSigning {
                        signing_key: signer.signing_key(),
                        created_at: &at,
                    },
                })?)?
                .log;
            let state = IdentityControlState::project(&log)?;
            let operations = vec![
                state.vault_registration_operation(IdentityVaultRegistration {
                    dek: OpenedVaultDek {
                        store_id: &store_id,
                        key_epoch: &epoch,
                        keys: &keys,
                    },
                })?,
                state.naming_operation(&IdentityNaming {
                    name: "Personal",
                    joining: None,
                })?,
            ];
            log = log
                .clone()
                .insert(log.build_append(operations, &signing)?)?
                .log;

            let genesis = VaultEvent::build_genesis_import_event(GenesisImportRequest {
                store_id: &store_id,
                actor_id: &signer.actor_id()?,
                key_epoch: &epoch,
                payload: GenesisImportPayload {
                    source_content_hash: nook_auth2::Sha256Hex::from_trusted("0".repeat(64)),
                    secrets: vec![],
                },
                created_at: &at,
                signing_key: signer.signing_key(),
            })?;
            let sealed_name = VaultCrypto::new(&keys.secrets_key)?.encrypt_value("Family")?;
            let named = VaultEvent::sign(
                VaultEventBody {
                    schema_version: VaultEventSchemaVersion::CURRENT,
                    store_id: store_id.clone(),
                    actor_id: signer.actor_id()?,
                    actor_signing_public_key: signer.public_key(),
                    parents: vec![genesis.id()?],
                    created_at: at.clone(),
                    key_epoch: epoch.clone(),
                    operations: vec![VaultOperation::VaultNamed {
                        name: OpaqueCiphertext::from_trusted(sealed_name.as_str().to_owned()),
                    }],
                },
                signer.signing_key(),
            )?;
            let vault_events = [genesis, named]
                .iter()
                .map(|event| {
                    Ok(LocalEventWrite {
                        event_id: event.id()?,
                        bytes: VaultEvent::serialize_event_storage_yaml(event)?,
                    })
                })
                .collect::<anyhow::Result<Vec<_>>>()?;
            Ok(Self {
                app_key,
                store_id,
                identity_id: identity_id.clone(),
                identity_logs: vec![ProviderIdentityLogEvents {
                    identity_id,
                    events: log
                        .storage_bytes()?
                        .into_iter()
                        .map(|(_, bytes)| bytes)
                        .collect(),
                }],
                vault_events,
                keys,
            })
        }

        fn identity_id(&self) -> IdentityId {
            self.identity_id.clone()
        }

        fn checked_vaults(&self) -> Vec<CheckedVaultEvents> {
            vec![CheckedVaultEvents {
                store_id: self.store_id.clone(),
                filed_under: self.identity_id(),
                events: self
                    .vault_events
                    .iter()
                    .map(|event| LocalEventWrite {
                        event_id: event.event_id.clone(),
                        bytes: event.bytes.clone(),
                    })
                    .collect(),
            }]
        }

        fn check<'a>(&self, app_key: &'a AppKey) -> PasskeyAccessCheck<'a> {
            PasskeyAccessCheck {
                app_key,
                fingerprint: "passkey-a1b2".to_owned(),
                identity_logs: self.identity_logs.clone(),
                vaults: self.checked_vaults(),
            }
        }
    }

    #[test]
    fn standalone_access_check_with_a_member_passkey_withholds_the_roster() -> anyhow::Result<()> {
        let named = NamedIdentity::new()?;
        let report = named.check(&named.app_key).report()?;
        let [identity] = report.identities.as_slice() else {
            anyhow::bail!("the source lists one identity");
        };
        assert_eq!(identity.outcome, IdentityCheckOutcome::Opens);
        assert_eq!(identity.devices, ProviderKeyringDevices::Locked);
        Ok(())
    }

    #[test]
    fn the_member_passkey_opens_its_identity_and_every_vault_it_keeps() -> anyhow::Result<()> {
        let named = NamedIdentity::new()?;
        let identity_id = named.identity_id();
        let report = named.check(&named.app_key).keyring_report()?;

        assert_eq!(report.opened_keyring(), Some(&identity_id));
        let founder = crate::ProviderKeyringDevice {
            app_id: named.app_key.app_id().clone(),
            label: MemberLabel::from_trusted(String::new()),
        };
        assert_eq!(
            report.credential,
            CheckedCredential {
                fingerprint: "passkey-a1b2".to_owned()
            }
        );
        assert_eq!(
            report.identities,
            [IdentityCheck {
                words: IdentityWords::of(&identity_id),
                identity_id: identity_id.clone(),
                name: ProviderVaultName::named("Personal"),
                outcome: IdentityCheckOutcome::Opens,
                devices: ProviderKeyringDevices::Listed {
                    devices: vec![founder.clone()],
                    creator: founder.clone(),
                    creator_device: crate::CreatorDevice::Unavailable,
                    registrations: vec![crate::ProviderVaultRegistration {
                        store_id: named.store_id.clone(),
                        site: crate::ProviderSiteHint::Unrecorded,
                        registered_at: crate::ProviderVaultTime::Reported {
                            at: crate::ProviderInstant::parse_rfc3339("2026-10-27T17:28:00Z")?,
                        },
                        registrar: crate::ProviderVaultRegistrar::Member { member: founder },
                        registrar_device: crate::CreatorDevice::Unavailable,
                    }],
                },
                vaults: vec![VaultCheck {
                    short_id: ProviderVaultSummary::short_id(&named.store_id),
                    store_id: named.store_id.clone(),
                    outcome: VaultCheckOutcome::Opens {
                        name: ProviderVaultName::named("Family"),
                    },
                }],
            }]
        );
        Ok(())
    }

    #[test]
    fn another_passkey_opens_no_identity_and_no_vault() -> anyhow::Result<()> {
        let named = NamedIdentity::new()?;
        let report = named.check(&AppKey::generate()?).keyring_report()?;
        assert!(report.opened_keyring().is_none());

        let [identity] = report.identities.as_slice() else {
            anyhow::bail!("the source lists one identity");
        };
        assert_eq!(identity.outcome, IdentityCheckOutcome::DoesNotOpen);
        assert_eq!(identity.devices, ProviderKeyringDevices::Locked);
        assert_eq!(identity.name, ProviderVaultName::Unknown);
        assert!(
            identity
                .vaults
                .iter()
                .all(|vault| vault.outcome == VaultCheckOutcome::DoesNotOpen)
        );
        Ok(())
    }

    fn granted(named: &NamedIdentity, events: Vec<LocalEventWrite>) -> GrantedVaultEvents {
        GrantedVaultEvents {
            store_id: named.store_id.clone(),
            events,
        }
    }

    #[test]
    fn a_granted_vault_reads_the_name_its_own_log_carries() -> anyhow::Result<()> {
        let named = NamedIdentity::new()?;
        let events = named.checked_vaults().remove(0).events;

        let name = granted(&named, events).name(&named.keys.secrets_key)?;

        assert_eq!(name, ProviderVaultName::named("Family"));
        Ok(())
    }

    #[test]
    fn another_vault_key_cannot_read_the_name() -> anyhow::Result<()> {
        let named = NamedIdentity::new()?;
        let events = named.checked_vaults().remove(0).events;
        let other = VaultKeys::generate()?;

        assert!(granted(&named, events).name(&other.secrets_key).is_err());
        Ok(())
    }

    #[test]
    fn a_vault_its_log_never_named_has_no_name() -> anyhow::Result<()> {
        let named = NamedIdentity::new()?;
        let mut events = named.checked_vaults().remove(0).events;
        events.truncate(1);

        let name = granted(&named, events).name(&named.keys.secrets_key)?;

        assert_eq!(name, ProviderVaultName::Unknown);
        Ok(())
    }
}
