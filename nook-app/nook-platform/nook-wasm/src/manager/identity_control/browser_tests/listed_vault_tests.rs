use super::*;

#[wasm_bindgen_test]
async fn listed_vault_opens_an_identity_grant_before_individual_enrollment() -> anyhow::Result<()> {
    use crate::storage::local_folder::{LocalFolderEventWrite, LocalFolderHandles};
    use nook_core::{PlacedNamespace, StoreId, VaultEvent};

    let mut founder = Founder::new("listed founder").await?;
    Founder::js(founder.manager.ensure_identity_control_log().await)?;
    Founder::js(
        founder
            .manager
            .reconcile_open_vault_with_identity_log()
            .await,
    )?;
    let id = IdentityId::parse(&founder.snapshot().await?.identity_id)?;
    let store_id = StoreId::parse(&founder.store_id())?;
    let records = founder
        .manager
        .export_event_log_records()
        .await?
        .into_iter()
        .map(|r| {
            Ok(LocalFolderEventWrite {
                event_id: r.event_id,
                content: String::from_utf8(
                    VaultEvent::serialize_event_storage_yaml(&r.event)?.into(),
                )?,
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let invite = founder.issue_code(&id).await?;
    let mut joining = Joiner::fresh_manager_at(&id).await?;
    Founder::js(
        joining
            .join_identity_with_invite(
                invite,
                INVITE_PASSPHRASE.to_owned(),
                &StorageConnection::Local.encode()?,
            )
            .await,
    )?;
    let joined = joining.unlocked_app_key()?;
    let state = IdentityControlState::project(&NookDatabase::load_identity_log(&id).await?)?;
    let vault = state
        .vault(&store_id)
        .ok_or_else(|| anyhow::anyhow!("missing registered vault"))?;
    assert!(matches!(
        vault.current_dek_for(joined.app_id()),
        nook_core::IdentityVaultDekLookup::Granted(_)
    ));
    assert!(
        NookDatabase::load_local_event_store(store_id.as_str())
            .await?
            .event_ids()
            .is_empty()
    );
    let handles = LocalFolderHandles::current();
    let folder = format!("listed-keyring-{}", id.as_str());
    handles.register_private_folder(&folder).await?;
    let opened = handles.open_folder(&folder).await?;
    opened
        .write_events(
            &PlacedNamespace::vault(id.clone(), store_id.clone()),
            &records,
        )
        .await?;
    let source = crate::NookRemoteSource::LocalFolder {
        handle_id: folder.clone().try_into()?,
    }
    .encode()?;
    // Vault bytes alone do not grant this participant access.
    assert!(
        joining
            .open_listed_vault(&source, store_id.as_str(), 20)
            .await
            .is_err()
    );
    assert!(
        NookDatabase::load_local_event_store(store_id.as_str())
            .await?
            .event_ids()
            .is_empty()
    );
    handles
        .write_identity_log(
            &folder,
            &id,
            &NookDatabase::load_identity_log(&id)
                .await?
                .storage_bytes()?,
        )
        .await?;
    Founder::js(
        joining
            .open_listed_vault(&source, store_id.as_str(), 20)
            .await,
    )?;
    assert_eq!(joining.vault.store_id, store_id.as_str());
    let graph = NookDatabase::load_local_event_store(store_id.as_str())
        .await?
        .load_graph(store_id.as_str())?;
    assert!(
        graph
            .authorized_roster()?
            .members
            .iter()
            .any(|m| &m.device_id == joined.app_id())
    );
    Ok(())
}
