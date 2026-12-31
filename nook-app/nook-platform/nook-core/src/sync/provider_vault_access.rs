//! Whether this device can open a vault a provider holds, decided without
//! decrypting it, and what the user may do with it.
//!
//! A provider's Nook root can hold vaults of several keyrings. The keyring
//! in use syncs its own vaults. Any other vault opens only with keys this
//! browser already holds under another keyring, or with a key a member
//! granted this device. A vault nothing here can open is shown as such: a
//! device that can open it must grant this one access.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::errors::VaultResult;
use crate::{
    KeyringDirectory, KeyringSelection, KeyringVaultAppGrant, KeyringVaultAppGrantKind,
    ListingAppKey, ListingKeyring, ListingLocalKeyring, LocalEventStore, LocalEventWrite,
    LocalKeyStore, LocalKeyringLog, StoreId, VaultMetaGraphProjection, VaultMetaState,
};
use nook_auth2::LocalKeyringState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tsify::Tsify;

/// A vault another keyring on this browser holds keys for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserKeyringVault {
    pub store_id: StoreId,
    /// The label of the keyring that holds it.
    pub keyring_label: String,
}

/// The keyrings on this browser and the app keys it holds for them.
pub struct BrowserVaultKeys<'a> {
    pub directory: &'a KeyringDirectory,
    pub key_store: &'a LocalKeyStore,
}

impl BrowserVaultKeys<'_> {
    /// Vaults the keyring in use holds. No keyring in use holds none.
    #[must_use]
    pub fn keyring_vaults(&self) -> Vec<StoreId> {
        let KeyringSelection::Selected(selected) = self.directory.selection() else {
            return Vec::new();
        };
        self.directory
            .keyrings()
            .iter()
            .filter(|keyring| &keyring.keyring_id == selected)
            .flat_map(|keyring| keyring.vault_deks.iter())
            .map(|dek| dek.store_id.clone())
            .collect()
    }

    /// The keyring in use and this browser's app key under it, which a
    /// listing relates every keyring's log and every vault to: whether it
    /// holds the keyring, asked to join it, or asked for a vault's access.
    /// `local_log` is the keyring in use's own control log here; with it,
    /// or with vaults, the key can no longer take another keyring's id.
    #[must_use]
    pub fn listing_keyring(&self, local_log: LocalKeyringLog) -> ListingKeyring {
        let KeyringSelection::Selected(selected) = self.directory.selection() else {
            return ListingKeyring::NoKeyringInUse;
        };
        let Some(entry) = self
            .key_store
            .entries()
            .iter()
            .find(|entry| entry.keyring_id() == selected)
        else {
            return ListingKeyring::NoKeyringInUse;
        };
        let local = match self
            .directory
            .keyrings()
            .iter()
            .find(|keyring| &keyring.keyring_id == selected)
            .map(|keyring| keyring.local_state(local_log))
        {
            Some(LocalKeyringState::Provisional(_)) => ListingLocalKeyring::Fresh,
            Some(LocalKeyringState::Established(_)) | None => ListingLocalKeyring::InUse,
        };
        ListingKeyring::InUse(ListingAppKey {
            app_id: entry.app_id().clone(),
            keyring_id: selected.clone(),
            local,
        })
    }

    /// Vaults another keyring on this browser holds, where that keyring's
    /// app key here was granted the vault's keys.
    #[must_use]
    pub fn other_keyring_vaults(&self) -> Vec<BrowserKeyringVault> {
        let selected = match self.directory.selection() {
            KeyringSelection::Selected(selected) => Some(selected),
            KeyringSelection::Empty => None,
        };
        let mut held = Vec::new();
        for entry in self.key_store.entries() {
            if Some(entry.keyring_id()) == selected {
                continue;
            }
            let Some(keyring) = self
                .directory
                .keyrings()
                .iter()
                .find(|keyring| &keyring.keyring_id == entry.keyring_id())
            else {
                continue;
            };
            for dek in &keyring.vault_deks {
                let grant = KeyringVaultAppGrant {
                    keyring,
                    store_id: &dek.store_id,
                    app_id: entry.app_id(),
                }
                .classify();
                if grant == KeyringVaultAppGrantKind::Granted
                    && !held
                        .iter()
                        .any(|vault: &BrowserKeyringVault| vault.store_id == dek.store_id)
                {
                    held.push(BrowserKeyringVault {
                        store_id: dek.store_id.clone(),
                        keyring_label: keyring.label.clone(),
                    });
                }
            }
        }
        held
    }
}

/// A listed vault's events, read from the provider without its keys.
pub struct ProviderVaultEvents<'a> {
    pub store_id: &'a StoreId,
    pub events: Vec<LocalEventWrite>,
}

/// Where this device stands with a vault it holds no keyring keys for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderVaultStanding {
    /// This device never asked for access.
    Stranger,
    /// This device asked for access; no member has granted it yet.
    Requested,
    /// A member granted this device access with its app key.
    Granted,
}

/// What a vault's events tell without its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProviderVaultInspection {
    pub standing: ProviderVaultStanding,
}

impl ProviderVaultEvents<'_> {
    /// Read whether this device's app key asked for or was granted access.
    /// Membership is readable without the vault keys.
    pub fn inspect(self, this_browser: &ListingKeyring) -> VaultResult<ProviderVaultInspection> {
        let store = self
            .events
            .into_iter()
            .fold(LocalEventStore::new(), LocalEventStore::put_event);
        let graph = store.load_graph(self.store_id.as_str())?;
        let mut meta = VaultMetaState::default();
        VaultMetaGraphProjection::new(&graph).materialize(&mut meta)?;
        let standing = match this_browser {
            ListingKeyring::InUse(key) if meta.enrolled_devices.contains_key(&key.app_id) => {
                ProviderVaultStanding::Granted
            }
            ListingKeyring::InUse(key) if meta.joins.contains_key(&key.app_id) => {
                ProviderVaultStanding::Requested
            }
            ListingKeyring::InUse(_) | ListingKeyring::NoKeyringInUse => {
                ProviderVaultStanding::Stranger
            }
        };
        Ok(ProviderVaultInspection { standing })
    }
}

/// Only a listing that checked an app key can report requests or grants.
#[derive(Clone, Debug)]
pub enum InspectedVaults {
    NoKeyringInUse,
    Checked(BTreeMap<StoreId, ProviderVaultStanding>),
}

/// A missing inspection cannot establish that this device is a stranger.
#[derive(Debug, thiserror::Error)]
#[error("A listed vault has no access inspection")]
pub struct MissingVaultInspection;

/// What this device holds that opens a listed vault.
#[derive(Clone, Debug)]
pub struct ProviderVaultKeyholding<'a> {
    /// Vaults the keyring in use holds.
    pub keyring_vaults: &'a [StoreId],
    /// Vaults other keyrings on this browser hold.
    pub browser_vaults: &'a [BrowserKeyringVault],
    /// One standing per unheld vault when an app key was checked.
    pub inspected: InspectedVaults,
}

impl ProviderVaultKeyholding<'_> {
    /// No keys at all, as before any keyring exists on this browser.
    pub const NONE: ProviderVaultKeyholding<'static> = ProviderVaultKeyholding {
        keyring_vaults: &[],
        browser_vaults: &[],
        inspected: InspectedVaults::NoKeyringInUse,
    };

    /// The way this device can open one listed vault.
    pub fn access(
        &self,
        store_id: &StoreId,
    ) -> Result<ProviderVaultAccess, MissingVaultInspection> {
        if self.keyring_vaults.contains(store_id) {
            return Ok(ProviderVaultAccess::Syncs);
        }
        if let Some(held) = self
            .browser_vaults
            .iter()
            .find(|held| &held.store_id == store_id)
        {
            return Ok(ProviderVaultAccess::OtherKeyringHere {
                keyring_label: held.keyring_label.clone(),
            });
        }
        match &self.inspected {
            InspectedVaults::NoKeyringInUse => Ok(ProviderVaultAccess::Unchecked),
            InspectedVaults::Checked(standings) => match standings.get(store_id) {
                Some(ProviderVaultStanding::Granted) => Ok(ProviderVaultAccess::Granted),
                Some(ProviderVaultStanding::Requested) => Ok(ProviderVaultAccess::Requested),
                Some(ProviderVaultStanding::Stranger) => Ok(ProviderVaultAccess::Locked),
                None => Err(MissingVaultInspection),
            },
        }
    }
}

/// How this device can open a listed vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ProviderVaultAccess {
    /// The keyring in use holds it: it simply syncs.
    Syncs,
    /// Another keyring on this browser holds it; it opens from there.
    #[serde(rename_all = "camelCase")]
    OtherKeyringHere { keyring_label: String },
    /// A member granted this device access: its app key opens it.
    Granted,
    /// No keyring is in use on this browser, so no key was checked; the
    /// user's passkey may still open it.
    Unchecked,
    /// This device asked for access and waits for a member to grant it.
    Requested,
    /// Nothing on this device opens it; a device that can must grant access.
    Locked,
}

impl ProviderVaultAccess {
    /// The order the listing shows vaults in: the ones that sync, then the
    /// ones this device can bring in, then the ones it cannot open.
    pub(crate) fn listing_rank(&self) -> u8 {
        match self {
            Self::Syncs => 0,
            Self::Granted => 1,
            Self::OtherKeyringHere { .. } => 2,
            Self::Unchecked => 3,
            Self::Requested => 4,
            Self::Locked => 5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::slice;

    fn store(token: &str) -> anyhow::Result<StoreId> {
        Ok(StoreId::parse(token)?)
    }

    #[test]
    fn each_vault_opens_by_the_strongest_key_this_device_holds() -> anyhow::Result<()> {
        let own = store("store_ownvault001")?;
        let travel = store("store_travelvault")?;
        let stranger = store("store_strangervlt")?;
        let keyring_vaults = [own.clone()];
        let browser_vaults = [BrowserKeyringVault {
            store_id: travel.clone(),
            keyring_label: "Travel".to_owned(),
        }];
        let granted = store("store_grantedvlt1")?;
        let asked = store("store_askedvault1")?;
        let mut standings = BTreeMap::new();
        standings.insert(granted.clone(), ProviderVaultStanding::Granted);
        standings.insert(asked.clone(), ProviderVaultStanding::Requested);
        standings.insert(stranger.clone(), ProviderVaultStanding::Stranger);
        let keys = ProviderVaultKeyholding {
            keyring_vaults: &keyring_vaults,
            browser_vaults: &browser_vaults,
            inspected: InspectedVaults::Checked(standings),
        };
        assert_eq!(keys.access(&granted)?, ProviderVaultAccess::Granted);
        assert_eq!(keys.access(&asked)?, ProviderVaultAccess::Requested);
        assert_eq!(keys.access(&own)?, ProviderVaultAccess::Syncs);
        assert_eq!(
            keys.access(&travel)?,
            ProviderVaultAccess::OtherKeyringHere {
                keyring_label: "Travel".to_owned()
            }
        );
        assert_eq!(keys.access(&stranger)?, ProviderVaultAccess::Locked);
        assert!(matches!(
            keys.access(&store("store_missingvlt1")?),
            Err(MissingVaultInspection)
        ));
        // Without a keyring in use nothing was checked, so recovery may
        // still open the vault with the user's passkey.
        assert_eq!(
            ProviderVaultKeyholding::NONE.access(&own)?,
            ProviderVaultAccess::Unchecked
        );
        Ok(())
    }

    /// Two keyrings on one browser, each with its own app key and vault.
    struct TwoKeyringBrowser {
        directory: KeyringDirectory,
        key_store: LocalKeyStore,
        travel_keyring: crate::KeyringId,
        personal_vault: StoreId,
        travel_vault: StoreId,
    }

    impl TwoKeyringBrowser {
        fn keyring(
            directory: KeyringDirectory,
            label: &str,
            app_key: &crate::AppKey,
            store_id: &StoreId,
        ) -> anyhow::Result<(KeyringDirectory, crate::KeyringId)> {
            let created = directory
                .create_keyring(crate::KeyringCreation {
                    label,
                    app_key,
                    member_label: crate::MemberLabelState::Unnamed,
                })
                .map_err(|rejected| anyhow::anyhow!("{:?}", rejected.cause))?;
            let directory = created
                .directory
                .open_or_generate_vault_dek(crate::KeyringVaultKeyOpening {
                    app_key,
                    store_id: store_id.clone(),
                })
                .map_err(|rejected| anyhow::anyhow!("{:?}", rejected.cause))?
                .directory;
            Ok((directory, created.keyring_id))
        }

        fn entry(
            keyring_id: crate::KeyringId,
            app_key: &crate::AppKey,
            seed: &str,
        ) -> anyhow::Result<crate::LocalKeyStoreEntry> {
            let setup = crate::DeviceKeyProtectionSetup::generate()?;
            let credential_id = crate::WebAuthnCredentialId::try_from(
                app_key.app_id().as_str().as_bytes().to_vec(),
            )?;
            let output = crate::WebAuthnPrfOutput::try_from(vec![9; 32])?;
            let wrapped = crate::DeviceIdentityProtection::new(&app_key.secret_string())
                .with_passkey(&crate::PasskeyProtectionInput {
                    credential_id: &credential_id,
                    user_handle: setup.user_handle(),
                    prf_input: setup.prf_input(),
                    prf_output: &output,
                })?;
            Ok(app_key
                .prepare_local_protection(wrapped)?
                .seal(nook_auth2::KeyringSigningSeed {
                    keyring_id,
                    seed: &nook_auth2::SigningSeedHex::parse(seed)?,
                })?)
        }

        fn new() -> anyhow::Result<Self> {
            let personal_key = crate::AppKey::generate()?;
            let travel_key = crate::AppKey::generate()?;
            let personal_vault = store("store_personalvlt")?;
            let travel_vault = store("store_travelvault")?;
            let (directory, personal) = Self::keyring(
                KeyringDirectory::empty(),
                "Personal",
                &personal_key,
                &personal_vault,
            )?;
            let (directory, travel) =
                Self::keyring(directory, "Travel", &travel_key, &travel_vault)?;
            let directory = directory
                .select(&personal)
                .map_err(|rejected| anyhow::anyhow!("{:?}", rejected.cause))?;
            let key_store = LocalKeyStore::from_entries(vec![
                Self::entry(personal, &personal_key, &"11".repeat(32))?,
                Self::entry(travel.clone(), &travel_key, &"22".repeat(32))?,
            ])?;
            Ok(Self {
                directory,
                key_store,
                travel_keyring: travel,
                personal_vault,
                travel_vault,
            })
        }
    }

    #[test]
    fn the_browser_holds_its_keyring_vaults_and_other_keyrings_ones() -> anyhow::Result<()> {
        let browser = TwoKeyringBrowser::new()?;
        let keys = BrowserVaultKeys {
            directory: &browser.directory,
            key_store: &browser.key_store,
        };
        assert_eq!(
            keys.keyring_vaults(),
            slice::from_ref(&browser.personal_vault)
        );
        let ListingKeyring::InUse(key) = keys.listing_keyring(LocalKeyringLog::Empty) else {
            anyhow::bail!("the selected keyring has its app key here");
        };
        assert_eq!(
            Some(&key.app_id),
            browser
                .key_store
                .entries()
                .first()
                .map(crate::LocalKeyStoreEntry::app_id)
        );
        assert_eq!(
            keys.other_keyring_vaults(),
            [BrowserKeyringVault {
                store_id: browser.travel_vault.clone(),
                keyring_label: "Travel".to_owned(),
            }]
        );
        // A keyring whose app key is not on this browser opens nothing here.
        let only_personal = LocalKeyStore::from_entries(
            browser
                .key_store
                .entries()
                .iter()
                .filter(|entry| entry.keyring_id() != &browser.travel_keyring)
                .cloned()
                .collect(),
        )?;
        assert!(
            BrowserVaultKeys {
                directory: &browser.directory,
                key_store: &only_personal,
            }
            .other_keyring_vaults()
            .is_empty()
        );
        Ok(())
    }

    /// A keyring in use here whose key is `app_id`.
    fn in_use_with(app_id: &crate::AppId) -> anyhow::Result<ListingKeyring> {
        Ok(ListingKeyring::InUse(ListingAppKey {
            app_id: app_id.clone(),
            keyring_id: crate::KeyringId::parse("idn_joinerjoine")?,
            local: ListingLocalKeyring::InUse,
        }))
    }

    #[test]
    fn a_join_request_then_its_approval_change_where_this_device_stands() -> anyhow::Result<()> {
        let owner = crate::SigningIdentity::generate()?.0;
        let joiner = crate::SigningIdentity::generate()?.0;
        let joiner_app = crate::AppKey::generate()?;
        let store_id = store("store_requestvlt1")?;
        let epoch = crate::EventId::from_sha256_hex(
            nook_auth2::Sha256Hex::from_trusted("1".repeat(64)).as_str(),
        )?;
        let at = crate::IsoTimestamp::parse("2026-07-22T00:00:00Z")?;
        let genesis = crate::VaultEvent::build_genesis_import_event(crate::GenesisImportRequest {
            store_id: &store_id,
            actor_id: &owner.actor_id()?,
            key_epoch: &epoch,
            payload: crate::GenesisImportPayload {
                source_content_hash: nook_auth2::Sha256Hex::from_trusted("0".repeat(64)),
                secrets: vec![],
            },
            created_at: &at,
            signing_key: owner.signing_key(),
        })?;
        let event = |signer: &crate::SigningIdentity,
                     parent: &crate::VaultEvent,
                     operation: crate::VaultOperation|
         -> anyhow::Result<crate::VaultEvent> {
            Ok(crate::VaultEvent::sign(
                crate::VaultEventBody {
                    schema_version: crate::VaultEventSchemaVersion::CURRENT,
                    store_id: store_id.clone(),
                    actor_id: signer.actor_id()?,
                    actor_signing_public_key: signer.public_key(),
                    parents: vec![parent.id()?],
                    created_at: at.clone(),
                    key_epoch: epoch.clone(),
                    operations: vec![operation],
                },
                signer.signing_key(),
            )?)
        };
        let requested = event(
            &joiner,
            &genesis,
            crate::VaultOperation::JoinRequested {
                device_id: joiner_app.app_id().clone(),
                encryption_public_key: joiner_app.public_key().clone(),
                signing_public_key: joiner.public_key(),
                label: crate::MemberLabel::from_trusted(String::new()),
            },
        )?;
        let sealed = crate::VaultCrypto::new(&crate::VaultKeys::generate()?.secrets_key)?;
        let approved = event(
            &owner,
            &requested,
            crate::VaultOperation::JoinApproved {
                device_id: joiner_app.app_id().clone(),
                encryption_public_key: joiner_app.public_key().clone(),
                signing_public_key: joiner.public_key(),
                label: crate::MemberLabel::from_trusted(String::new()),
                secrets_key_ciphertext: sealed.encrypt_value("secrets")?,
                members_key_ciphertext: sealed.encrypt_value("members")?,
            },
        )?;
        let standing = |events: &[&crate::VaultEvent],
                        this_browser: &ListingKeyring|
         -> anyhow::Result<ProviderVaultStanding> {
            let writes = events
                .iter()
                .map(|event| {
                    Ok(LocalEventWrite {
                        event_id: event.id()?,
                        bytes: crate::VaultEvent::serialize_event_storage_yaml(event)?,
                    })
                })
                .collect::<anyhow::Result<Vec<_>>>()?;
            Ok(ProviderVaultEvents {
                store_id: &store_id,
                events: writes,
            }
            .inspect(this_browser)?
            .standing)
        };
        let app_id = &in_use_with(joiner_app.app_id())?;
        let nobody = &ListingKeyring::NoKeyringInUse;
        assert_eq!(
            standing(&[&genesis], app_id)?,
            ProviderVaultStanding::Stranger
        );
        assert_eq!(
            standing(&[&genesis, &requested], app_id)?,
            ProviderVaultStanding::Requested
        );
        assert_eq!(
            standing(&[&genesis, &requested, &approved], app_id)?,
            ProviderVaultStanding::Granted
        );
        // Without an app key on this browser, nothing is requested or granted.
        assert_eq!(
            standing(&[&genesis, &requested, &approved], nobody)?,
            ProviderVaultStanding::Stranger
        );
        Ok(())
    }

    #[test]
    fn access_crosses_the_web_boundary_as_a_tagged_value() -> anyhow::Result<()> {
        assert_eq!(
            serde_json::to_value(ProviderVaultAccess::OtherKeyringHere {
                keyring_label: "Travel".to_owned()
            })?,
            serde_json::json!({ "state": "otherKeyringHere", "keyringLabel": "Travel" })
        );
        assert_eq!(
            serde_json::to_value(ProviderVaultAccess::Locked)?,
            serde_json::json!({ "state": "locked" })
        );
        Ok(())
    }
}
