use super::*;
use crate::storage::local_folder::{LocalFolderEventWrite, LocalFolderHandles};
use crate::{NookRemoteSource, TypedOutput};
use nook_core::{PlacedNamespace, VaultEvent};

impl ImportFixture {
    /// Place the same genuine signed bytes under an explicit folder namespace.
    pub(super) async fn listed_source(
        &self,
        filed_as: &StoreId,
    ) -> anyhow::Result<NookRemoteSource> {
        let identity = IdentityId::generate()?;
        let id = format!("listed-{}", identity.as_str());
        let handles = LocalFolderHandles::current();
        handles.register_private_folder(&id).await?;
        self.file_at(&id, identity, filed_as).await?;
        Ok(NookRemoteSource::LocalFolder {
            handle_id: id.try_into()?,
        })
    }

    async fn file_at(
        &self,
        folder_id: &str,
        identity: IdentityId,
        filed_as: &StoreId,
    ) -> anyhow::Result<()> {
        let records = self
            .records
            .iter()
            .map(|r| {
                let bytes = VaultEvent::serialize_event_storage_yaml(&r.event)?;
                Ok(LocalFolderEventWrite {
                    event_id: r.event_id.clone(),
                    content: String::from_utf8(bytes.into())?,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        LocalFolderHandles::current()
            .open_folder(folder_id)
            .await?
            .write_events(
                &PlacedNamespace::vault(identity, filed_as.clone()),
                &records,
            )
            .await?;
        Ok(())
    }
}

#[wasm_bindgen_test]
async fn listed_vault_opens_only_the_selected_stores_signed_grant() -> anyhow::Result<()> {
    let fixture = import_fixture(false).await?;
    let target = StoreId::parse(&fixture.store_id)?;
    let source = fixture.listed_source(&target).await?.encode()?;
    let other = StoreId::generate()?;
    let mismatched = fixture.listed_source(&other).await?.encode()?;
    let (mut manager, previous) = replacement_manager(&fixture).await?;
    manager.application = VaultApplication::Simple;
    NookDatabase::remove_local_vault(target.as_str()).await?;
    let directory = NookDatabase::load_identity_directory().await?;
    assert!(
        manager
            .open_listed_vault(&source, other.as_str(), 20)
            .await
            .is_err()
    );
    assert!(
        manager
            .open_listed_vault(&mismatched, other.as_str(), 20)
            .await
            .is_err()
    );
    let duplicate = fixture.listed_source(&target).await?;
    let NookRemoteSource::LocalFolder { handle_id } = &duplicate else {
        anyhow::bail!("expected a folder");
    };
    fixture
        .file_at(handle_id.as_str(), IdentityId::generate()?, &target)
        .await?;
    assert!(
        manager
            .open_listed_vault(&duplicate.encode()?, target.as_str(), 20)
            .await
            .is_err()
    );
    assert_rollback(&manager, &previous).await?;
    assert!(
        NookDatabase::load_local_event_store(other.as_str())
            .await?
            .event_ids()
            .is_empty()
    );

    let page = manager
        .open_listed_vault(&source, target.as_str(), 20)
        .await
        .map_err(|error| anyhow::anyhow!("open signed device grant: {error:?}"))?;
    assert_eq!(page.total(), 0);
    assert_eq!(manager.vault.store_id, target.as_str());
    assert!(manager.vault.crypto.is_unlocked());
    assert_eq!(
        NookDatabase::get_active_vault_id().await?,
        ActiveVaultScope::StoreId(target.to_string())
    );
    assert_eq!(NookDatabase::load_identity_directory().await?, directory);
    assert!(
        !NookDatabase::load_local_event_store(target.as_str())
            .await?
            .event_ids()
            .is_empty()
    );
    Ok(())
}

#[wasm_bindgen_test]
async fn listed_vault_unrelated_device_cannot_mint_a_signer_or_cache_the_vault()
-> anyhow::Result<()> {
    let fixture = import_fixture(false).await?;
    let target = StoreId::parse(&fixture.store_id)?;
    let source = fixture.listed_source(&target).await?.encode()?;
    let (mut manager, previous) = replacement_manager(&fixture).await?;
    NookDatabase::remove_local_vault(target.as_str()).await?;
    let unrelated = DeviceIdentity::generate()?;
    manager.use_unlocked_app_key(&unrelated, Default::default());
    assert!(matches!(
        NookDatabase::load_signing_seed().await?,
        StoredSigningSeed::Missing
    ));
    for key in [
        nook_core::DeviceSigningPublicKey::Unavailable,
        SigningIdentity::generate()?.0.public_key(),
    ] {
        manager.event_log.signing_public_key = key.clone();
        assert!(
            manager
                .open_listed_vault(&source, target.as_str(), 20)
                .await
                .is_err()
        );
        assert_eq!(manager.vault.store_id, previous);
        assert_eq!(manager.event_log.signing_public_key, key);
        assert_eq!(
            NookDatabase::get_active_vault_id().await?,
            ActiveVaultScope::StoreId(previous.clone())
        );
        assert!(matches!(
            NookDatabase::load_signing_seed().await?,
            StoredSigningSeed::Missing
        ));
        assert!(
            NookDatabase::load_local_event_store(target.as_str())
                .await?
                .event_ids()
                .is_empty()
        );
    }
    Ok(())
}
