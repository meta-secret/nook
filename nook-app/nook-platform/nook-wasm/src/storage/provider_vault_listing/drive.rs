//! Bind a Drive vault observation to the exact files used to inspect access.
use super::{
    DirectLog, DriveEventStore, DriveVaultListing, ListedNamespaceFolder, ListedVault, NookError,
    ObservedVault, ProviderVaultObservation,
};

impl DriveVaultListing<'_> {
    /// A vault folder, by when Drive created it and each of its event files.
    pub(super) async fn observe_vault(
        &self,
        vault: ListedVault<ListedNamespaceFolder>,
    ) -> Result<ObservedVault<'_>, NookError> {
        let ListedVault {
            store_id,
            namespace: folder,
        } = vault;
        let listing = DriveEventStore {
            token: self.token,
            target: folder.target.clone(),
        }
        .vault_event_listing()
        .await?;
        let observation = ProviderVaultObservation {
            store_id,
            keyring: folder.target.placement().keyring().clone(),
            namespace_created: (&folder.created).try_into()?,
            events: listing.times(self.floor(folder.target.placement())).await?,
        };
        Ok(ObservedVault {
            observation,
            read: Box::pin(async move {
                let store = DriveEventStore {
                    token: self.token,
                    target: folder.target,
                };
                let events = listing.read(&store).await?;
                self.admit_events(DirectLog {
                    placed: store.target.placement(),
                    events: &events,
                })
                .await?;
                Ok(events)
            }),
        })
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::super::{ProviderLocation, UnheldVault, VaultInspection};
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::drive_namespace::DriveFolderFixture;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use nook_core::{
        AppKey, DriveEventParent, DriveRequest, EventId, InspectedVaults, KeyringId, ListingAppKey,
        ListingKeyring, ListingLocalKeyring, MemberLabel, PlacedNamespace, ProviderFailure,
        ProviderFailureCause, ProviderRequest, ProviderSecretText, SigningIdentity, StatusMeaning,
        StoreId, VaultEvent, VaultEventBody, VaultOperation,
    };
    use serde::Serialize;
    use std::borrow::Cow;
    use std::collections::BTreeSet;
    use std::str;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Serialize)]
    struct Properties<'a> {
        event_id: &'a EventId,
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct File<'a> {
        id: String,
        name: String,
        app_properties: Properties<'a>,
        created_time: &'static str,
    }

    #[derive(Serialize)]
    struct Page<'a> {
        files: [File<'a>; 2],
    }

    impl<'a> From<&'a EventId> for File<'a> {
        fn from(event: &'a EventId) -> Self {
            Self {
                id: format!("copy-{}", event.encoded_digest()),
                name: format!("{}.yaml", event.encoded_digest()),
                app_properties: Properties { event_id: event },
                created_time: "2026-10-12T00:00:00Z",
            }
        }
    }
    impl File<'_> {
        fn media_url(&self) -> String {
            format!(
                "https://www.googleapis.com/drive/v3/files/{}?alt=media",
                self.id
            )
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
    async fn drive_requires_the_observed_signed_tip_only_with_an_app_key() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("fixture".to_owned())?;
        let listing = DriveVaultListing {
            token: &token,
            root: Cow::Owned(DriveEventParent::parse_folder_id(&format!(
                "root-{}",
                StoreId::generate()?
            ))?),
        };
        let genesis = EventFixture::new()?;
        let app = AppKey::generate()?;
        let (joiner, _) = SigningIdentity::generate()?;
        let tip = VaultEvent::sign(
            VaultEventBody {
                actor_id: joiner.actor_id()?,
                actor_signing_public_key: (&joiner).into(),
                parents: vec![genesis.event_id.clone()],
                operations: vec![VaultOperation::JoinRequested {
                    device_id: app.app_id().clone(),
                    encryption_public_key: app.public_key().clone(),
                    signing_public_key: (&joiner).into(),
                    label: MemberLabel::from(String::new()),
                }],
                ..genesis.event.body.clone()
            },
            joiner.signing_key(),
        )?;
        let tip_id = tip.id()?;
        let files = [File::from(&genesis.event_id), File::from(&tip_id)];
        let [ancestor_url, tip_url] = files.each_ref().map(File::media_url);
        let page = serde_json::to_string(&Page { files })?;
        let stub = FetchStub::install(vec![
            FetchRoute::ok("GET", "observed-vault", &page),
            FetchRoute::ok("GET", "observed-vault", &page),
            FetchRoute::ok("GET", &ancestor_url, str::from_utf8(&genesis.bytes)?),
            FetchRoute::failing("GET", &tip_url, 404),
        ])?;
        let store_id = genesis.event.body.store_id.clone();
        let placed = PlacedNamespace::vault(KeyringId::generate()?, store_id.clone());
        let vault = || -> anyhow::Result<_> {
            Ok(ListedVault {
                store_id: store_id.clone(),
                namespace: ListedNamespaceFolder {
                    target: DriveFolderFixture {
                        root: &listing.root,
                        placed: &placed,
                        folder: "observed-vault",
                    }
                    .into(),
                    created: serde_json::from_str(r#""2026-10-12T00:00:00Z""#)?,
                },
            })
        };
        let observed = listing.observation(vault()?).await?;
        assert_eq!(observed.observation.events.len(), 2);
        let unchecked = listing
            .inspect_vaults(VaultInspection {
                unheld: vec![UnheldVault {
                    store_id: observed.observation.store_id,
                    read: observed.read,
                }],
                this_browser: &ListingKeyring::NoKeyringInUse,
            })
            .await?;
        assert!(matches!(unchecked, InspectedVaults::NoKeyringInUse));
        assert_eq!(stub.calls().len(), 1);

        let observed = listing.observation(vault()?).await?;
        let checked = listing
            .inspect_vaults(VaultInspection {
                unheld: vec![UnheldVault {
                    store_id: observed.observation.store_id,
                    read: observed.read,
                }],
                this_browser: &ListingKeyring::InUse(ListingAppKey {
                    app_id: app.app_id().clone(),
                    keyring_id: KeyringId::generate()?,
                    local: ListingLocalKeyring::Fresh,
                }),
            })
            .await;
        assert!(matches!(
            checked,
            Err(NookError::Provider(ProviderFailure {
                request: ProviderRequest::GoogleDrive(DriveRequest::EventRead),
                cause: ProviderFailureCause::Answered(answer),
            })) if StatusMeaning::from(answer) == StatusMeaning::NotFound
        ));
        let calls = stub.calls();
        assert_eq!(calls.len(), 4);
        assert!(calls.contains(&format!("GET {ancestor_url}")));
        assert!(calls.contains(&format!("GET {tip_url}")));
        // A valid ancestor is insufficient to admit a partial first read.
        listing.floor(&placed).check(&BTreeSet::new()).await?;
        Ok(())
    }
}
