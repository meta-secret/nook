//! What a provider's Nook root holds, read from transport listings alone.
//!
//! Each vault namespace is its own subdirectory of the root. The listing is
//! written once over a [`ProviderLocation`], a Google Drive root or an S3
//! location, which lists, observes, reads, and writes its own namespaces.
//! Google Drive reports when each namespace folder and event file was
//! created; the other transports report only how many event files a
//! namespace holds. Only the events of a vault no keyring here holds are
//! read, to see whether this device asked for or was granted access. Drive
//! needs only vault metadata when there is no app key to check.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

mod drive;
mod manifest;
pub(crate) use manifest::DirectLog;

use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{
    AppId, BrowserKeyringVault, BrowserNames, BrowserVaultKeys, CheckedVaultEvents,
    DriveEventParent, EventError, EventId, EventLogLocation, EventLogNamespaceKind,
    EventStorageBytes, InspectedVaults, KeyringId, KeyringSelection, KeyringSession,
    KnownKeyringName, KnownVaultName, ListedKeyringLog, ListingKeyring, LocalEventWrite,
    LocalKeyringLog, PlacedNamespace, ProviderKeyringLogEvents, ProviderVaultEvents,
    ProviderVaultKeyholding, ProviderVaultListing, ProviderVaultListingRequest,
    ProviderVaultObservation, ProviderVaultStanding, ProviderVaultTime, StoreId,
};
use nook_core::{DriveRequest, EnginePrecondition, ProtocolViolation};
use nook_core::{MultiDeviceError, ProviderSecretText};

use futures_util::future::{LocalBoxFuture, try_join};
use futures_util::{StreamExt, TryStreamExt, stream};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::slice;

use super::checked_event_write::{CheckedEventWrite, CheckedEventWriteRequest, EventWriteProvider};
use super::cloud_floor::{CloudFloor, ProviderFloorRef};
use super::drive_events::{DriveDiscovery, DriveEventStore, DrivePublication};
use super::drive_namespace::{DriveNamespace, ListedNamespaceFolder};
use super::event_store::EventStore;
use crate::{NookDatabase, NookError};

/// The vault namespaces under one Google Drive Nook root.
pub(crate) struct DriveVaultListing<'a> {
    pub(crate) token: &'a ProviderSecretText,
    pub(crate) root: Cow<'a, DriveEventParent>,
}

/// A location's keyring logs and vaults, read without any key.
pub(crate) struct SourceContents {
    pub(crate) keyring_logs: Vec<ProviderKeyringLogEvents>,
    pub(crate) vaults: Vec<CheckedVaultEvents>,
}

impl SourceContents {
    /// What a source with no keyring and no vault holds.
    pub(crate) fn empty() -> Self {
        Self {
            keyring_logs: Vec::new(),
            vaults: Vec::new(),
        }
    }
}

/// How many namespace folders a listing reads at once; each also keeps its
/// own downloads in flight.
const FOLDER_CONCURRENCY: usize = 4;

/// One provider location a vault listing reads. The location lists its
/// namespaces, observes a vault in one, reads one's events, and writes one
/// event; the listing over them is written once, here.
pub(crate) trait ProviderLocation {
    /// One namespace as the location lists it.
    type Namespace;

    /// Names the location in a refused write ("Drive event parse: …").
    const PROVIDER: EventWriteProvider;

    /// A transport that checks history during metadata discovery can defer
    /// vault downloads until there is an app key to check.
    const UNHELD_VAULTS: UnheldVaultRead = UnheldVaultRead::VerifyHistory;

    /// Every namespace of one kind at the location.
    async fn namespaces(
        &self,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<Self::Namespace>, NookError>;

    /// The keyring folder and event log of a listed namespace.
    fn placed(namespace: &Self::Namespace) -> &PlacedNamespace;

    /// What the location reports about one vault's namespace.
    async fn observation(
        &self,
        vault: ListedVault<Self::Namespace>,
    ) -> Result<ObservedVault<'_>, NookError>;

    /// Every event one namespace holds, read and not yet verified.
    async fn events(&self, namespace: &Self::Namespace) -> Result<Vec<LocalEventWrite>, NookError>;

    /// The namespace of one keyring's control log the location holds.
    async fn keyring_log(&self, keyring_id: &KeyringId) -> Result<Self::Namespace, NookError>;

    /// Write one checked event into a namespace the location holds.
    async fn put_event(&self, write: CheckedKeyringWrite<'_>) -> Result<(), NookError>;

    /// Every vault namespace with the vault it holds.
    async fn vaults(&self) -> Result<Vec<ListedVault<Self::Namespace>>, NookError> {
        Ok(self
            .namespaces(EventLogNamespaceKind::Vault)
            .await?
            .into_iter()
            .filter_map(|namespace| {
                let EventLogLocation::Vault(store_id) = Self::placed(&namespace).location().clone()
                else {
                    return None;
                };
                Some(ListedVault {
                    store_id,
                    namespace,
                })
            })
            .collect())
    }

    /// One vault's events, read without its keys, from the namespace that
    /// holds it; a vault the location does not hold yet is an error.
    async fn listed_vault_events(
        &self,
        store_id: &StoreId,
    ) -> Result<Vec<LocalEventWrite>, NookError> {
        let mut matches = self
            .vaults()
            .await?
            .into_iter()
            .filter(|vault| &vault.store_id == store_id);
        let Some(vault) = matches.next() else {
            return Err(NookError::Precondition(
                EnginePrecondition::VaultNotAtProvider,
            ));
        };
        if matches.next().is_some() {
            return Err(EventError::VaultFiledTwice {
                store_id: store_id.to_string(),
            }
            .into());
        }
        self.events(&vault.namespace).await
    }

    /// One observation per vault namespace. A vault listed twice, under two
    /// keyrings or duplicated by hand, fails closed, as sync does.
    async fn observations(&self) -> Result<Vec<ObservedVault<'_>>, NookError> {
        let vaults = self.vaults().await?;
        let mut listed = BTreeSet::new();
        for vault in &vaults {
            if !listed.insert(&vault.store_id) {
                return Err(EventError::VaultFiledTwice {
                    store_id: vault.store_id.as_str().to_owned(),
                }
                .into());
            }
        }
        stream::iter(vaults)
            .map(|vault| self.observation(vault))
            .buffered(FOLDER_CONCURRENCY)
            .try_collect()
            .await
    }

    /// The public control log of every keyring at the location, read and
    /// verified; nothing in it is encrypted.
    async fn keyring_logs(
        &self,
        this_browser: &ListingKeyring,
    ) -> Result<Vec<ListedKeyringLog>, NookError> {
        self.keyring_log_events()
            .await?
            .into_iter()
            .map(|events| Ok(events.read(this_browser)?))
            .collect()
    }

    /// The raw control log events of every keyring at the location.
    async fn keyring_log_events(&self) -> Result<Vec<ProviderKeyringLogEvents>, NookError> {
        stream::iter(self.namespaces(EventLogNamespaceKind::Keyring).await?)
            .map(|log| async move {
                Ok::<_, NookError>(ProviderKeyringLogEvents {
                    keyring_id: Self::placed(&log).keyring().clone(),
                    events: self
                        .events(&log)
                        .await?
                        .into_iter()
                        .map(|event| event.bytes)
                        .collect(),
                })
            })
            .buffered(FOLDER_CONCURRENCY)
            .try_collect()
            .await
    }

    /// One keyring's control log events, read and not yet verified.
    async fn keyring_events(
        &self,
        keyring_id: &KeyringId,
    ) -> Result<Vec<EventStorageBytes>, NookError> {
        let log = self.keyring_log(keyring_id).await?;
        Ok(self
            .events(&log)
            .await?
            .into_iter()
            .map(|event| event.bytes)
            .collect())
    }

    /// Write one event into a keyring's log the location already holds. A
    /// malformed event is refused before any request.
    async fn put_keyring_event(&self, put: KeyringEventPut<'_>) -> Result<(), NookError> {
        let namespace = PlacedNamespace::from(put.keyring_id.clone());
        let event = CheckedEventWrite::try_from(CheckedEventWriteRequest {
            bytes: Cow::Borrowed(put.bytes),
            event_id: put.event_id,
            location: namespace.location(),
            provider: Self::PROVIDER,
        })?;
        self.put_event(CheckedKeyringWrite {
            namespace: &namespace,
            publisher: put.publisher,
            approved: put.approved,
            event,
        })
        .await
    }

    /// Every vault namespace with the keyring filing it and its events,
    /// read without its keys.
    async fn all_vault_events(&self) -> Result<Vec<CheckedVaultEvents>, NookError> {
        stream::iter(self.vaults().await?)
            .map(|vault| async move {
                Ok::<_, NookError>(CheckedVaultEvents {
                    events: self.events(&vault.namespace).await?,
                    filed_under: Self::placed(&vault.namespace).keyring().clone(),
                    store_id: vault.store_id,
                })
            })
            .buffered(FOLDER_CONCURRENCY)
            .try_collect()
            .await
    }

    /// What these vaults' events tell without their keys: whether this app
    /// asked for or was granted access.
    async fn inspect_vaults(
        &self,
        inspection: VaultInspection<'_>,
    ) -> Result<InspectedVaults, NookError> {
        if let UnheldVaultRead::CheckAccess = Self::UNHELD_VAULTS
            && let ListingKeyring::NoKeyringInUse = inspection.this_browser
        {
            return Ok(InspectedVaults::NoKeyringInUse);
        }
        let this_browser = inspection.this_browser;
        let mut read = stream::iter(inspection.unheld)
            .map(|vault| async move {
                let inspected = ProviderVaultEvents {
                    store_id: &vault.store_id,
                    events: vault.read.await?,
                }
                .inspect(this_browser)?;
                Ok::<_, NookError>(InspectedVault {
                    store_id: vault.store_id,
                    standing: inspected.standing,
                })
            })
            .buffered(FOLDER_CONCURRENCY);
        let mut inspected = match KeyringSession::from(this_browser) {
            KeyringSession::NoKeyring => InspectedVaults::NoKeyringInUse,
            KeyringSession::KeyringInUse => InspectedVaults::Checked(BTreeMap::new()),
        };
        while let Some(vault) = read.try_next().await? {
            if let InspectedVaults::Checked(standings) = &mut inspected {
                standings.insert(vault.store_id, vault.standing);
            }
        }
        Ok(inspected)
    }

    /// Every keyring log and every vault the location holds, read side by
    /// side without any key.
    async fn contents(&self) -> Result<SourceContents, NookError> {
        let (keyring_logs, vaults) =
            try_join(self.keyring_log_events(), self.all_vault_events()).await?;
        Ok(SourceContents {
            keyring_logs,
            vaults,
        })
    }

    /// What the location holds, related to this browser's keys. The vaults
    /// and the keyring logs are read side by side; only the vaults no
    /// keyring here holds are then inspected.
    async fn listing(&self, session_app_id: &str) -> Result<ProviderVaultListing, NookError> {
        let held = BrowserHeldVaults::load(session_app_id).await?;
        let (listed, keyring_logs) =
            try_join(self.observations(), self.keyring_logs(&held.keyring)).await?;
        super::keyring::JoinReservation::reconcile(&held.keyring, &keyring_logs).await?;
        let mut observations = Vec::with_capacity(listed.len());
        let unheld = listed
            .into_iter()
            .map(|vault| {
                let store_id = vault.observation.store_id.clone();
                observations.push(vault.observation);
                UnheldVault {
                    store_id,
                    read: vault.read,
                }
            })
            .filter(|vault| {
                !held.keyring_vaults.contains(&vault.store_id)
                    && !held
                        .other_keyring_vaults
                        .iter()
                        .any(|other| other.store_id == vault.store_id)
            })
            .collect();
        let inspected = self
            .inspect_vaults(VaultInspection {
                unheld,
                this_browser: &held.keyring,
            })
            .await?;
        held.listing(VaultListingParts {
            observations,
            inspected,
            keyring_logs: &keyring_logs,
        })
    }
}

/// One vault namespace and the vault it holds.
pub(crate) struct ListedVault<N> {
    pub(crate) store_id: StoreId,
    pub(crate) namespace: N,
}

/// Each observation owns its deferred read. Only unheld vaults that
/// require inspection will perform the associated provider requests.
pub(crate) struct ObservedVault<'a> {
    pub(crate) observation: ProviderVaultObservation,
    pub(crate) read: LocalBoxFuture<'a, Result<Vec<LocalEventWrite>, NookError>>,
}

pub(crate) enum UnheldVaultRead {
    VerifyHistory,
    CheckAccess,
}

/// The unheld vaults a listing inspects, read against this browser's key.
pub(crate) struct VaultInspection<'a> {
    unheld: Vec<UnheldVault<'a>>,
    pub(crate) this_browser: &'a ListingKeyring,
}

struct UnheldVault<'a> {
    store_id: StoreId,
    read: LocalBoxFuture<'a, Result<Vec<LocalEventWrite>, NookError>>,
}

/// One signed event for a keyring's log at a location.
#[derive(Clone, Copy)]
pub(crate) struct KeyringEventPut<'a> {
    /// The unlocked app key publishing the bytes, independently of their signer.
    pub(crate) publisher: &'a AppId,
    pub(crate) approved: &'a BTreeSet<EventId>,
    pub(crate) keyring_id: &'a KeyringId,
    pub(crate) event_id: &'a EventId,
    pub(crate) bytes: &'a EventStorageBytes,
}

/// One checked event and the namespace it goes into.
pub(crate) struct CheckedKeyringWrite<'a> {
    publisher: &'a AppId,
    approved: &'a BTreeSet<EventId>,
    namespace: &'a PlacedNamespace,
    event: CheckedEventWrite<'a>,
}

impl CheckedKeyringWrite<'_> {
    pub(super) fn publisher(&self) -> &AppId {
        self.publisher
    }

    pub(super) fn approved(&self) -> &BTreeSet<EventId> {
        self.approved
    }

    pub(super) fn namespace(&self) -> &PlacedNamespace {
        self.namespace
    }

    pub(super) fn event(&self) -> &CheckedEventWrite<'_> {
        &self.event
    }
}

pub(crate) struct DriveVaultWrite<'a> {
    pub(crate) event: CheckedEventWrite<'a>,
    pub(crate) approved: &'a BTreeSet<EventId>,
}

struct DriveFolderWrite<'a> {
    namespace: ListedNamespaceFolder,
    approved: &'a BTreeSet<EventId>,
    event: CheckedEventWrite<'a>,
}

impl ProviderLocation for DriveVaultListing<'_> {
    type Namespace = ListedNamespaceFolder;
    const PROVIDER: EventWriteProvider = EventWriteProvider::Drive;
    const UNHELD_VAULTS: UnheldVaultRead = UnheldVaultRead::CheckAccess;

    async fn namespaces(
        &self,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<ListedNamespaceFolder>, NookError> {
        DriveNamespace::list_folders(self.token, &self.root, kind).await
    }

    fn placed(folder: &ListedNamespaceFolder) -> &PlacedNamespace {
        folder.target.placement()
    }

    async fn observation(
        &self,
        vault: ListedVault<ListedNamespaceFolder>,
    ) -> Result<ObservedVault<'_>, NookError> {
        self.observe_vault(vault).await
    }

    async fn events(
        &self,
        folder: &ListedNamespaceFolder,
    ) -> Result<Vec<LocalEventWrite>, NookError> {
        let events = DriveEventStore {
            token: self.token,
            target: folder.target.clone(),
        }
        .events()
        .await?;
        let events = DirectLog::for_storage(folder.target.placement(), events)?;
        self.admit_events(DirectLog {
            placed: folder.target.placement(),
            events: &events,
        })
        .await?;
        Ok(events)
    }

    /// The one folder under the root that holds the keyring's control log.
    async fn keyring_log(
        &self,
        keyring_id: &KeyringId,
    ) -> Result<ListedNamespaceFolder, NookError> {
        let mut folders = self
            .namespaces(EventLogNamespaceKind::Keyring)
            .await?
            .into_iter()
            .filter(|folder| folder.target.placement().keyring() == keyring_id)
            .collect::<Vec<_>>();
        match (folders.pop(), folders.is_empty()) {
            (Some(folder), true) => Ok(folder),
            (Some(_), false) => {
                Err(DriveRequest::NamespaceLookup.protocol(ProtocolViolation::AmbiguousNamespace))
            }
            (None, _) => {
                Err(DriveRequest::NamespaceLookup.protocol(ProtocolViolation::MissingNamespace))
            }
        }
    }

    async fn put_event(&self, write: CheckedKeyringWrite<'_>) -> Result<(), NookError> {
        let namespace = self.keyring_log(write.namespace.keyring()).await?;
        self.put_folder(DriveFolderWrite {
            namespace,
            approved: write.approved,
            event: write.event,
        })
        .await
    }
}

impl DriveVaultListing<'_> {
    async fn put_folder(&self, write: DriveFolderWrite<'_>) -> Result<(), NookError> {
        let floor = self.floor(write.namespace.target.placement());
        floor.check(write.approved).await?;
        let confirmed = DriveEventStore {
            token: self.token,
            target: write.namespace.target,
        }
        .publish_events(DrivePublication {
            events: slice::from_ref(&write.event),
            approved: write.approved,
            discovery: &mut DriveDiscovery::default(),
        })
        .await?;
        confirmed.publish(&floor).await
    }
}

/// An observation for a transport that only counts a namespace's events.
pub(crate) struct CountedVaultNamespace {
    pub(crate) store_id: StoreId,
    pub(crate) keyring: nook_core::KeyringId,
    pub(crate) event_count: usize,
}

impl CountedVaultNamespace {
    pub(crate) fn observation<'a>(
        self,
        read: impl Future<Output = Result<Vec<LocalEventWrite>, NookError>> + 'a,
    ) -> ObservedVault<'a> {
        ObservedVault {
            observation: ProviderVaultObservation {
                store_id: self.store_id,
                keyring: self.keyring,
                namespace_created: ProviderVaultTime::Unreported,
                events: vec![ProviderVaultTime::Unreported; self.event_count],
            },
            read: Box::pin(async move {
                let events = read.await?;
                // A counted namespace cannot lose its entire observed history.
                match self.event_count {
                    1.. if events.is_empty() => Err(NookError::Precondition(
                        EnginePrecondition::CloudHistoryMissing,
                    )),
                    _ => Ok(events),
                }
            }),
        }
    }
}

impl crate::DriveStorageClient<'_> {
    /// The signed-in account's Nook root; an account without one holds no vault.
    pub(crate) async fn existing_nook_root(&self) -> Result<DriveEventParent, NookError> {
        match self.find_vault_folder().await? {
            nook_core::DriveVaultFolderSelection::Existing(folder_id) => {
                Ok(DriveEventParent::shared_folder_id(folder_id.as_str()))
            }
            nook_core::DriveVaultFolderSelection::Create => {
                Err(DriveRequest::VaultFolderList.protocol(ProtocolViolation::MissingNamespace))
            }
        }
    }
}

impl DriveVaultListing<'_> {
    fn floor(&self, placed: &PlacedNamespace) -> CloudFloor {
        CloudFloor::new(&ProviderFloorRef::from(self.root.as_ref()), placed)
    }

    async fn admit_events(&self, log: DirectLog<'_>) -> Result<(), NookError> {
        let floor = self.floor(log.placed);
        // An empty folder may be new. It cannot erase an admitted history.
        if log.events.is_empty() {
            return floor.check(&BTreeSet::new()).await;
        }
        let ids = log.validate()?;
        floor.admit(&ids).await
    }

    /// The subfolder that holds one vault's events.
    async fn vault_folder(&self, store_id: &StoreId) -> Result<ListedNamespaceFolder, NookError> {
        let mut folders =
            DriveNamespace::list_folders(self.token, &self.root, EventLogNamespaceKind::Vault)
                .await?
                .into_iter()
                .filter(|folder| {
                    *folder.target.placement().location()
                        == EventLogLocation::Vault(store_id.clone())
                })
                .collect::<Vec<_>>();
        match (folders.pop(), folders.is_empty()) {
            (Some(folder), true) => Ok(folder),
            (Some(_), false) => {
                Err(DriveRequest::NamespaceLookup.protocol(ProtocolViolation::AmbiguousNamespace))
            }
            (None, _) => {
                Err(DriveRequest::NamespaceLookup.protocol(ProtocolViolation::MissingNamespace))
            }
        }
    }

    /// Write one checked event into a vault's subfolder the root already
    /// holds.
    pub(crate) async fn put_vault_event(
        &self,
        write: DriveVaultWrite<'_>,
    ) -> Result<(), NookError> {
        let DriveVaultWrite { event, approved } = write;
        let EventLogLocation::Vault(store_id) = event.location() else {
            return Err(DriveRequest::EventCreate.protocol(ProtocolViolation::InvalidTarget));
        };
        let folder = self.vault_folder(store_id).await?;
        self.put_folder(DriveFolderWrite {
            namespace: folder,
            approved,
            event,
        })
        .await
    }

    /// One vault's events, read without its keys.
    pub(crate) async fn vault_events(
        &self,
        store_id: &StoreId,
    ) -> Result<Vec<LocalEventWrite>, NookError> {
        let folder = self.vault_folder(store_id).await?;
        self.events(&folder).await
    }
}

/// A single standing for one unheld vault.
struct InspectedVault {
    store_id: StoreId,
    standing: ProviderVaultStanding,
}

/// What one listing read, to relate to the keys this browser holds.
pub(crate) struct VaultListingParts<'a> {
    pub(crate) observations: Vec<ProviderVaultObservation>,
    pub(crate) inspected: InspectedVaults,
    pub(crate) keyring_logs: &'a [ListedKeyringLog],
}

/// The vaults this browser holds keys for, by keyring.
pub(crate) struct BrowserHeldVaults {
    pub(crate) keyring_vaults: Vec<StoreId>,
    pub(crate) other_keyring_vaults: Vec<BrowserKeyringVault>,
    /// The keyring in use and this browser's app key under it, which each
    /// keyring's log and each unheld vault is read against.
    pub(crate) keyring: ListingKeyring,
    /// The names this browser keeps for its registered vaults.
    pub(crate) names: Vec<KnownVaultName>,
    /// The labels of the keyrings on this browser.
    pub(crate) keyring_names: Vec<KnownKeyringName>,
}

impl BrowserHeldVaults {
    pub(crate) async fn load(session_app_id: &str) -> Result<Self, NookError> {
        let projection = NookDatabase::load_local_keyring_projection(session_app_id).await?;
        let key_store = projection.key_store;
        let directory = if session_app_id.is_empty() {
            projection.directory
        } else {
            // Deriving or unlocking a local app key saves its protected entry.
            // A different tab may since have changed the persisted selection.
            match key_store
                .entries()
                .iter()
                .find(|entry| entry.app_id().as_str() == session_app_id)
            {
                Some(entry) => projection
                    .directory
                    .select(entry.keyring_id())
                    .map_err(MultiDeviceError::from)?,
                None => projection.directory.clear_selection(),
            }
        };
        let names = NookDatabase::load_vault_registry()
            .await?
            .vaults
            .into_iter()
            .map(|entry| {
                Ok(KnownVaultName {
                    store_id: StoreId::parse(&entry.store_id)?,
                    name: entry.label,
                })
            })
            .collect::<Result<Vec<_>, NookError>>()?;
        let keyring_names = directory
            .keyrings()
            .iter()
            .map(|keyring| KnownKeyringName {
                keyring_id: keyring.keyring_id.clone(),
                name: keyring.label.clone(),
            })
            .collect();
        // Whether the keyring in use already has its own control log here,
        // which decides if its key may still finish another keyring's join.
        let local_log = match directory.selection() {
            KeyringSelection::Selected(selected) => {
                if NookDatabase::load_keyring_log(selected).await?.is_empty() {
                    LocalKeyringLog::Empty
                } else {
                    LocalKeyringLog::Replicated
                }
            }
            KeyringSelection::Empty => LocalKeyringLog::Empty,
        };
        let keys = BrowserVaultKeys {
            directory: &directory,
            key_store: &key_store,
        };
        Ok(Self {
            keyring_vaults: keys.keyring_vaults(),
            other_keyring_vaults: keys.other_keyring_vaults(),
            keyring: keys.listing_keyring(local_log),
            names,
            keyring_names,
        })
    }

    /// Relate what one listing read to the keys this browser holds.
    fn listing(&self, parts: VaultListingParts<'_>) -> Result<ProviderVaultListing, NookError> {
        let VaultListingParts {
            observations,
            inspected,
            keyring_logs,
        } = parts;
        ProviderVaultListingRequest {
            observations,
            keys: ProviderVaultKeyholding {
                keyring_vaults: &self.keyring_vaults,
                browser_vaults: &self.other_keyring_vaults,
                inspected,
            },
            names: BrowserNames {
                vaults: &self.names,
                keyrings: &self.keyring_names,
            },
            keyring_logs,
        }
        .listing()
        .map_err(|nook_core::MissingVaultInspection| {
            NookError::Precondition(EnginePrecondition::StateInvariant)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{
        AppKey, IsoTimestamp, KeyringEvent, KeyringEventSigning, KeyringGenesisRequest,
        KeyringMemberKeys, MemberLabel, SigningIdentity,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    #[cfg(feature = "browser-wasm-tests")]
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn drive_admits_only_verified_history_and_rejects_a_vanished_or_moved_vault()
    -> anyhow::Result<()> {
        use crate::storage::checked_event_write::tests::EventFixture;
        let token = ProviderSecretText::try_from("fixture".to_owned())?;
        let listing = DriveVaultListing {
            token: &token,
            root: Cow::Owned(DriveEventParent::shared_folder_id(
                StoreId::generate()?.as_str(),
            )),
        };
        let id = StoreId::parse("store_testtoken11")?;
        let placed = PlacedNamespace::vault(KeyringId::generate()?, id.clone());
        let fixture = EventFixture::new()?;
        let mut entry = LocalEventWrite {
            event_id: EventFixture::new()?.event_id,
            bytes: fixture.bytes.into(),
        };
        assert!(
            listing
                .admit_events(DirectLog {
                    placed: &placed,
                    events: slice::from_ref(&entry)
                })
                .await
                .is_err()
        );
        listing
            .admit_events(DirectLog {
                placed: &placed,
                events: &[],
            })
            .await?;
        entry.event_id = fixture.event_id;
        let events = [entry];
        listing
            .admit_events(DirectLog {
                placed: &placed,
                events: &events,
            })
            .await?;
        // The metadata-only listing must reject removal of an admitted ID.
        #[cfg(target_arch = "wasm32")]
        {
            use crate::storage::drive_namespace::DriveFolderFixture;
            use crate::storage::fetch_stub::{FetchRoute, FetchStub};
            let stub = FetchStub::install(vec![FetchRoute::ok("GET", "files?q=", "{}")])?;
            let missing = listing
                .observation(ListedVault {
                    store_id: id.clone(),
                    namespace: ListedNamespaceFolder {
                        target: DriveFolderFixture {
                            root: &listing.root,
                            placed: &placed,
                            folder: "vault",
                        }
                        .into(),
                        created: serde_json::from_str(r#""2026-10-12T00:00:00Z""#)?,
                    },
                })
                .await;
            assert!(matches!(missing, Err(NookError::Database(_))));
            assert_eq!(stub.calls().len(), 1);
        }
        assert!(
            listing
                .admit_events(DirectLog {
                    placed: &placed,
                    events: &[]
                })
                .await
                .is_err()
        );
        let moved = PlacedNamespace::vault(KeyringId::generate()?, id);
        assert!(
            listing
                .admit_events(DirectLog {
                    placed: &moved,
                    events: &events
                })
                .await
                .is_err()
        );
        listing
            .floor(&placed)
            .before_removal()
            .await?
            .retire()
            .await?;
        Ok(())
    }

    /// A location that accepts only a direct keyring publication. Its simulated
    /// head refusal must reach the caller even after the bytes were checked.
    struct RefusingLocation<'a> {
        expected: KeyringEventPut<'a>,
    }

    impl ProviderLocation for RefusingLocation<'_> {
        type Namespace = PlacedNamespace;
        const PROVIDER: EventWriteProvider = EventWriteProvider::Test;

        async fn namespaces(
            &self,
            _: EventLogNamespaceKind,
        ) -> Result<Vec<PlacedNamespace>, NookError> {
            Err(NookError::Database("unexpected listing".to_owned()))
        }

        fn placed(namespace: &PlacedNamespace) -> &PlacedNamespace {
            namespace
        }

        async fn observation(
            &self,
            _: ListedVault<PlacedNamespace>,
        ) -> Result<ObservedVault<'_>, NookError> {
            Err(NookError::Database("unexpected observation".to_owned()))
        }

        async fn events(&self, _: &PlacedNamespace) -> Result<Vec<LocalEventWrite>, NookError> {
            Err(NookError::Database("unexpected event scan".to_owned()))
        }

        async fn keyring_log(&self, keyring_id: &KeyringId) -> Result<PlacedNamespace, NookError> {
            Ok(PlacedNamespace::from(keyring_id.clone()))
        }

        async fn put_event(&self, write: CheckedKeyringWrite<'_>) -> Result<(), NookError> {
            assert_eq!(write.namespace.keyring(), self.expected.keyring_id);
            assert_eq!(write.publisher, self.expected.publisher);
            assert_eq!(write.approved, self.expected.approved);
            assert_eq!(write.event.event_id(), self.expected.event_id);
            assert_eq!(write.event.storage(), self.expected.bytes);
            Err(NookError::Database("head refused".to_owned()))
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn a_different_device_can_publish_signed_bytes_but_must_confirm_the_head()
    -> anyhow::Result<()> {
        let keyring_id = KeyringId::generate()?;
        let founder = AppKey::generate()?;
        let publisher = AppKey::generate()?;
        let (signer, _) = SigningIdentity::generate()?;
        let created_at = IsoTimestamp::from_trusted("2026-10-12T00:00:00Z".to_owned());
        let event = KeyringEvent::genesis(KeyringGenesisRequest {
            keyring_id: &keyring_id,
            founder: KeyringMemberKeys {
                app_id: founder.app_id().clone(),
                encryption_public_key: founder.public_key(),
                signing_public_key: (&signer).into(),
                label: MemberLabel::from("Founder".to_owned()),
            },
            signing: KeyringEventSigning {
                signing_key: signer.signing_key(),
                created_at: &created_at,
            },
        })?;
        let write = KeyringEventPut {
            keyring_id: &keyring_id,
            publisher: publisher.app_id(),
            approved: &BTreeSet::from([EventId::from_sha256_hex(&"a".repeat(64))?]),
            event_id: &event.id()?,
            bytes: &event.serialize_storage_yaml()?,
        };
        assert_ne!(write.publisher, founder.app_id());
        let location = RefusingLocation { expected: write };
        let other = KeyringId::generate()?;
        assert!(matches!(
            location
                .put_keyring_event(KeyringEventPut {
                    keyring_id: &other,
                    ..write
                })
                .await,
            Err(NookError::CloudInventoryConflict)
        ));
        assert!(matches!(
            location.put_keyring_event(write).await,
            Err(NookError::Database(message)) if message == "head refused"
        ));
        Ok(())
    }
}
