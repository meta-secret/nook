//! Which vaults a passkey opens, proven by decryption.
//!
//! A check uses the legacy derived app key and any local app keys the assertion unwraps. A key
//! opens a vault when the keyring log it is a member of wraps the vault's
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
use std::iter::once;
use tsify::Tsify;

use crate::errors::VaultResult;
use crate::provider_keyring_details::{MemberAccess, OpeningMember, VerifiedKeyring};
use crate::{
    AppKey, EventGraph, KeyringControlLog, KeyringId, KeyringPublicName, KeyringVaultDekLookup,
    KeyringWords, LocalEventStore, LocalEventWrite, ProjectedVaultName, ProviderKeyringDevices,
    ProviderKeyringLogEvents, ProviderVaultName, ProviderVaultSummary, StoreId, SymmetricKey,
    VaultCrypto, VaultMetaGraphProjection, VaultMetaState, VaultProjection, VaultRecordView,
};
use nook_auth2::ProviderDisplayName;

/// One vault a check covers, with the keyring whose folder files it and
/// the events its own log holds.
pub struct CheckedVaultEvents {
    pub store_id: StoreId,
    pub filed_under: KeyringId,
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

/// Whether a check opened a keyring. A passkey belongs to a keyring, so
/// it opens every vault the keyring keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum KeyringCheckOutcome {
    /// The checked passkey's key is a member of the keyring.
    Opens,
    /// The keyring does not open, but some of its vaults do: a vault that
    /// enrolled the key on its own.
    VaultsOnly,
    DoesNotOpen,
}

/// One keyring of the source, its result, and its vaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct KeyringCheck {
    #[tsify(type = "string")]
    pub keyring_id: KeyringId,
    pub words: KeyringWords,
    /// The keyring's name, once the checked passkey opened it.
    pub name: ProviderVaultName,
    pub outcome: KeyringCheckOutcome,
    /// A roster is returned only for the keyring the checked key opened.
    pub devices: ProviderKeyringDevices,
    pub vaults: Vec<VaultCheck>,
}

/// The checked passkey, told apart by a non-secret fingerprint of its
/// credential id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct CheckedCredential {
    #[tsify(type = "string")]
    pub fingerprint: nook_auth2::CredentialLabel,
}

/// What one passkey opens in one source, keyring by keyring.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct CredentialCheckReport {
    pub credential: CheckedCredential,
    pub keyrings: Vec<KeyringCheck>,
}

impl CredentialCheckReport {
    /// The keyring this credential proved it belongs to. A grant on an
    /// individual vault does not open its keyring.
    #[must_use]
    pub fn opened_keyring(&self) -> Option<&KeyringId> {
        self.keyrings
            .iter()
            .find(|keyring| keyring.outcome == KeyringCheckOutcome::Opens)
            .map(|keyring| &keyring.keyring_id)
    }
}

/// One passkey's app keys against a source's keyring logs and
/// vaults.
pub struct PasskeyAccessCheck<'a> {
    pub app_key: &'a AppKey,
    /// A non-secret fingerprint of the passkey's credential id.
    pub fingerprint: nook_auth2::CredentialLabel,
    pub keyring_logs: Vec<ProviderKeyringLogEvents>,
    pub vaults: Vec<CheckedVaultEvents>,
}

/// The keyring the checked app key is a member of, its sealed name, and
/// the vault keys its log wraps to the app key.
struct KeyringGrants {
    members: Vec<CheckedMembership>,
    keys: Vec<CheckedGrant>,
}

struct CheckedMembership {
    keyring_id: KeyringId,
    name: ProviderVaultName,
    devices: ProviderKeyringDevices,
}

struct CheckedGrant {
    store_id: StoreId,
    key: SymmetricKey,
}

struct FiledVaultCheck {
    filed_under: KeyringId,
    vault: VaultCheck,
}

/// Unwrapped installation keys can prove access. Only the passkey itself
/// can identify a keyring whose roster the picker may display.
enum CheckPurpose<'a> {
    AccessOnly(&'a [AppKey]),
    KeyringPicker,
}

struct AssertionKeys<'a> {
    derived: &'a AppKey,
    purpose: CheckPurpose<'a>,
}

impl<'a> AssertionKeys<'a> {
    fn candidates(&self) -> impl Iterator<Item = &'a AppKey> {
        let local = match self.purpose {
            CheckPurpose::AccessOnly(keys) => keys,
            CheckPurpose::KeyringPicker => &[],
        };
        local.iter().chain(once(self.derived))
    }

    fn opening_member<'v>(&'v self, verified: &'v VerifiedKeyring<'_>) -> MemberAccess<'v> {
        for candidate in self.candidates() {
            if let MemberAccess::Granted(member) = verified.access(candidate) {
                return MemberAccess::Granted(member);
            }
        }
        MemberAccess::Denied
    }

    fn grants(&self, logs: &[ProviderKeyringLogEvents]) -> VaultResult<KeyringGrants> {
        let mut members = Vec::new();
        let mut keys = Vec::new();
        for listed in logs {
            if listed.events.is_empty() {
                continue;
            }
            let log = KeyringControlLog::new(listed.keyring_id.clone())
                .union_storage_bytes(&listed.events)
                .map_err(|rejection| rejection.cause)?;
            let verified = VerifiedKeyring::read(&log)?;
            let MemberAccess::Granted(member) = self.opening_member(&verified) else {
                continue;
            };
            let name = member.display_name()?;
            keys.extend(member.vault_grants()?);
            members.push(CheckedMembership {
                keyring_id: listed.keyring_id.clone(),
                name,
                devices: match self.purpose {
                    CheckPurpose::AccessOnly(_) => ProviderKeyringDevices::Locked,
                    CheckPurpose::KeyringPicker => member.try_into()?,
                },
            });
            if let CheckPurpose::KeyringPicker = self.purpose {
                break;
            }
        }
        Ok(KeyringGrants { members, keys })
    }
}

impl OpeningMember<'_> {
    fn display_name(&self) -> VaultResult<ProviderVaultName> {
        let state = self.state();
        if let KeyringPublicName::Published(name) = &state.public_name {
            return Ok(ProviderDisplayName::from(name).into());
        }
        Ok(match state.sealed_name_for(self.app_key().app_id()) {
            Some(sealed) => self.app_key().open_keyring_name(sealed)?.into(),
            None => ProviderVaultName::Unknown,
        })
    }

    fn vault_grants(&self) -> VaultResult<Vec<CheckedGrant>> {
        let mut keys = Vec::new();
        let app_key = self.app_key();
        for vault in &self.state().vaults {
            if let KeyringVaultDekLookup::Granted(dek) = vault.current_dek_for(app_key.app_id()) {
                keys.push(CheckedGrant {
                    store_id: vault.store_id.clone(),
                    key: app_key.decrypt_envelope(&dek.secrets_key_ciphertext)?,
                });
            }
        }
        Ok(keys)
    }
}

impl PasskeyAccessCheck<'_> {
    /// Report access without opening creator evidence or exposing a roster.
    pub fn report(self) -> VaultResult<CredentialCheckReport> {
        self.report_with_local_keys(&[])
    }

    /// Include only installation keys unwrapped by the same assertion.
    /// These keys can prove access, never add a keyring or expose its roster.
    pub fn report_with_local_keys(
        self,
        local_keys: &[AppKey],
    ) -> VaultResult<CredentialCheckReport> {
        self.report_for(CheckPurpose::AccessOnly(local_keys))
    }

    /// The recovery picker can also display the opening member's keyring.
    pub fn keyring_report(self) -> VaultResult<CredentialCheckReport> {
        self.report_for(CheckPurpose::KeyringPicker)
    }

    fn report_for(self, purpose: CheckPurpose<'_>) -> VaultResult<CredentialCheckReport> {
        let assertion = AssertionKeys {
            derived: self.app_key,
            purpose,
        };
        let grants = assertion.grants(&self.keyring_logs)?;
        let mut checked = Vec::with_capacity(self.vaults.len());
        for vault in self.vaults {
            let source = CheckedVaultSource::load(&vault.store_id, vault.events)?;
            let outcome = match grants
                .keys
                .iter()
                .find(|grant| grant.store_id == vault.store_id)
            {
                Some(grant) => VaultCheckOutcome::Opens {
                    name: source.name(&grant.key)?,
                },
                None => source.check_enrollment(&assertion)?,
            };
            checked.push(FiledVaultCheck {
                filed_under: vault.filed_under,
                vault: VaultCheck {
                    short_id: ProviderVaultSummary::short_id(&vault.store_id),
                    store_id: vault.store_id,
                    outcome,
                },
            });
        }
        Ok(CredentialCheckReport {
            credential: CheckedCredential {
                fingerprint: self.fingerprint,
            },
            keyrings: KeyringCheck::group(KeyringGrouping {
                listed: &self.keyring_logs,
                vaults: checked,
                members: &grants.members,
            }),
        })
    }
}

/// The checked vaults with the keyrings filing them, and the keyring the
/// key is a member of.
struct KeyringGrouping<'a> {
    listed: &'a [ProviderKeyringLogEvents],
    vaults: Vec<FiledVaultCheck>,
    members: &'a [CheckedMembership],
}

impl KeyringCheck {
    /// One entry per keyring, in the order the source lists them, each with
    /// its own vaults.
    fn group(grouping: KeyringGrouping<'_>) -> Vec<Self> {
        let KeyringGrouping {
            listed,
            vaults,
            members,
        } = grouping;
        let mut keyrings: Vec<Self> = Vec::new();
        let order = listed
            .iter()
            .map(|log| &log.keyring_id)
            .chain(vaults.iter().map(|checked| &checked.filed_under));
        for keyring_id in order {
            if keyrings.iter().any(|seen| &seen.keyring_id == keyring_id) {
                continue;
            }
            let own = vaults
                .iter()
                .filter(|checked| &checked.filed_under == keyring_id)
                .map(|checked| checked.vault.clone())
                .collect::<Vec<_>>();
            keyrings.push(
                CheckedKeyringVaults {
                    keyring_id,
                    vaults: own,
                }
                .check(members),
            );
        }
        keyrings
    }
}

struct CheckedKeyringVaults<'a> {
    keyring_id: &'a KeyringId,
    vaults: Vec<VaultCheck>,
}

impl CheckedKeyringVaults<'_> {
    fn check(self, members: &[CheckedMembership]) -> KeyringCheck {
        let Self { keyring_id, vaults } = self;
        let words = KeyringWords::of(keyring_id);
        match members
            .iter()
            .find(|member| &member.keyring_id == keyring_id)
        {
            Some(CheckedMembership { name, devices, .. }) => KeyringCheck {
                words,
                keyring_id: keyring_id.clone(),
                name: name.clone(),
                devices: devices.clone(),
                outcome: KeyringCheckOutcome::Opens,
                vaults,
            },
            None => KeyringCheck {
                words,
                keyring_id: keyring_id.clone(),
                name: ProviderVaultName::Unknown,
                devices: ProviderKeyringDevices::Locked,
                outcome: match vaults
                    .iter()
                    .find(|vault| matches!(vault.outcome, VaultCheckOutcome::Opens { .. }))
                {
                    Some(_) => KeyringCheckOutcome::VaultsOnly,
                    None => KeyringCheckOutcome::DoesNotOpen,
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

    /// A direct enrollment can open a vault without opening its keyring.
    fn check_enrollment(&self, assertion: &AssertionKeys<'_>) -> VaultResult<VaultCheckOutcome> {
        let mut meta = VaultMetaState::default();
        VaultMetaGraphProjection::new(&self.graph).materialize(&mut meta)?;
        let Some(app_key) = assertion
            .candidates()
            .find(|key| meta.enrolled_devices.contains_key(key.app_id()))
        else {
            return Ok(VaultCheckOutcome::DoesNotOpen);
        };
        let records = meta.to_stored_records();
        let key = VaultRecordView::new(&records).secrets_key(app_key)?;
        Ok(VaultCheckOutcome::Opens {
            name: self.name(&key)?,
        })
    }

    /// The vault's name, decrypted with its secrets key.
    pub(crate) fn name(&self, secrets_key: &SymmetricKey) -> VaultResult<ProviderVaultName> {
        let crypto = VaultCrypto::new(secrets_key)?;
        Ok(match &self.projection.vault_name {
            ProjectedVaultName::Unnamed => ProviderVaultName::Unknown,
            ProjectedVaultName::Named(ciphertext) => crypto.decrypt_vault_name(ciphertext)?.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DeviceIdentityProtection, EventId, GenesisImportPayload, GenesisImportRequest,
        IsoTimestamp, KeyringControlState, KeyringEvent, KeyringEventSigning,
        KeyringGenesisRequest, KeyringMemberKeys, KeyringNaming, KeyringVaultRegistration,
        LocalKeyStore, LocalKeyStoreEntry, MemberLabel, OpaqueCiphertext, OpenedVaultDek,
        PasskeyProtectionInput, PasskeyRecoveryInput, SigningIdentity, VaultEvent, VaultEventBody,
        VaultEventSchemaVersion, VaultKeys, VaultOperation, WebAuthnCredentialId, WebAuthnPrfInput,
        WebAuthnPrfOutput, WebAuthnUserHandle,
    };

    /// A keyring named "Personal" whose founder registered one vault that
    /// its own log names "Family".
    struct NamedKeyring {
        app_key: AppKey,
        keyring_id: KeyringId,
        store_id: StoreId,
        keyring_logs: Vec<ProviderKeyringLogEvents>,
        vault_events: Vec<LocalEventWrite>,
        keys: VaultKeys,
    }

    impl NamedKeyring {
        fn new() -> anyhow::Result<Self> {
            Self::with_key(AppKey::generate()?)
        }

        fn with_key(app_key: AppKey) -> anyhow::Result<Self> {
            let signer = SigningIdentity::generate()?.0;
            let at = IsoTimestamp::parse("2026-10-27T17:28:00Z")?;
            let keyring_id = KeyringId::generate()?;
            let store_id = StoreId::generate()?;
            let keys = VaultKeys::generate()?;
            let epoch = EventId::from_sha256_hex(
                nook_auth2::Sha256Hex::from_trusted("1".repeat(64)).as_str(),
            )?;
            let signing = KeyringEventSigning {
                signing_key: signer.signing_key(),
                created_at: &at,
            };
            let mut log = KeyringControlLog::new(keyring_id.clone())
                .insert(KeyringEvent::genesis(KeyringGenesisRequest {
                    keyring_id: &keyring_id,
                    founder: KeyringMemberKeys {
                        app_id: app_key.app_id().clone(),
                        encryption_public_key: app_key.public_key(),
                        signing_public_key: signer.public_key(),
                        label: MemberLabel::from_trusted(String::new()),
                    },
                    signing: KeyringEventSigning {
                        signing_key: signer.signing_key(),
                        created_at: &at,
                    },
                })?)?
                .log;
            let state = KeyringControlState::project(&log)?;
            let operations = vec![
                state.vault_registration_operation(KeyringVaultRegistration {
                    dek: OpenedVaultDek {
                        store_id: &store_id,
                        key_epoch: &epoch,
                        keys: &keys,
                    },
                })?,
                state.naming_operation(&KeyringNaming {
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
                keyring_id: keyring_id.clone(),
                keyring_logs: vec![ProviderKeyringLogEvents {
                    keyring_id,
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

        fn keyring_id(&self) -> KeyringId {
            self.keyring_id.clone()
        }

        fn local_entry(
            &self,
            input: &PasskeyRecoveryInput<'_>,
        ) -> anyhow::Result<LocalKeyStoreEntry> {
            let wrapped = DeviceIdentityProtection::new(&self.app_key.secret_string())
                .with_passkey(&PasskeyProtectionInput {
                    credential_id: input.credential_id,
                    user_handle: input.user_handle,
                    prf_input: &WebAuthnPrfInput::deterministic(),
                    prf_output: input.prf_output,
                })?;
            Ok(self.app_key.prepare_local_protection(wrapped)?.seal(
                nook_auth2::KeyringSigningSeed {
                    app_id: self.app_key.app_id(),
                    keyring_id: self.keyring_id(),
                    seed: &nook_auth2::SigningSeedHex::try_from("11".repeat(32))?,
                },
            )?)
        }

        fn checked_vaults(&self) -> Vec<CheckedVaultEvents> {
            vec![CheckedVaultEvents {
                store_id: self.store_id.clone(),
                filed_under: self.keyring_id(),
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
                fingerprint: "passkey-a1b2".into(),
                keyring_logs: self.keyring_logs.clone(),
                vaults: self.checked_vaults(),
            }
        }
    }

    #[test]
    fn one_assertion_proves_each_local_membership_and_the_legacy_key() -> anyhow::Result<()> {
        let input = PasskeyRecoveryInput {
            credential_id: &WebAuthnCredentialId::try_from(vec![7; 48])?,
            user_handle: &WebAuthnUserHandle::try_from(vec![8; 32])?,
            prf_output: &WebAuthnPrfOutput::try_from(vec![10; 32])?,
        };
        let first = NamedKeyring::new()?;
        let second = NamedKeyring::new()?;
        let legacy = NamedKeyring::with_key(AppKey::from_secret_str(
            &input.user_handle.derive_identity(input.prf_output)?,
        )?)?;
        let store = LocalKeyStore::from_entries(vec![
            first.local_entry(&input)?,
            second.local_entry(&input)?,
        ])?;
        let inventory = || {
            let mut check = first.check(&legacy.app_key);
            for named in [&second, &legacy] {
                check.keyring_logs.extend(named.keyring_logs.clone());
                check.vaults.extend(named.checked_vaults());
            }
            check
        };
        let report = inventory().report_with_local_keys(&input.local_access_keys(&store)?)?;
        assert_eq!(report.keyrings.len(), 3);
        for keyring in report.keyrings {
            assert_eq!(keyring.outcome, KeyringCheckOutcome::Opens);
            assert_eq!(keyring.devices, ProviderKeyringDevices::Locked);
            let [vault] = keyring.vaults.as_slice() else {
                anyhow::bail!("one vault per keyring");
            };
            assert!(matches!(vault.outcome, VaultCheckOutcome::Opens { .. }));
        }

        // Losing the wrappers leaves only the legacy identity recoverable.
        let lost = input.local_access_keys(&LocalKeyStore::empty())?;
        assert!(lost.is_empty());
        let reset = inventory().report_with_local_keys(&lost)?;
        assert_eq!(reset.keyrings.len(), 3);
        assert_eq!(reset.opened_keyring(), Some(&legacy.keyring_id));
        for local in [&first, &second] {
            let Some(row) = reset
                .keyrings
                .iter()
                .find(|row| row.keyring_id == local.keyring_id)
            else {
                anyhow::bail!("the provider must still list both protected keyrings");
            };
            assert_eq!(row.outcome, KeyringCheckOutcome::DoesNotOpen);
            assert_eq!(row.name, ProviderVaultName::Unknown);
            assert_eq!(row.devices, ProviderKeyringDevices::Locked);
            let [vault] = row.vaults.as_slice() else {
                anyhow::bail!("one vault per keyring");
            };
            assert_eq!(vault.store_id, local.store_id);
            assert_eq!(vault.outcome, VaultCheckOutcome::DoesNotOpen);
        }
        Ok(())
    }

    #[test]
    fn local_access_requires_matching_credential_handle_and_prf() -> anyhow::Result<()> {
        let input = PasskeyRecoveryInput {
            credential_id: &WebAuthnCredentialId::try_from(vec![7; 48])?,
            user_handle: &WebAuthnUserHandle::try_from(vec![8; 32])?,
            prf_output: &WebAuthnPrfOutput::try_from(vec![10; 32])?,
        };
        let named = NamedKeyring::new()?;
        let store = LocalKeyStore::from_entries(vec![named.local_entry(&input)?])?;
        let other_credential = PasskeyRecoveryInput {
            credential_id: &WebAuthnCredentialId::try_from(vec![9; 48])?,
            ..input
        };
        let other_handle = PasskeyRecoveryInput {
            user_handle: &WebAuthnUserHandle::try_from(vec![9; 32])?,
            ..input
        };
        let wrong_prf = PasskeyRecoveryInput {
            prf_output: &WebAuthnPrfOutput::try_from(vec![11; 32])?,
            ..input
        };
        assert!(other_credential.local_access_keys(&store)?.is_empty());
        assert!(other_handle.local_access_keys(&store)?.is_empty());
        assert!(wrong_prf.local_access_keys(&store).is_err());
        Ok(())
    }

    #[test]
    fn the_member_passkey_opens_its_keyring_and_every_vault_it_keeps() -> anyhow::Result<()> {
        let named = NamedKeyring::new()?;
        let keyring_id = named.keyring_id();
        let standalone = named.check(&named.app_key).report()?;
        assert_eq!(standalone.opened_keyring(), Some(&keyring_id));
        assert!(matches!(
            standalone.keyrings.as_slice(),
            [KeyringCheck {
                devices: ProviderKeyringDevices::Locked,
                ..
            }]
        ));
        let report = named.check(&named.app_key).keyring_report()?;

        assert_eq!(report.opened_keyring(), Some(&keyring_id));
        let founder = crate::ProviderKeyringDevice {
            app_id: named.app_key.app_id().clone(),
            label: MemberLabel::from_trusted(String::new()),
        };
        assert_eq!(
            report.credential,
            CheckedCredential {
                fingerprint: "passkey-a1b2".into()
            }
        );
        assert_eq!(
            report.keyrings,
            [KeyringCheck {
                words: KeyringWords::of(&keyring_id),
                keyring_id: keyring_id.clone(),
                name: ProviderVaultName::from("Personal"),
                outcome: KeyringCheckOutcome::Opens,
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
                        name: ProviderVaultName::from("Family"),
                    },
                }],
            }]
        );
        Ok(())
    }

    #[test]
    fn another_passkey_opens_no_keyring_and_no_vault() -> anyhow::Result<()> {
        let named = NamedKeyring::new()?;
        let report = named.check(&AppKey::generate()?).keyring_report()?;
        assert!(report.opened_keyring().is_none());

        let [keyring] = report.keyrings.as_slice() else {
            anyhow::bail!("the source lists one keyring");
        };
        assert_eq!(keyring.outcome, KeyringCheckOutcome::DoesNotOpen);
        assert_eq!(keyring.devices, ProviderKeyringDevices::Locked);
        assert_eq!(keyring.name, ProviderVaultName::Unknown);
        assert!(
            keyring
                .vaults
                .iter()
                .all(|vault| vault.outcome == VaultCheckOutcome::DoesNotOpen)
        );
        Ok(())
    }

    fn granted(named: &NamedKeyring, events: Vec<LocalEventWrite>) -> GrantedVaultEvents {
        GrantedVaultEvents {
            store_id: named.store_id.clone(),
            events,
        }
    }

    #[test]
    fn a_granted_vault_reads_the_name_its_own_log_carries() -> anyhow::Result<()> {
        let named = NamedKeyring::new()?;
        let events = named.checked_vaults().remove(0).events;

        let name = granted(&named, events).name(&named.keys.secrets_key)?;

        assert_eq!(name, ProviderVaultName::from("Family"));
        Ok(())
    }

    #[test]
    fn another_vault_key_cannot_read_the_name() -> anyhow::Result<()> {
        let named = NamedKeyring::new()?;
        let events = named.checked_vaults().remove(0).events;
        let other = VaultKeys::generate()?;

        assert!(granted(&named, events).name(&other.secrets_key).is_err());
        Ok(())
    }

    #[test]
    fn a_vault_its_log_never_named_has_no_name() -> anyhow::Result<()> {
        let named = NamedKeyring::new()?;
        let mut events = named.checked_vaults().remove(0).events;
        events.truncate(1);

        let name = granted(&named, events).name(&named.keys.secrets_key)?;

        assert_eq!(name, ProviderVaultName::Unknown);
        Ok(())
    }
}
