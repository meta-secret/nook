use super::super::QueuedVaultEvent;
use super::*;
use crate::EventDbRemoveOutboxEntry;
use crate::manager::{OutboxTarget, ProviderCacheRef, SyncOutbox};
use nook_core::{
    AppKey, IsoTimestamp, SigningIdentity, VaultEvent, VaultEventBody, VaultEventSchemaVersion,
    VaultMetaState, VaultOperation,
};
use wasm_bindgen_test::wasm_bindgen_test;

#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: test fixture constructs a signed event for provider export coverage"
    )
)]
pub(super) fn event_fixture() -> anyhow::Result<(EventId, EventStorageBytes, VaultEvent)> {
    let signing = SigningIdentity::generate()?.0;
    let event = VaultEvent::sign(
        VaultEventBody {
            schema_version: VaultEventSchemaVersion::CURRENT,
            store_id: nook_core::StoreId::parse("store_testtoken11")?,
            actor_id: signing.actor_id()?,
            actor_signing_public_key: (&signing).into(),
            parents: Vec::new(),
            created_at: IsoTimestamp::parse("2026-08-15T00:00:00Z")?,
            key_epoch: EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?,
            operations: vec![VaultOperation::VaultCleared],
        },
        signing.signing_key(),
    )?;
    let event_id = event.id()?;
    let bytes = VaultEvent::serialize_event_storage_yaml(&event)?;
    Ok((event_id, bytes, event))
}

#[test]
fn projected_epoch_keys_use_the_current_auth_envelopes() -> anyhow::Result<()> {
    let identity = AppKey::generate();
    let keys = nook_core::VaultKeys::generate()?;
    let auth = identity.auth_record(&keys.secrets_key, &keys.members_key)?;
    let meta = VaultMetaState::try_from([auth].as_slice())?;

    let resolved = NookVaultManager::projected_epoch_keys(&meta, &identity)?;

    assert_eq!(resolved, keys);
    Ok(())
}

#[test]
fn another_vaults_events_in_the_folder_stop_sync_with_their_message() -> anyhow::Result<()> {
    for classification in [
        RemoteEventLogClassification::DifferentStore {
            local_store_id: StoreId::parse("store_local123450")?.into(),
            remote_store_id: StoreId::parse("store_remote12340")?,
        },
        RemoteEventLogClassification::MultipleStores {
            store_ids: vec![
                StoreId::parse("store_first123400")?,
                StoreId::parse("store_second12000")?,
            ],
        },
    ] {
        let Err(error) = AdmittedFolder::try_from(&classification) else {
            anyhow::bail!("another vault's events must stop sync");
        };
        assert!(matches!(
            error,
            NookError::Refusal(nook_core::Refusal::VaultFolderHoldsAnotherVault)
        ));
        assert_eq!(
            nook_core::NookFailure::from(&error),
            nook_core::NookFailure::Refusal(nook_core::Refusal::VaultFolderHoldsAnotherVault)
        );
    }
    Ok(())
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
fn remote_union_rejects_another_signed_store_and_mismatched_id() -> anyhow::Result<()> {
    let (id, bytes, _) = event_fixture()?;
    let signed = [(id, bytes.clone())];
    let forged = [(EventId::from_sha256_hex(&"00".repeat(32))?, bytes)];
    for selected in ["store_local12345", "store_local123450"] {
        let active = RemoteStoreIdentity::Identified(selected);
        let classification = RemoteEventBatch::from(signed.as_slice()).classify(active)?;
        assert!(matches!(
            classification,
            RemoteEventLogClassification::DifferentStore { .. }
        ));
        assert!(matches!(
            AdmittedFolder::try_from(&classification),
            Err(NookError::Refusal(
                nook_core::Refusal::VaultFolderHoldsAnotherVault
            ))
        ));
        assert!(matches!(
            RemoteEventBatch::from(forged.as_slice()).classify(active),
            Err(EventError::RemoteEventIdMismatch { .. })
        ));
    }
    Ok(())
}

#[test]
fn empty_and_same_store_classifications_sync_on() -> anyhow::Result<()> {
    for classification in [
        RemoteEventLogClassification::Empty,
        RemoteEventLogClassification::SameStore {
            store_id: StoreId::parse("store_same1234500")?,
        },
    ] {
        AdmittedFolder::try_from(&classification)?;
    }
    Ok(())
}

#[test]
fn external_event_writes_preserve_signed_bytes_and_reject_a_mismatched_id() -> anyhow::Result<()> {
    let (event_id, bytes, event) = event_fixture()?;
    let write = LocalEventWrite::try_from(ExternalEventLogRecord {
        event_id: event_id.to_string(),
        event,
    })?;
    assert_eq!(write.event_id, event_id);
    assert_eq!(write.bytes, bytes);

    let (_, _, other_event) = event_fixture()?;
    assert!(matches!(
        LocalEventWrite::try_from(ExternalEventLogRecord {
            event_id: event_id.to_string(),
            event: other_event,
        }),
        Err(nook_core::VaultError::Event(
            EventError::EventStoreIdMismatch { .. }
        ))
    ));
    Ok(())
}

#[test]
fn event_export_round_trips_content_addressed_records() -> anyhow::Result<()> {
    let (event_id, bytes, event) = event_fixture()?;
    let mut store = nook_core::LocalEventStore::new();
    store = store.put_event(nook_core::LocalEventWrite {
        event_id: event_id.clone(),
        bytes,
    });

    let records = NookVaultManager::export_event_records_from_store(&store)?;

    assert_eq!(records.len(), 1);
    let record = records
        .first()
        .ok_or_else(|| anyhow::anyhow!("exported event record must be present"))?;
    assert_eq!(record.event_id, event_id.as_str());
    assert_eq!(record.event.id()?, event.id()?);
    Ok(())
}

#[test]
fn event_export_rejects_corrupt_local_bytes() -> anyhow::Result<()> {
    let event_id = EventId::parse(&format!("sha256u:{}", "E".repeat(43)))?;
    let mut store = nook_core::LocalEventStore::new();
    store = store.put_event(nook_core::LocalEventWrite {
        event_id,
        bytes: b"corrupt event bytes".to_vec().into(),
    });

    assert!(NookVaultManager::export_event_records_from_store(&store).is_err());
    Ok(())
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
fn wasm_projected_epoch_keys_reject_an_unknown_device() {
    let identity = AppKey::generate();
    assert!(
        matches!(
            NookVaultManager::projected_epoch_keys(&VaultMetaState::default(), &identity),
            Err(NookError::Precondition(
                nook_core::EnginePrecondition::SecurityEpochUnauthorized
            ))
        ),
        "missing auth envelope must fail closed"
    );
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
async fn wasm_before_genesis_projection_is_a_safe_noop() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager.vault.store_id = "store_projection_noop".to_owned();
    manager
        .persist_projected_key_epoch(&nook_core::VaultProjection::default())
        .await?;
    assert_eq!(
        manager.event_log.key_epoch,
        crate::storage::event_db::StoredKeyEpoch::NotRecorded
    );
    Ok(())
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
async fn wasm_current_projection_persists_its_key_epoch() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager.vault.store_id = format!("store_sync_epoch_{}", nook_core::StoreId::generate()?);
    let epoch = EventId::parse(&format!("sha256u:{}", "E".repeat(43)))?;
    let projection = nook_core::VaultProjection {
        epoch: ProjectionEpoch::Current(nook_core::KeyEpoch(epoch.clone())),
        ..Default::default()
    };

    manager.persist_projected_key_epoch(&projection).await?;

    assert_eq!(
        manager.event_log.key_epoch,
        crate::storage::event_db::StoredKeyEpoch::Recorded(epoch)
    );
    Ok(())
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
async fn wasm_adopting_the_active_epoch_is_idempotent_when_unlocked() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    let keys = nook_core::VaultKeys::generate()?;
    let epoch = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
    let previous = crate::storage::event_db::StoredKeyEpoch::Recorded(epoch.clone());
    manager.event_log.key_epoch = previous.clone();
    manager.vault.crypto = VaultCryptoState::try_from(keys)?;
    let projection = nook_core::VaultProjection {
        epoch: ProjectionEpoch::Current(nook_core::KeyEpoch(epoch)),
        ..Default::default()
    };

    manager.adopt_projected_security_epoch(&projection).await?;

    assert!(manager.vault.crypto.is_unlocked());
    assert_eq!(manager.event_log.key_epoch, previous);
    Ok(())
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
async fn wasm_sentinel_epoch_adoption_fails_closed_before_key_lookup() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager.vault.architecture.vault_type = VaultType::Sentinel;
    manager.apply_vault_keys(nook_core::VaultKeys::generate()?)?;
    let epoch = EventId::parse(&format!("sha256u:{}", "E".repeat(43)))?;
    let projection = nook_core::VaultProjection {
        epoch: ProjectionEpoch::Current(nook_core::KeyEpoch(epoch)),
        ..Default::default()
    };

    let Err(error) = manager.adopt_projected_security_epoch(&projection).await else {
        anyhow::bail!("sentinel adoption requires the ceremony");
    };

    assert!(matches!(
        error,
        NookError::MultiDevice(MultiDeviceError::SentinelCeremonyRequired)
    ));

    assert!(manager.vault.crypto.keys().is_err());
    assert!(!manager.vault.crypto.is_unlocked());
    Ok(())
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
async fn local_outbox_queue_is_noop_without_a_provider_and_persists_with_one() -> anyhow::Result<()>
{
    let mut manager = NookVaultManager::new();
    let (event_id, bytes, _) = event_fixture()?;

    manager
        .queue_event_outbox_for_current_provider(QueuedVaultEvent {
            event_id: &event_id,
            bytes: &b"no provider".to_vec().into(),
        })
        .await?;
    manager.sync_outbox = SyncOutbox::Bound(OutboxTarget {
        provider: ProviderCacheRef::from("local-outbox-test"),
        connection: nook_core::StorageConnection::Local,
    });
    let rejected = manager
        .queue_event_outbox_for_current_provider(QueuedVaultEvent {
            event_id: &event_id,
            bytes: &b"queued".to_vec().into(),
        })
        .await;
    assert!(matches!(
        rejected,
        Err(error @ NookError::Storage(crate::storage::StorageError::StoredEvent(_)))
        if error.to_string() == "Serialization error: Invalid stored vault event"
    ));
    assert!(
        NookDatabase::load_outbox("local-outbox-test")
            .await?
            .is_empty()
    );

    manager
        .queue_event_outbox_for_current_provider(QueuedVaultEvent {
            event_id: &event_id,
            bytes: &bytes,
        })
        .await?;
    assert_eq!(
        NookDatabase::load_outbox("local-outbox-test").await?,
        vec![(event_id.clone(), bytes)]
    );
    NookDatabase::remove_outbox_entry(EventDbRemoveOutboxEntry {
        provider_id: "local-outbox-test",
        event_id: &event_id,
    })
    .await?;
    assert!(
        NookDatabase::load_outbox("local-outbox-test")
            .await?
            .is_empty()
    );
    Ok(())
}
