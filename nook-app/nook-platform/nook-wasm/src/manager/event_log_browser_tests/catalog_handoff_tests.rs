use super::*;
use crate::TypedInput;
use crate::manager::NookExternalEventLogRecords;
use crate::manager::search_catalog::extension_hint::{
    NookEncryptedSearchCatalogHint, NookExtensionLocalEventLogUpdate,
};
use crate::storage::event_db::{RemoteEventUnion, VaultEventPersistence};
use crate::test_fixtures::FixtureFailure;
use anyhow::Context as _;
use nook_core::{
    AuthEnvelopes, DeviceSigningPublicKey, MemberLabel, SearchCatalogHintAdmitRequest,
    SearchCatalogHintContext, SignedSearchCatalogHint, VaultEvent, VaultEventBody,
    VaultEventSchemaVersion,
};
use tsify::Ts;

struct CatalogPairingFixture {
    device: AppKey,
    signing_key: DeviceSigningPublicKey,
    approval: VaultOperation,
}

impl CatalogPairingFixture {
    async fn new(publisher: &NookVaultManager) -> anyhow::Result<Self> {
        let mut extension = NookVaultManager::new();
        extension.application = VaultApplication::Extension;
        extension
            .begin_local_keyring_creation("Synthetic extension")
            .await
            .map_err(FixtureFailure::from)
            .context("begin independent extension keyring")?;
        extension
            .protect_passkey_fixture()
            .await
            .map_err(FixtureFailure::from)
            .context("protect independent extension keyring")?;
        let device = extension.device_identity()?;
        let signing_key =
            nook_core::DeviceSigningPublicKey::from(&extension.ensure_signing_identity().await?);
        let keys = publisher.vault.crypto.keys()?;
        let auth = device.auth_record(&keys.secrets_key, &keys.members_key)?;
        let envelopes = AuthEnvelopes::parse(auth.value.as_str())?;
        let approval = VaultOperation::JoinApproved {
            device_id: device.app_id().clone(),
            encryption_public_key: device.public_key(),
            signing_public_key: signing_key.clone(),
            label: MemberLabel::from("Synthetic extension".to_owned()),
            secrets_key_ciphertext: envelopes.secrets_key,
            members_key_ciphertext: envelopes.members_key,
        };
        Ok(Self {
            device,
            signing_key,
            approval,
        })
    }

    async fn fork_labels(
        &self,
        owner: &mut NookVaultManager,
    ) -> anyhow::Result<[nook_core::EventId; 2]> {
        let identity = owner.device_identity()?;
        let approval = owner
            .append_vault_operations(vec![self.approval.clone()])
            .await?;
        let epoch = owner.ensure_key_epoch().await?;
        let incoming = owner
            .build_vault_operations_event(
                vec![VaultOperation::MemberRenamed {
                    device_id: identity.app_id().clone(),
                    label: MemberLabel::from("Merged owner".to_owned()),
                }],
                vec![approval],
                epoch,
            )
            .await?;
        let local = owner
            .append_vault_operations(vec![VaultOperation::MemberRenamed {
                device_id: self.device.app_id().clone(),
                label: MemberLabel::from("Other branch".to_owned()),
            }])
            .await?;
        let remote = incoming.event.id()?;
        let (heads, _) = VaultEventPersistence::from(owner.vault.store_id.as_str())
            .union_remote(RemoteEventUnion {
                events: &[(remote.clone(), incoming.bytes.into())],
            })
            .await?;
        assert_eq!(heads.len(), 2);
        Ok([local, remote])
    }

    async fn revoke(&self, owner: &mut NookVaultManager) -> anyhow::Result<()> {
        let expected = self.device.auth_id();
        let auth_id = WasmFixture::js(owner.list_vault_members())?
            .into_iter()
            .map(|member| member.auth_id())
            .find(|input| matches!(nook_core::AuthKeyId::parse(input), Ok(id) if id == expected))
            .ok_or_else(|| anyhow::anyhow!("missing paired device in the browser roster"))?;
        WasmFixture::js(owner.revoke_vault_member(auth_id).await)
    }

    fn receipt(&self, source: &ImportFixture) -> anyhow::Result<VaultEvent> {
        let [genesis] = source.records.as_slice() else {
            anyhow::bail!("expected the shared genesis before pairing");
        };
        Ok(VaultEvent::sign(
            VaultEventBody {
                schema_version: VaultEventSchemaVersion::CURRENT,
                store_id: StoreId::parse(&source.store_id)?,
                actor_id: source.signer.actor_id()?,
                actor_signing_public_key: (&source.signer).into(),
                parents: vec![genesis.event.id()?],
                created_at: IsoTimestamp::parse("2026-08-15T00:00:00Z")?,
                key_epoch: genesis.event.body.key_epoch.clone(),
                operations: vec![self.approval.clone()],
            },
            source.signer.signing_key(),
        )?)
    }

    fn select(self, fixture: &mut ImportFixture) {
        fixture.device_id = self.device.app_id().as_str().to_owned();
        fixture.device_secret = self.device.secret_string().into_inner().into();
        fixture.device_public_key = self.device.public_key();
        fixture.signing_public_key = self.signing_key;
    }
}

#[wasm_bindgen_test]
async fn valid_encrypted_catalog_survives_local_pairing_and_is_reused_after_open()
-> anyhow::Result<()> {
    const ORIGIN: &str = "https://catalog-positive.example";
    const USERNAME: &str = "synthetic-catalog-user";
    let mut fixture = import_fixture(false).await?;
    let (mut publisher, _) = replacement_manager(&fixture).await?;
    publisher
        .open_extension_passkey_vault_js(
            &fixture.store_id,
            &fixture.device_id,
            &String::from(fixture.device_public_key.clone()),
            fixture.signing_public_key.as_str(),
        )
        .await
        .map_err(FixtureFailure::from)
        .context("open source vault for catalog fixture")?;
    publisher.application = VaultApplication::Simple;
    let pairing = CatalogPairingFixture::new(&publisher).await?;
    let receipt = pairing.receipt(&fixture)?;
    publisher
        .append_vault_operations(vec![pairing.approval.clone()])
        .await?;
    let bitwarden = serde_json::json!({
        "encrypted": false,
        "folders": [],
        "items": [{
            "type": 1,
            "name": "Synthetic catalog login",
            "notes": "",
            "login": {
                "username": USERNAME,
                "password": "synthetic-catalog-password",
                "uris": [{"uri": ORIGIN}],
                "fido2Credentials": [],
            },
        }],
    });
    publisher
        .import_bitwarden_json(serde_json::to_string(&bitwarden)?, String::new())
        .await
        .map_err(FixtureFailure::from)
        .context("import synthetic catalog login")?;
    fixture.records = publisher
        .export_event_log_records()
        .await?
        .into_iter()
        .map(ExternalEventLogRecord::from)
        .collect();

    let hint = publisher
        .export_extension_search_catalog_hint_js(&fixture.store_id)
        .await
        .map_err(FixtureFailure::from)
        .context("export real encrypted catalog hint")?
        .decode()?;
    let NookEncryptedSearchCatalogHint::Sealed { encoded } = &hint else {
        anyhow::bail!("source did not produce a catalog hint");
    };
    let store_id = StoreId::parse(&fixture.store_id)?;
    let store = NookDatabase::load_local_event_store(store_id.as_str()).await?;
    let graph = store.load_graph(store_id.as_str())?;
    let admitted = SignedSearchCatalogHint::admit(SearchCatalogHintAdmitRequest {
        encoded,
        context: SearchCatalogHintContext {
            store_id: &store_id,
            graph: &graph,
        },
    })?;
    let [bucket] = admitted.as_slice() else {
        anyhow::bail!("one imported login must produce one encrypted bucket");
    };
    let expected = vec![(
        u8::from(bucket.bucket),
        bucket.ciphertext.as_str().to_owned(),
    )];
    assert!(
        NookDatabase::load_secret_search_catalog_buckets(store_id.as_str())
            .await?
            .is_empty()
    );
    let receipt_id = receipt.id()?;
    let receipt_bytes = VaultEvent::serialize_event_storage_yaml(&receipt)?;
    VaultEventPersistence::from(&store_id)
        .union_remote(RemoteEventUnion {
            events: &[(receipt_id, receipt_bytes.into())],
        })
        .await?;
    pairing.select(&mut fixture);

    let (mut receiver, _) = replacement_manager(&fixture).await?;
    receiver.lock_device_identity();
    let update = serde_json::json!({
        "vaultStoreId": fixture.store_id,
        "deviceId": fixture.device_id,
        "devicePublicKey": fixture.device_public_key,
        "deviceSigningPublicKey": fixture.signing_public_key,
        "catalogHint": hint,
    });
    let update = js_sys::JSON::parse(&serde_json::to_string(&update)?)
        .map_err(|_| anyhow::anyhow!("construct typed positive event update"))?;
    let update = NookExternalEventLogRecords(std::mem::take(&mut fixture.records))
        .with_local_update(&Ts::<NookExtensionLocalEventLogUpdate>::new_unchecked(
            update,
        ))
        .map_err(FixtureFailure::from)
        .context("prepare typed positive event update")?;
    let status = receiver
        .import_extension_local_event_log_update_js(update)
        .await
        .and_then(|status| status.to_object())
        .map_err(FixtureFailure::from)
        .context("accept signed event update with encrypted cache")?;
    let status: nook_core::ImportedExtensionEventLog =
        serde_wasm_bindgen::from_value(status.into()).map_err(crate::NookError::from)?;
    assert!(status.access_granted);
    assert_eq!(status.heads.len(), 2);
    assert!(NookDatabase::load_secret_search_catalog_buckets(store_id.as_str()).await? == expected);

    let (mut reader, _) = replacement_manager(&fixture).await?;
    reader
        .open_extension_passkey_vault_js(
            &fixture.store_id,
            &fixture.device_id,
            &String::from(fixture.device_public_key.clone()),
            fixture.signing_public_key.as_str(),
        )
        .await
        .map_err(FixtureFailure::from)
        .context("authorize a fresh extension reader")?;
    let accounts = reader
        .list_website_login_accounts(ORIGIN)
        .await
        .map_err(FixtureFailure::from)
        .context("match the imported synthetic login")?;
    let [account] = accounts.as_slice() else {
        anyhow::bail!("expected exactly one matched login");
    };
    assert_eq!(account.username(), USERNAME);
    // A fresh per-record rebuild would write a newly encrypted ciphertext.
    assert!(NookDatabase::load_secret_search_catalog_buckets(store_id.as_str()).await? == expected);
    Ok(())
}

#[wasm_bindgen_test]
async fn two_head_revocation_excludes_removed_grants_from_signed_checkpoint() -> anyhow::Result<()>
{
    use nook_core::{EventLookup, MemberLabelState, ResolveMemberRosterRequest, VaultMember};

    let mut owner = NookVaultManager::new();
    WasmFixture::js(owner.delete_local_browser_data().await)?;
    let identity = AppKey::generate();
    owner.protect_test_identity(&identity).await?;
    owner.initialize_genesis_vault(&identity)?;
    WasmFixture::js(owner.initialize_empty().await)?;
    let pairing = CatalogPairingFixture::new(&owner).await?;
    let revoked_id = pairing.device.auth_id();
    let [local, remote] = pairing.fork_labels(&mut owner).await?;

    pairing.revoke(&mut owner).await?;
    let store = NookDatabase::load_local_event_store_strict(&owner.vault.store_id).await?;
    let graph = store.load_graph(&owner.vault.store_id)?;
    let heads = graph.heads();
    let [head] = heads.as_slice() else {
        anyhow::bail!("expected one signed checkpoint");
    };
    let EventLookup::Recorded(checkpoint) = graph.get(head) else {
        anyhow::bail!("missing signed checkpoint");
    };
    assert_eq!(
        &checkpoint.validate_envelope(&StoreId::parse(&owner.vault.store_id)?)?,
        head
    );
    let [
        VaultOperation::EpochCheckpoint {
            rotated_meta_records,
            ..
        },
    ] = checkpoint.body.operations.as_slice()
    else {
        anyhow::bail!("expected checkpoint metadata");
    };
    assert_eq!(
        checkpoint.body.parents.as_slice(),
        std::slice::from_ref(&checkpoint.body.key_epoch)
    );
    let EventLookup::Recorded(trigger) = graph.get(&checkpoint.body.key_epoch) else {
        anyhow::bail!("missing revocation");
    };
    assert!(
        matches!(trigger.body.operations.as_slice(), [VaultOperation::DeviceRevoked { device_id }] if device_id == pairing.device.app_id())
    );
    let [parent] = trigger.body.parents.as_slice() else {
        anyhow::bail!("expected one merge parent");
    };
    let EventLookup::Recorded(merge) = graph.get(parent) else {
        anyhow::bail!("missing merge");
    };
    assert!(merge.body.operations.is_empty());
    assert_eq!(merge.body.parents.len(), 2);
    assert!(merge.body.parents.contains(&local) && merge.body.parents.contains(&remote));

    // Projection filters revoked members. Check the exact signed rows before any replay.
    let records = rotated_meta_records.records();
    let metadata = VaultMetaState::try_from(records)?;
    assert_eq!(records.len(), 2);
    assert!(!metadata.auth.contains_key(&revoked_id));
    assert!(!metadata.members.contains_key(&revoked_id));
    let keys = owner.vault.crypto.keys()?;
    let grant = metadata
        .auth
        .get(&identity.auth_id())
        .ok_or_else(|| anyhow::anyhow!("missing owner grant"))?;
    assert_eq!(
        identity.decrypt_envelope(&grant.secrets_key)?,
        keys.secrets_key
    );
    assert_eq!(
        identity.decrypt_envelope(&grant.members_key)?,
        keys.members_key
    );
    let roster = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
        records,
        members_key: &keys.members_key,
    })?;
    let [retained] = roster.as_slice() else {
        anyhow::bail!("expected only the retained member");
    };
    assert_eq!(&retained.device_id, identity.app_id());
    assert_eq!(
        retained.label,
        MemberLabelState::Named("Merged owner".to_owned())
    );
    WasmFixture::js(owner.delete_local_browser_data().await)?;
    Ok(())
}

#[wasm_bindgen_test]
async fn sole_head_revocation_preserves_a_concurrent_secret_in_the_signed_checkpoint()
-> anyhow::Result<()> {
    use nook_core::{EventLookup, SecretId, SecretType};

    let mut owner = NookVaultManager::new();
    WasmFixture::js(owner.delete_local_browser_data().await)?;
    let identity = AppKey::generate();
    owner.protect_test_identity(&identity).await?;
    owner.initialize_genesis_vault(&identity)?;
    WasmFixture::js(owner.initialize_empty().await)?;
    let pairing = CatalogPairingFixture::new(&owner).await?;
    let approval = owner
        .append_vault_operations(vec![pairing.approval.clone()])
        .await?;

    let mut writer = NookVaultManager::new();
    writer.set_test_app_key(&identity);
    WasmFixture::js(writer.begin_vault_session(&owner.vault.store_id))?;
    writer.apply_vault_keys(owner.vault.crypto.keys()?.clone())?;
    writer.apply_event_projection_to_session().await?;
    let secret_id = "secret_concurrent1".to_owned();
    let id = SecretId::parse(&secret_id)?;
    WasmFixture::js(
        writer
            .add_secret(
                secret_id,
                SecretType::SecureNote,
                "title: Concurrent note\nnote: Written in another tab\n".to_owned(),
            )
            .await,
    )?;

    // A head refresh alone leaves the owner's records stale.
    owner.load_event_heads().await?;
    let epoch = owner.ensure_key_epoch().await?;
    let heads = VaultEventPersistence::from(owner.vault.store_id.as_str())
        .strict_epoch_heads(&epoch)
        .await?;
    let [advanced] = heads.as_slice() else {
        anyhow::bail!("expected a single concurrent write");
    };
    assert_ne!(advanced, &approval);
    assert!(owner.event_log.observes(&heads));
    assert!(!owner.vault.meta.secrets.contains_key(&id));

    pairing.revoke(&mut owner).await?;
    let store = NookDatabase::load_local_event_store_strict(&owner.vault.store_id).await?;
    let graph = store.load_graph(&owner.vault.store_id)?;
    let heads = graph.heads();
    let [head] = heads.as_slice() else {
        anyhow::bail!("expected one signed checkpoint");
    };
    let EventLookup::Recorded(checkpoint) = graph.get(head) else {
        anyhow::bail!("missing signed checkpoint");
    };
    assert_eq!(
        &checkpoint.validate_envelope(&StoreId::parse(&owner.vault.store_id)?)?,
        head
    );
    let [VaultOperation::EpochCheckpoint { secrets, .. }] = checkpoint.body.operations.as_slice()
    else {
        anyhow::bail!("expected a rotated checkpoint");
    };
    let [retained] = secrets.as_slice() else {
        anyhow::bail!("expected the concurrently written secret");
    };
    assert_eq!(retained.id, id);
    let EventLookup::Recorded(trigger) = graph.get(&checkpoint.body.key_epoch) else {
        anyhow::bail!("missing revocation");
    };
    assert_eq!(
        trigger.body.parents.as_slice(),
        std::slice::from_ref(advanced)
    );
    WasmFixture::js(owner.delete_local_browser_data().await)?;
    Ok(())
}

#[wasm_bindgen_test]
async fn listed_vault_rejects_an_older_approved_cloud_copy_after_local_revocation()
-> anyhow::Result<()> {
    use crate::TypedOutput;
    let mut fixture = import_fixture(false).await?;
    let target = StoreId::parse(&fixture.store_id)?;
    let initial = fixture.listed_source(&target).await?.encode()?;
    let (mut owner, _) = replacement_manager(&fixture).await?;
    owner.application = VaultApplication::Simple;
    owner
        .open_listed_vault(&initial, target.as_str(), 20)
        .await
        .map_err(FixtureFailure::from)
        .context("open owner vault")?;
    let pairing = CatalogPairingFixture::new(&owner).await?;
    let auth_id = pairing.device.auth_id().to_string();
    let device_id = pairing.device.app_id().clone();
    let mut receiver = NookVaultManager::new();
    receiver.use_unlocked_app_key(&pairing.device, Default::default());
    receiver
        .begin_vault_session(target.as_str())
        .map_err(FixtureFailure::from)?;
    receiver
        .append_vault_operations(vec![VaultOperation::JoinRequested {
            device_id: device_id.clone(),
            encryption_public_key: pairing.device.public_key(),
            signing_public_key: pairing.signing_key.clone(),
            label: MemberLabel::from("Receiver".to_owned()),
        }])
        .await?;
    owner.apply_event_projection_to_session().await?;
    owner.event_log.heads.clear();
    fixture.records = owner
        .export_event_log_records()
        .await?
        .into_iter()
        .map(ExternalEventLogRecord::from)
        .collect();
    let pending = fixture.listed_source(&target).await?.encode()?;
    assert!(
        receiver
            .open_listed_vault(&pending, target.as_str(), 20)
            .await
            .is_err()
    );
    owner
        .approve_join_request(device_id.to_string())
        .await
        .map_err(FixtureFailure::from)
        .context("approve receiver")?;
    fixture.records = owner
        .export_event_log_records()
        .await?
        .into_iter()
        .map(ExternalEventLogRecord::from)
        .collect();
    pairing.select(&mut fixture);
    let stale = fixture.listed_source(&target).await?.encode()?;
    let (mut receiver, _) = replacement_manager(&fixture).await?;
    receiver.application = VaultApplication::Simple;
    receiver
        .open_listed_vault(&stale, target.as_str(), 20)
        .await
        .map_err(FixtureFailure::from)
        .context("open before revocation")?;
    owner
        .revoke_vault_member(auth_id)
        .await
        .map_err(FixtureFailure::from)
        .context("revoke receiver")?;
    let graph = NookDatabase::load_local_event_store(target.as_str())
        .await?
        .load_graph(target.as_str())?;
    assert!(graph.authorized_roster()?.revoked.contains(&device_id));
    let (mut receiver, previous) = replacement_manager(&fixture).await?;
    let previous_keys = receiver.vault.crypto.keys()?.clone();
    receiver.application = VaultApplication::Simple;
    let before = NookDatabase::load_local_event_store(target.as_str())
        .await?
        .event_ids();
    assert!(
        receiver
            .open_listed_vault(&stale, target.as_str(), 20)
            .await
            .is_err()
    );
    assert_rollback(&receiver, &previous_keys, &previous).await?;
    assert_eq!(
        NookDatabase::load_local_event_store(target.as_str())
            .await?
            .event_ids(),
        before
    );
    Ok(())
}
