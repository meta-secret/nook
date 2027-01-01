//! The storage a session reads and writes: this browser's own store, or one
//! sync provider prepared with exactly its own credential and target.

mod checkpoint;
mod cloud;
pub(in crate::manager) use cloud::ProviderFloorRef;
mod discovery;
mod outbox;
pub(in crate::manager) use discovery::{CloudPublication, InventoryRead, NativeAdmission};
mod wake;
pub(in crate::manager) use discovery::{ProviderInventories, PullDiscovery};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;
pub(in crate::manager) use wake::S3Pull;

use nook_core::{
    DriveEventParent, EventLogLocation, EventLogNamespaceKind, GithubRepoName, ICloudShareTargetId,
    ICloudSharedTarget, PlacedNamespace, ProviderSecretText, S3Connection, Sha256Hex,
    StorageConnection, StorageMode, StoreId, VaultPlacement,
};

use crate::NookError;
use crate::storage::checked_event_write::EventWriteProvider;
use crate::storage::drive_events::DriveEventStore;
use crate::storage::drive_namespace::{DriveNamespace, ResolvedDriveFolder};
use crate::storage::event_store::RemoteEventStore;
use crate::storage::github_events::{GitHubEventStore, GitHubRepository};
use crate::storage::icloud::{ICloudEventStore, ICloudLocation};
use crate::storage::opened_location::OpenedLocation;
use crate::storage::provider_vault_listing::DriveVaultListing;
use crate::storage::s3::{S3EventStore, S3Storage, S3VaultListing, SegmentCache};
#[cfg(test)]
use crate::test_fixtures::WasmFixture;
use crate::{DriveStorageClient, GitHubStorageClient};
#[cfg(test)]
use nook_core::ValidationError;

/// The storage this session reads and writes.
#[derive(Default)]
pub(in crate::manager) enum PreparedProvider {
    /// This browser's own store; nothing is read from or written to a
    /// provider.
    #[default]
    ThisBrowser,
    Remote(PreparedRemote),
}

/// A prepared sync provider, and where it files each vault.
pub(in crate::manager) struct PreparedRemote {
    provider: RemoteProvider,
    /// The keyring folder each vault was found in or filed under here,
    /// learned while this provider stays prepared.
    placements: RefCell<BTreeMap<StoreId, PlacedNamespace>>,
}

impl From<&PreparedRemote> for EventWriteProvider {
    fn from(remote: &PreparedRemote) -> Self {
        match &remote.provider {
            RemoteProvider::Github(_) => Self::GitHub,
            RemoteProvider::GoogleDrive(_) => Self::Drive,
            RemoteProvider::ICloud(_) => Self::CloudKit,
            RemoteProvider::S3(_) => Self::S3,
        }
    }
}

/// One remote provider kind, prepared.
enum RemoteProvider {
    Github(PreparedGithub),
    GoogleDrive(PreparedGoogleDrive),
    ICloud(PreparedICloud),
    S3(PreparedS3),
}

/// A repository reached with this browser's token; the owner is the login
/// GitHub reported for it.
pub(in crate::manager) struct PreparedGithub {
    account: Sha256Hex,
    pub(in crate::manager) token: ProviderSecretText,
    pub(in crate::manager) repository: GithubRepositoryPath,
}

/// The `owner/name` of a GitHub repository: the login GitHub reported and the
/// checked repository name.
pub(in crate::manager) struct GithubRepositoryPath(String);

struct GithubEventAccess<'a> {
    token: &'a ProviderSecretText,
    placed: &'a PlacedNamespace,
}

impl GithubRepositoryPath {
    async fn ensure(&self, token: &ProviderSecretText) -> Result<(), NookError> {
        let Self(path) = self;
        GitHubStorageClient::new(token)?
            .ensure_github_repo_exists(path)
            .await
    }

    fn open<'a>(&'a self, token: &'a ProviderSecretText) -> GitHubRepository<'a> {
        let Self(path) = self;
        GitHubRepository::prepared(token, path)
    }

    fn store<'a>(&'a self, access: GithubEventAccess<'a>) -> GitHubEventStore<'a> {
        let Self(repo) = self;
        GitHubEventStore {
            token: access.token,
            repo,
            placed: access.placed,
        }
    }
}

impl From<&GithubRepositoryPath> for ProviderCacheRef {
    fn from(GithubRepositoryPath(path): &GithubRepositoryPath) -> Self {
        Self(format!("github:{path}:"))
    }
}

impl From<&GithubRepositoryPath> for ProviderFloorRef {
    fn from(GithubRepositoryPath(path): &GithubRepositoryPath) -> Self {
        Self {
            target: format!("github:{}:", path.to_ascii_lowercase()),
        }
    }
}

impl PreparedGithub {
    fn store<'a>(&'a self, placed: &'a PlacedNamespace) -> GitHubEventStore<'a> {
        self.repository.store(GithubEventAccess {
            token: &self.token,
            placed,
        })
    }
}

/// The account's Nook root on Google Drive.
pub(in crate::manager) struct PreparedGoogleDrive {
    pub(in crate::manager) account: Sha256Hex,
    pub(in crate::manager) token: ProviderSecretText,
    pub(in crate::manager) root: DriveEventParent,
    /// The Drive folder of each namespace, resolved or created while
    /// prepared.
    folders: RefCell<BTreeMap<PlacedNamespace, ResolvedDriveFolder>>,
}

/// The `CloudKit` share this account syncs under.
pub(in crate::manager) struct PreparedICloud {
    pub(in crate::manager) token: ProviderSecretText,
    pub(in crate::manager) share: ICloudSharedTarget,
    /// The share's storage id, which names the local cache.
    target: ICloudShareTargetId,
}

/// An S3 location with this browser's key.
pub(in crate::manager) struct PreparedS3 {
    pub(in crate::manager) connection: S3Connection,
}

/// The credential-free name of the prepared storage. It keys this browser's
/// local vault cache and the outbox rows.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::manager) struct ProviderCacheRef(String);

impl ProviderCacheRef {
    /// Whether moving from this storage to `next` leaves it.
    pub(in crate::manager) fn switch_to(&self, next: &Self) -> ProviderSwitch {
        if self == next {
            ProviderSwitch::SameStorage
        } else {
            ProviderSwitch::OtherStorage
        }
    }
}

/// Whether preparing a connection moved the session to other storage.
pub(in crate::manager) enum ProviderSwitch {
    SameStorage,
    OtherStorage,
}

/// One connection to prepare, and the channel its progress is reported on.
pub(in crate::manager) struct ProviderPreparation<'a> {
    pub(in crate::manager) connection: &'a StorageConnection,
    pub(in crate::manager) status: &'a flume::Sender<String>,
}

impl PreparedProvider {
    /// Prepare one connection: check what it reaches and build its prepared
    /// form. Nothing is assigned, so a failure leaves the previous provider.
    pub(in crate::manager) async fn prepare(
        preparation: ProviderPreparation<'_>,
    ) -> Result<Self, NookError> {
        let ProviderPreparation { connection, status } = preparation;
        let provider = match connection {
            StorageConnection::Local => return Ok(Self::ThisBrowser),
            StorageConnection::Github { token, repo } => {
                let name = GithubRepoName::parse(repo)?;
                drop(status.send("GITHUB_USER_FETCH".to_owned()));
                let owner = GitHubStorageClient::new(token)?
                    .authenticated_owner()
                    .await?;
                let repository = GithubRepositoryPath(format!("{}/{name}", owner.login));
                drop(status.send("GITHUB_REPO_ENSURE".to_owned()));
                repository.ensure(token).await?;
                RemoteProvider::Github(PreparedGithub {
                    account: owner.account,
                    token: token.clone(),
                    repository,
                })
            }
            StorageConnection::GoogleDrive { token, folder_id } => {
                drop(status.send("DRIVE_VERIFY".to_owned()));
                let account = DriveStorageClient::new(token).verify_drive_access().await?;
                RemoteProvider::GoogleDrive(PreparedGoogleDrive {
                    account,
                    token: token.clone(),
                    root: DriveEventParent::from(folder_id),
                    folders: RefCell::default(),
                })
            }
            StorageConnection::ICloud {
                token,
                share_target,
            } => RemoteProvider::ICloud(PreparedICloud {
                token: token.clone(),
                share: ICloudSharedTarget::try_from(share_target)?,
                target: share_target.clone(),
            }),
            StorageConnection::S3 { connection } => RemoteProvider::S3(PreparedS3 {
                connection: connection.clone(),
            }),
        };
        Ok(provider.into())
    }
}

impl From<RemoteProvider> for PreparedProvider {
    fn from(provider: RemoteProvider) -> Self {
        Self::Remote(PreparedRemote {
            provider,
            placements: RefCell::default(),
        })
    }
}

impl From<&PreparedProvider> for StorageMode {
    fn from(provider: &PreparedProvider) -> Self {
        match provider {
            PreparedProvider::ThisBrowser => Self::Local,
            PreparedProvider::Remote(remote) => remote.into(),
        }
    }
}

impl From<&PreparedProvider> for ProviderCacheRef {
    fn from(provider: &PreparedProvider) -> Self {
        match provider {
            PreparedProvider::ThisBrowser => Self("local".to_owned()),
            PreparedProvider::Remote(remote) => remote.into(),
        }
    }
}

impl From<&PreparedRemote> for StorageMode {
    fn from(remote: &PreparedRemote) -> Self {
        match &remote.provider {
            RemoteProvider::Github(_) => Self::Github,
            RemoteProvider::GoogleDrive(_) => Self::GoogleDrive,
            RemoteProvider::ICloud(_) => Self::ICloud,
            RemoteProvider::S3(_) => Self::S3,
        }
    }
}

impl From<&PreparedRemote> for ProviderCacheRef {
    /// The same names the local vault cache and the outbox rows have always
    /// used; the GitHub form keeps its empty trailing path.
    fn from(remote: &PreparedRemote) -> Self {
        match &remote.provider {
            RemoteProvider::Github(github) => Self::from(&github.repository),
            RemoteProvider::GoogleDrive(drive) => Self(format!("drive:{}", drive.root.folder_id)),
            RemoteProvider::ICloud(icloud) => Self(format!("icloud:{}", icloud.target.as_str())),
            RemoteProvider::S3(s3) => Self(format!("s3:{}", s3.connection.location_identity())),
        }
    }
}

impl<'a> From<&'a PreparedRemote> for OpenedLocation<'a> {
    /// The provider as a location the listings, checks and joins read.
    fn from(remote: &'a PreparedRemote) -> Self {
        match &remote.provider {
            RemoteProvider::Github(github) => Self::Github(github.repository.open(&github.token)),
            RemoteProvider::GoogleDrive(drive) => Self::GoogleDrive(DriveVaultListing {
                token: &drive.token,
                root: Cow::Borrowed(&drive.root),
            }),
            RemoteProvider::ICloud(icloud) => Self::ICloud(ICloudLocation {
                token: &icloud.token,
                share: Cow::Borrowed(&icloud.share),
            }),
            RemoteProvider::S3(s3) => Self::S3(S3VaultListing {
                storage: S3Storage {
                    connection: &s3.connection,
                },
            }),
        }
    }
}

impl PreparedRemote {
    /// Every namespace of one kind at the provider, each in the keyring
    /// folder that files it.
    pub(in crate::manager) async fn namespaces(
        &self,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        match &self.provider {
            RemoteProvider::Github(github) => {
                github.repository.open(&github.token).namespaces(kind).await
            }
            RemoteProvider::GoogleDrive(drive) => {
                DriveNamespace::list_placed(&drive.token, &drive.root, kind).await
            }
            RemoteProvider::ICloud(icloud) => {
                ICloudEventStore::list_icloud_namespaces(&icloud.token, &icloud.share, kind).await
            }
            RemoteProvider::S3(s3) => {
                S3Storage {
                    connection: &s3.connection,
                }
                .namespaces(kind)
                .await
            }
        }
    }

    /// Every namespace that files one vault, whichever keyring's folder
    /// holds it. `CloudKit` asks for the vault's records directly.
    async fn vault_namespaces(
        &self,
        store_id: &StoreId,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        match &self.provider {
            RemoteProvider::ICloud(icloud) => {
                ICloudEventStore::find_icloud_vault(&icloud.token, &icloud.share, store_id).await
            }
            RemoteProvider::S3(s3) => {
                let storage = S3Storage {
                    connection: &s3.connection,
                };
                Ok(match storage.vault_placement(store_id).await? {
                    VaultPlacement::Filed(placed) => vec![placed],
                    VaultPlacement::Unfiled => {
                        SegmentCache::require_unfiled(&s3.connection, store_id).await?;
                        Vec::new()
                    }
                })
            }
            RemoteProvider::GoogleDrive(drive) => {
                let location = EventLogLocation::Vault(store_id.clone());
                let matches = DriveNamespace::list_folders(
                    &drive.token,
                    &drive.root,
                    EventLogNamespaceKind::Vault,
                )
                .await?
                .into_iter()
                .filter(|folder| folder.target.placement().location() == &location)
                .collect::<Vec<_>>();
                // Both directory levels were checked for duplicates in this
                // listing. Reuse only its single match until the next discovery
                // invalidates that operation's placement and folder together.
                if let [folder] = matches.as_slice() {
                    drive
                        .folders
                        .borrow_mut()
                        .insert(folder.target.placement().clone(), folder.target.clone());
                }
                Ok(matches
                    .into_iter()
                    .map(|folder| folder.target.placement().clone())
                    .collect())
            }
            RemoteProvider::Github(_) => {
                let location = EventLogLocation::Vault(store_id.clone());
                Ok(self
                    .namespaces(EventLogNamespaceKind::Vault)
                    .await?
                    .into_iter()
                    .filter(|placed| *placed.location() == location)
                    .collect())
            }
        }
    }

    /// Where one log already sits here: a keyring log in its own folder, a
    /// vault in the keyring folder that files it. A vault the provider does
    /// not hold yet sits nowhere.
    pub(in crate::manager) async fn placement(
        &self,
        location: &EventLogLocation,
    ) -> Result<VaultPlacement, NookError> {
        let store_id = match location {
            EventLogLocation::Keyring(keyring) => {
                return Ok(VaultPlacement::Filed(PlacedNamespace::from(
                    keyring.clone(),
                )));
            }
            EventLogLocation::Vault(store_id) => store_id,
        };
        if let Some(placed) = self.placements.borrow().get(store_id) {
            return Ok(VaultPlacement::Filed(placed.clone()));
        }
        let placement = VaultPlacement::of(store_id, self.vault_namespaces(store_id).await?)?;
        if let VaultPlacement::Filed(placed) = &placement {
            self.remember(placed);
        }
        Ok(placement)
    }

    /// A manager publication follows the same operation's authenticated
    /// discovery. An unfiled vault is placed by its writer, then the adapter
    /// checks that the provider still permits creation in this namespace.
    pub(in crate::manager) fn observed_placement(
        &self,
        location: &EventLogLocation,
    ) -> VaultPlacement {
        match location {
            EventLogLocation::Keyring(id) => {
                VaultPlacement::Filed(PlacedNamespace::from(id.clone()))
            }
            EventLogLocation::Vault(id) => self
                .placements
                .borrow()
                .get(id)
                .cloned()
                .map_or(VaultPlacement::Unfiled, VaultPlacement::Filed),
        }
    }

    /// Remember the folder a vault is filed under here.
    pub(in crate::manager) fn remember(&self, placed: &PlacedNamespace) {
        if let EventLogLocation::Vault(store_id) = placed.location() {
            self.placements
                .borrow_mut()
                .insert(store_id.clone(), placed.clone());
        }
    }

    /// The store of one placed namespace at this provider.
    pub(in crate::manager) async fn event_store<'a>(
        &'a self,
        placed: &'a PlacedNamespace,
    ) -> Result<RemoteEventStore<'a>, NookError> {
        Ok(match &self.provider {
            RemoteProvider::Github(github) => RemoteEventStore::Github(github.store(placed)),
            RemoteProvider::GoogleDrive(drive) => RemoteEventStore::GoogleDrive(DriveEventStore {
                token: &drive.token,
                target: drive.namespace_folder(placed).await?,
            }),
            RemoteProvider::ICloud(icloud) => RemoteEventStore::ICloud(ICloudEventStore {
                web_auth_token: &icloud.token,
                target: &icloud.share,
                placed,
            }),
            RemoteProvider::S3(s3) => RemoteEventStore::S3(S3EventStore {
                storage: S3Storage {
                    connection: &s3.connection,
                },
                placed,
            }),
        })
    }
}

impl PreparedGoogleDrive {
    /// The Drive folder of one namespace: remembered, or resolved (and
    /// created when absent) under the root, then remembered.
    async fn namespace_folder(
        &self,
        placed: &PlacedNamespace,
    ) -> Result<ResolvedDriveFolder, NookError> {
        if let Some(folder) = self.folders.borrow().get(placed) {
            return Ok(folder.clone());
        }
        let folder = DriveNamespace {
            token: &self.token,
            parent: &self.root,
            placed,
        }
        .resolve()
        .await?;
        self.folders
            .borrow_mut()
            .insert(placed.clone(), folder.clone());
        Ok(folder)
    }
}

#[cfg(test)]
impl PreparedProvider {
    /// A prepared GitHub repository, as `prepare` builds it after GitHub
    /// named the owner.
    pub(in crate::manager) fn github_fixture(
        token: &str,
        repository: &str,
    ) -> Result<Self, ValidationError> {
        Ok(Self::from(RemoteProvider::Github(PreparedGithub {
            account: Sha256Hex::from_bytes(b"test-github-principal"),
            token: ProviderSecretText::try_from(token.to_owned())?,
            repository: GithubRepositoryPath(repository.to_owned()),
        })))
    }

    /// A prepared Google Drive Nook root.
    pub(in crate::manager) fn drive_fixture(
        token: &str,
        root: &str,
    ) -> Result<Self, ValidationError> {
        Ok(Self::from(RemoteProvider::GoogleDrive(
            PreparedGoogleDrive {
                account: Sha256Hex::from_bytes(b"fixture Drive account"),
                token: ProviderSecretText::try_from(token.to_owned())?,
                root: DriveEventParent::shared_folder_id(root),
                folders: RefCell::default(),
            },
        )))
    }
}

#[cfg(test)]
impl From<S3Connection> for PreparedProvider {
    fn from(connection: S3Connection) -> Self {
        Self::from(RemoteProvider::S3(PreparedS3 { connection }))
    }
}

#[cfg(test)]
impl From<&str> for ProviderCacheRef {
    /// A cache name a test owns, so its outbox rows stay its own.
    fn from(name: &str) -> Self {
        Self(name.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn each_prepared_provider_reads_as_its_own_location() -> anyhow::Result<()> {
        let github = PreparedProvider::github_fixture("github-token", "Owner/Repo")?;
        let drive = PreparedProvider::drive_fixture("drive-token", "root-folder")?;
        let s3 = PreparedProvider::from(WasmFixture::s3_connection()?);
        let PreparedProvider::Remote(github) = &github else {
            anyhow::bail!("a GitHub fixture is remote");
        };
        let expected_token = ProviderSecretText::try_from("github-token".to_owned())?;
        assert!(matches!(
            OpenedLocation::from(github),
            OpenedLocation::Github(repo) if repo == GitHubRepository::prepared(&expected_token, "Owner/Repo")
        ));
        assert_eq!(
            ProviderCacheRef::from(github),
            ProviderCacheRef::from("github:Owner/Repo:")
        );
        assert!(matches!(
            ProviderFloorRef::try_from(github),
            Ok(ProviderFloorRef { target }) if target == "github:owner/repo:"
        ));
        let PreparedProvider::Remote(drive) = &drive else {
            anyhow::bail!("a Drive fixture is remote");
        };
        assert!(matches!(
            OpenedLocation::from(drive),
            OpenedLocation::GoogleDrive(DriveVaultListing { root: Cow::Borrowed(root), .. })
                if root == &DriveEventParent::shared_folder_id("root-folder")
        ));
        let PreparedProvider::Remote(s3) = &s3 else {
            anyhow::bail!("an S3 fixture is remote");
        };
        assert!(matches!(OpenedLocation::from(s3), OpenedLocation::S3(_)));
        assert!(matches!(
            ProviderFloorRef::try_from(s3),
            Err(NookError::Database(_))
        ));
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod drive_tests {
    use super::*;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use serde::Serialize;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Folder {
        id: &'static str,
        name: &'static str,
        mime_type: &'static str,
        created_time: &'static str,
    }

    #[derive(Serialize)]
    struct Listing {
        files: Vec<Folder>,
    }

    impl Listing {
        fn route(name: &'static str, ids: &[&'static str]) -> anyhow::Result<FetchRoute> {
            let files = ids
                .iter()
                .map(|&id| Folder {
                    id,
                    name,
                    mime_type: "application/vnd.google-apps.folder",
                    created_time: "2026-11-01T12:00:00Z",
                })
                .collect();
            Ok(FetchRoute::ok(
                "GET",
                "drive/v3/files?",
                &serde_json::to_string(&Self { files })?,
            ))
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
    async fn drive_placement_reuses_only_a_unique_folder_in_the_current_discovery()
    -> anyhow::Result<()> {
        const KEYRING: &str = "idn_abcdefghijk";
        const VAULT: &str = "store_abcdefghijk";
        let PreparedProvider::Remote(remote) =
            PreparedProvider::drive_fixture("drive-token", "root")?
        else {
            anyhow::bail!("expected Drive provider")
        };
        let location = EventLogLocation::Vault(StoreId::parse(VAULT)?);
        for id in ["original", "moved"] {
            remote.forget_placement(&location);
            let stub = FetchStub::install(vec![
                Listing::route(KEYRING, &["keyring"])?,
                Listing::route(VAULT, &[id])?,
            ])?;
            let VaultPlacement::Filed(placed) = remote.placement(&location).await? else {
                anyhow::bail!("expected filed vault")
            };
            let RemoteEventStore::GoogleDrive(store) = remote.event_store(&placed).await? else {
                anyhow::bail!("expected Drive event store")
            };
            assert_eq!(store.target.event_parent().folder_id, id);
            assert_eq!(store.target.placement(), &placed);
            assert_eq!(stub.calls().len(), 2);
        }
        for routes in [
            vec![
                Listing::route(KEYRING, &["one", "two"])?,
                Listing::route(VAULT, &["first"])?,
                Listing::route(VAULT, &[])?,
            ],
            vec![
                Listing::route(KEYRING, &["keyring"])?,
                Listing::route(VAULT, &["one", "two"])?,
            ],
        ] {
            remote.forget_placement(&location);
            let _stub = FetchStub::install(routes)?;
            assert!(remote.placement(&location).await.is_err());
            assert_eq!(
                remote.observed_placement(&location),
                VaultPlacement::Unfiled
            );
        }
        Ok(())
    }
}
