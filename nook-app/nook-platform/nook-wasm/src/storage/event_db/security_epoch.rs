#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Transaction-bound persistence for admitted event graphs.
use super::IndexedEvents;
use crate::NookError;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::storage::indexed_db::StoredStringRecord;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use nook_core::GenesisImportRequest;
use nook_core::{EventGraph, EventId, LocalEventStore};
use std::collections::BTreeSet;
mod append_graph;
mod inventory;
use append_graph::VaultAppendGraph;
pub(crate) use inventory::{InventoryCoverage, LocalInventory};
mod publication;
mod requests;
use requests::{CheckedEpochPair, CheckedEventAppend, EpochPairDocuments, MatchedEventDocument};
mod transaction;
pub(crate) use requests::{EpochPairAppend, EventAppend, RemoteEventUnion};
pub(in crate::storage) use transaction::AppendOperation;
use transaction::{
    AppendKind, EventString, EventTransaction, PersistedEventIds, TransactionEvents,
};
/// Vault scope only. Admission and commit remain private to each operation.
#[derive(Clone, Copy, derive_more::From)]
pub(crate) struct VaultEventPersistence<'a> {
    store_id: &'a str,
}
impl<'a> From<&'a nook_core::StoreId> for VaultEventPersistence<'a> {
    fn from(store_id: &'a nook_core::StoreId) -> Self {
        Self {
            store_id: store_id.into(),
        }
    }
}
struct AdmittedEventRow {
    event_id: EventId,
    document: nook_core::EventStorageDocument,
}

enum AdmittedEventRows {
    Single(AdmittedEventRow),
    EpochPair([AdmittedEventRow; 2]),
}
/// Graph admission binds these entries to this exact live transaction.
/// Serialized bytes remain the caller's supplied bytes, as before this migration.
///
/// The prepared capability is not part of the public WASM or Rust surface.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::event_db::security_epoch::PreparedEventAppend;
/// ```
struct PreparedEventAppend<'a> {
    vault: VaultEventPersistence<'a>,
    transaction: EventTransaction,
    ids: Vec<String>,
    graph: EventGraph,
    entries: AdmittedEventRows,
}
/// Remote admission likewise cannot be constructed by an external caller.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::event_db::security_epoch::PreparedRemoteUnion;
/// ```
struct PreparedRemoteUnion<'a> {
    vault: VaultEventPersistence<'a>,
    transaction: EventTransaction,
    persisted_ids: Vec<String>,
    imported: Vec<EventId>,
    local: LocalEventStore,
    graph: EventGraph,
}
impl<'a> VaultEventPersistence<'a> {
    fn event_key(&self, event_id: &str) -> String {
        format!("event:{}:{event_id}", self.store_id)
    }
    fn index_key(&self) -> String {
        format!("event_index:{}", self.store_id)
    }
    fn heads_key(&self) -> String {
        format!("event_heads:{}", self.store_id)
    }
    pub(crate) async fn append(&self, request: EventAppend<'_>) -> Result<Vec<EventId>, NookError> {
        self.prepare_append(request).await?.commit().await
    }
    pub(crate) async fn append_epoch_pair(
        &self,
        request: EpochPairAppend<'_>,
    ) -> Result<Vec<EventId>, NookError> {
        self.prepare_pair(request).await?.commit().await
    }
    pub(crate) async fn union_remote(
        &self,
        request: RemoteEventUnion<'_>,
    ) -> Result<(Vec<EventId>, LocalEventStore), NookError> {
        self.prepare_union(request).await?.commit().await
    }
    /// Verify the advertised graph inside the same transaction as the union.
    pub(crate) async fn union_manifest(
        &self,
        request: RemoteEventUnion<'_>,
        ids: &BTreeSet<EventId>,
    ) -> Result<(Vec<EventId>, LocalEventStore), NookError> {
        let prepared = self.prepare_union(request).await?;
        prepared.graph.validate_manifest(ids)?;
        prepared.commit().await
    }
    /// Admit a listed vault against the same local/remote graph that this
    /// transaction will commit. A rejected grant writes no encrypted events.
    pub(crate) async fn union_for_vault_open<T>(
        &self,
        request: RemoteEventUnion<'_>,
        authorize: impl FnOnce(&EventGraph) -> Result<T, NookError>,
    ) -> Result<(Vec<EventId>, T), NookError> {
        let prepared = self.prepare_union(request).await?;
        let access = authorize(&prepared.graph)?;
        let (heads, _) = prepared.commit().await?;
        Ok((heads, access))
    }
    async fn prepare_append(
        &self,
        request: EventAppend<'_>,
    ) -> Result<PreparedEventAppend<'a>, NookError> {
        let document = MatchedEventDocument::try_from(request)?;
        let transaction = EventTransaction::begin(AppendKind::Single).await?;
        let IndexedEvents { ids, local } = TransactionEvents {
            store: &transaction.events,
            vault: *self,
        }
        .for_append(document.event())
        .await?;
        let graph = VaultAppendGraph::load(&local, self.store_id)?;
        let (graph, entries) = graph.insert(CheckedEventAppend::try_from(document)?)?;
        Ok(PreparedEventAppend {
            vault: *self,
            transaction,
            ids,
            graph,
            entries,
        })
    }
    async fn prepare_pair(
        &self,
        request: EpochPairAppend<'_>,
    ) -> Result<PreparedEventAppend<'a>, NookError> {
        let documents = EpochPairDocuments::try_from(request)?;
        let transaction = EventTransaction::begin(AppendKind::EpochPair).await?;
        let IndexedEvents { ids, local } = TransactionEvents {
            store: &transaction.events,
            vault: *self,
        }
        .strict()
        .await?;
        let graph = VaultAppendGraph::load(&local, self.store_id)?;
        let (graph, entries) = graph.insert_pair(CheckedEpochPair::try_from(documents)?)?;
        Ok(PreparedEventAppend {
            vault: *self,
            transaction,
            ids,
            graph,
            entries,
        })
    }
    async fn prepare_union<'b>(
        &self,
        request: RemoteEventUnion<'b>,
    ) -> Result<PreparedRemoteUnion<'a>, NookError> {
        let store_id = self.store_id;
        let remote_events = request.events;
        let transaction = EventTransaction::begin(AppendKind::Remote).await?;
        let IndexedEvents {
            ids: persisted_ids,
            local,
        } = TransactionEvents {
            store: &transaction.events,
            vault: *self,
        }
        .load()
        .await?;
        let typed_events = remote_events
            .iter()
            .map(|(event_id, bytes)| (event_id.clone(), bytes.clone().into()))
            .collect::<Vec<_>>();
        let outcome = local
            .union_remote(nook_core::LocalRemoteUnion {
                remote_events: &typed_events,
                store_id,
            })
            .map_err(|rejected| rejected.cause)?;
        let local = outcome.store;
        let imported = outcome.imported;
        let graph = local.load_graph(store_id)?;
        RemoteEventUnion::validate_imported(&graph, &imported)?;
        if !nook_core::VaultProjection::from_graph(&graph, store_id)?
            .security_conflicts
            .is_empty()
        {
            return Err(NookError::Database(
                "Remote events conflict with a concurrent security transition.".to_owned(),
            ));
        }
        Ok(PreparedRemoteUnion {
            vault: *self,
            transaction,
            persisted_ids,
            imported,
            local,
            graph,
        })
    }
}
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser {
    use super::*;
    use crate::storage::indexed_db::RecordContext;
    use nook_core::{
        AppId, EpochMetadataState, GenesisImportPayload, IsoTimestamp, LocalEventBytes, Sha256Hex,
        SigningIdentity, StoreId, VaultEvent, VaultEventBody, VaultEventSchemaVersion,
        VaultOperation,
    };
    use std::slice;
    use wasm_bindgen_test::wasm_bindgen_test;

    struct StoredEvent {
        event: VaultEvent,
        bytes: Vec<u8>,
    }

    impl TryFrom<nook_core::VaultEventV2> for StoredEvent {
        type Error = nook_core::EventError;
        fn try_from(event: VaultEvent) -> Result<Self, Self::Error> {
            let bytes = VaultEvent::serialize_event_storage_yaml(&event)?.into();
            Ok(Self { event, bytes })
        }
    }
    impl<'a> From<&'a StoredEvent> for EventAppend<'a> {
        fn from(stored: &'a StoredEvent) -> Self {
            Self {
                event: &stored.event,
                bytes: stored.bytes.clone().into(),
            }
        }
    }
    impl StoredEvent {
        fn remote(&self) -> anyhow::Result<(EventId, Vec<u8>)> {
            Ok((self.event.id()?, self.bytes.clone()))
        }
    }

    /// The physical index is a JSON string array even when one legacy row is malformed.
    #[derive(serde::Serialize)]
    #[serde(untagged)]
    enum IndexFixture<'a> {
        Events(&'a [EventId]),
        Padded([&'a str; 1]),
        MissingAndMalformed(&'a EventId, &'static str),
    }

    struct EventFixture {
        store_id: StoreId,
        genesis: StoredEvent,
        trigger: StoredEvent,
        checkpoint: StoredEvent,
    }

    impl EventFixture {
        fn new() -> anyhow::Result<Self> {
            let (signing, _) = SigningIdentity::generate()?;
            Self::signed(&signing)
        }
        fn signed(signing: &SigningIdentity) -> anyhow::Result<Self> {
            let store_id = nook_core::StoreId::generate()?;
            let created_at = IsoTimestamp::parse("2026-08-14T00:00:00Z")?;
            let genesis = StoredEvent::try_from(VaultEvent::build_genesis_import_event(
                GenesisImportRequest {
                    store_id: &store_id,
                    actor_id: &signing.actor_id()?,
                    key_epoch: &EventId::parse(
                        "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo",
                    )?,
                    payload: GenesisImportPayload {
                        source_content_hash: Sha256Hex::from_trusted("00".repeat(32)),
                        secrets: Vec::new(),
                    },
                    created_at: &created_at,
                    signing_key: signing.signing_key(),
                },
            )?)?;
            let trigger = StoredEvent::try_from(VaultEvent::sign(
                VaultEventBody {
                    schema_version: VaultEventSchemaVersion::CURRENT,
                    store_id: store_id.clone(),
                    actor_id: signing.actor_id()?,
                    actor_signing_public_key: signing.into(),
                    parents: vec![genesis.event.id()?],
                    created_at: created_at.clone(),
                    key_epoch: genesis.event.id()?,
                    operations: vec![VaultOperation::DeviceRevoked {
                        device_id: AppId::parse("0123456789abcdef")?,
                    }],
                },
                signing.signing_key(),
            )?)?;
            let checkpoint = StoredEvent::try_from(VaultEvent::sign(
                VaultEventBody {
                    schema_version: VaultEventSchemaVersion::CURRENT,
                    store_id: store_id.clone(),
                    actor_id: signing.actor_id()?,
                    actor_signing_public_key: signing.into(),
                    parents: vec![trigger.event.id()?],
                    created_at,
                    key_epoch: trigger.event.id()?,
                    operations: vec![VaultOperation::EpochCheckpoint {
                        vault_name: nook_core::EpochVaultName::Unnamed,
                        secrets: Vec::new(),
                        members_checkpoint_hash: Sha256Hex::from_trusted("00".repeat(32)),
                        rotated_meta_records: EpochMetadataState::from(Vec::new()),
                    }],
                },
                signing.signing_key(),
            )?)?;
            Ok(Self {
                store_id,
                genesis,
                trigger,
                checkpoint,
            })
        }
    }
    impl<'a> From<&'a EventFixture> for EpochPairAppend<'a> {
        fn from(fixture: &'a EventFixture) -> Self {
            Self {
                trigger: (&fixture.trigger).into(),
                checkpoint: (&fixture.checkpoint).into(),
            }
        }
    }
    impl EventFixture {
        async fn snapshot(&self) -> anyhow::Result<EventSnapshot> {
            let vault = VaultEventPersistence::from(&self.store_id);
            let transaction = EventTransaction::begin(AppendKind::Single).await?;
            let index = EventString {
                store: &transaction.events,
                key: &vault.index_key(),
                context: RecordContext::TestIndex,
            }
            .read()
            .await?;
            let heads = EventString {
                store: &transaction.projections,
                key: &vault.heads_key(),
                context: RecordContext::TestHeads,
            }
            .read()
            .await?;
            let mut rows = Vec::new();
            for record in [&self.genesis, &self.trigger, &self.checkpoint] {
                rows.push(
                    EventString {
                        store: &transaction.events,
                        key: &vault.event_key(record.event.id()?.as_str()),
                        context: RecordContext::TestEvent,
                    }
                    .read()
                    .await?,
                );
            }
            transaction.complete().await?;
            Ok(EventSnapshot { index, heads, rows })
        }

        async fn seed_index(&self, ids: IndexFixture<'_>) -> anyhow::Result<()> {
            let transaction = EventTransaction::begin(AppendKind::Single).await?;
            EventString {
                store: &transaction.events,
                key: &VaultEventPersistence::from(&self.store_id).index_key(),
                context: RecordContext::TestIndex,
            }
            .put(&serde_json::to_string(&ids)?)
            .await?;
            transaction.complete().await?;
            Ok(())
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    struct EventSnapshot {
        index: StoredStringRecord,
        heads: StoredStringRecord,
        rows: Vec<StoredStringRecord>,
    }

    impl EventSnapshot {
        fn assert_empty(&self) {
            assert!(matches!(self.index, StoredStringRecord::MissingKey));
            assert!(matches!(self.heads, StoredStringRecord::MissingKey));
            assert_eq!(self.rows, vec![StoredStringRecord::MissingKey; 3]);
        }

        fn assert_committed(&self, fixture: &EventFixture) -> anyhow::Result<()> {
            let mut ids = vec![
                fixture.genesis.event.id()?,
                fixture.trigger.event.id()?,
                fixture.checkpoint.event.id()?,
            ];
            ids.sort();
            assert_eq!(
                self.index,
                StoredStringRecord::Stored(serde_json::to_string(&ids)?)
            );
            assert_eq!(
                self.heads,
                StoredStringRecord::Stored(serde_json::to_string(&vec![
                    fixture.checkpoint.event.id()?
                ])?)
            );
            assert_eq!(
                self.rows,
                vec![
                    StoredStringRecord::Stored(String::from_utf8(fixture.genesis.bytes.clone())?),
                    StoredStringRecord::Stored(String::from_utf8(fixture.trigger.bytes.clone())?),
                    StoredStringRecord::Stored(String::from_utf8(
                        fixture.checkpoint.bytes.clone()
                    )?),
                ]
            );
            Ok(())
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn unauthorized_actor_rejection_preserves_the_committed_frontier() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        vault.append((&fixture.genesis).into()).await?;
        let before = fixture.snapshot().await?;
        let (outsider, _) = SigningIdentity::generate()?;
        let mut body = fixture.trigger.event.body.clone();
        body.actor_id = outsider.actor_id()?;
        body.actor_signing_public_key = (&outsider).into();
        let unauthorized = StoredEvent::try_from(VaultEvent::sign(body, outsider.signing_key())?)?;
        match vault.append((&unauthorized).into()).await {
            Err(error @ NookError::Storage(crate::storage::StorageError::AppendRejected(_))) => {
                assert_eq!(
                    error.to_string(),
                    format!(
                        "Database error: Refusing to append unauthorized vault event: Event actor {} was not authorized in causal history",
                        outsider.actor_id()?
                    )
                );
            }
            _ => anyhow::bail!("expected exact unauthorized actor rejection"),
        }
        assert_eq!(fixture.snapshot().await?, before);
        let transaction = EventTransaction::begin(AppendKind::Single).await?;
        assert!(matches!(
            EventString {
                store: &transaction.events,
                key: &vault.event_key(unauthorized.event.id()?.as_str()),
                context: RecordContext::TestUnauthorizedEvent,
            }
            .read()
            .await?,
            StoredStringRecord::MissingKey
        ));
        transaction.complete().await?;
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
    async fn prepared_pair_drop_preserves_genesis_and_writes_neither_successor()
    -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        vault.append((&fixture.genesis).into()).await?;
        let before = fixture.snapshot().await?;
        let prepared = vault.prepare_pair((&fixture).into()).await?;
        assert_eq!(prepared.graph.heads(), vec![fixture.checkpoint.event.id()?]);
        drop(prepared);
        assert_eq!(fixture.snapshot().await?, before);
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
    async fn append_and_duplicate_keep_exact_bytes_index_and_heads() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        let expected = vec![fixture.genesis.event.id()?];
        assert_eq!(vault.append((&fixture.genesis).into()).await?, expected);
        let snapshot = fixture.snapshot().await?;
        assert_eq!(
            snapshot.index,
            StoredStringRecord::Stored(serde_json::to_string(&expected)?)
        );
        assert_eq!(
            snapshot.heads,
            StoredStringRecord::Stored(serde_json::to_string(&expected)?)
        );
        assert_eq!(
            snapshot.rows,
            vec![
                StoredStringRecord::Stored(String::from_utf8(fixture.genesis.bytes.clone())?),
                StoredStringRecord::MissingKey,
                StoredStringRecord::MissingKey
            ]
        );
        assert_eq!(vault.append((&fixture.genesis).into()).await?, expected);
        assert_eq!(fixture.snapshot().await?, snapshot);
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
    async fn prepared_append_drop_leaves_all_rows_absent() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let prepared = VaultEventPersistence::from(&fixture.store_id)
            .prepare_append((&fixture.genesis).into())
            .await?;
        assert_eq!(prepared.graph.heads(), vec![fixture.genesis.event.id()?]);
        drop(prepared);
        fixture.snapshot().await?.assert_empty();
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
    async fn epoch_pair_commit_and_duplicate_keep_both_rows() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        vault.append((&fixture.genesis).into()).await?;
        let prepared = vault.prepare_pair((&fixture).into()).await?;
        assert_eq!(
            prepared.commit().await?,
            vec![fixture.checkpoint.event.id()?]
        );
        let snapshot = fixture.snapshot().await?;
        snapshot.assert_committed(&fixture)?;
        vault.append_epoch_pair((&fixture).into()).await?;
        assert_eq!(fixture.snapshot().await?, snapshot);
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
    async fn pair_accepts_existing_trigger_at_its_exact_frontier() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        vault.append((&fixture.genesis).into()).await?;
        assert_eq!(
            vault.append((&fixture.trigger).into()).await?,
            vec![fixture.trigger.event.id()?]
        );
        let before = fixture.snapshot().await?;
        assert!(matches!(before.rows[1], StoredStringRecord::Stored(_)));
        assert!(matches!(before.rows[2], StoredStringRecord::MissingKey));
        assert_eq!(
            vault.append_epoch_pair((&fixture).into()).await?,
            vec![fixture.checkpoint.event.id()?]
        );
        fixture.snapshot().await?.assert_committed(&fixture)?;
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
    async fn late_event_index_error_aborts_accepted_body_index_and_head_writes()
    -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        vault.append((&fixture.genesis).into()).await?;
        let before = fixture.snapshot().await?;
        let prepared = vault.prepare_pair((&fixture).into()).await?;
        let transaction = prepared.transaction;
        let AdmittedEventRows::EpochPair([trigger, _]) = prepared.entries else {
            anyhow::bail!("expected admitted security pair");
        };
        EventString {
            store: &transaction.events,
            key: &format!("event:{}:{}", vault.store_id, trigger.event_id),
            context: RecordContext::TestStagedTrigger,
        }
        .put(&trigger.document)
        .await?;
        EventString {
            store: &transaction.projections,
            key: &vault.heads_key(),
            context: RecordContext::TestStagedHeads,
        }
        .put(&serde_json::to_string(&prepared.graph.heads())?)
        .await?;
        EventString {
            store: &transaction.events,
            key: &vault.index_key(),
            context: RecordContext::TestMalformedIndex,
        }
        .put("[")
        .await?;
        // Every request succeeded. Reading this index now fails in Rust, so the
        // browser would commit the staged rows unless finish explicitly aborts.
        let result = TransactionEvents {
            store: &transaction.events,
            vault,
        }
        .load()
        .await
        .map(|_| prepared.graph.heads());
        assert!(matches!(
            transaction.finish(result).await,
            Err(NookError::Json(_))
        ));
        assert_eq!(fixture.snapshot().await?, before);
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
    async fn linked_ordinary_child_cannot_commit_a_revocation() -> anyhow::Result<()> {
        let (signing, _) = SigningIdentity::generate()?;
        let mut fixture = EventFixture::signed(&signing)?;
        let mut body = fixture.checkpoint.event.body.clone();
        body.operations = vec![VaultOperation::VaultCleared];
        fixture.checkpoint = StoredEvent::try_from(signing.sign_event(body)?)?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        vault.append((&fixture.genesis).into()).await?;
        let before = fixture.snapshot().await?;
        assert!(matches!(
            vault.append_epoch_pair((&fixture).into()).await,
            Err(NookError::Database(message)) if message == "Security epoch checkpoint does not directly commit its trigger."
        ));
        assert_eq!(fixture.snapshot().await?, before);
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser entrypoint"
        )
    )]
    async fn pair_linkage_rejection_precedes_frontier_and_preserves_rows() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let result = VaultEventPersistence::from(&fixture.store_id)
            .append_epoch_pair(EpochPairAppend {
                trigger: (&fixture.trigger).into(),
                checkpoint: (&fixture.genesis).into(),
            })
            .await;
        match result {
            Err(NookError::Database(message)) => assert_eq!(
                message,
                "Security epoch checkpoint does not directly commit its trigger."
            ),
            _ => anyhow::bail!("expected exact checkpoint linkage rejection"),
        }
        fixture.snapshot().await?.assert_empty();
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
    async fn stale_frontier_and_invalid_bytes_do_not_write_first_row() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        match vault.append((&fixture.trigger).into()).await {
            Err(NookError::Database(message)) => {
                assert_eq!(message, "Vault changed before the event could commit.");
            }
            _ => anyhow::bail!("expected exact stale frontier rejection"),
        }
        fixture.snapshot().await?.assert_empty();
        match vault
            .append(EventAppend {
                event: &fixture.genesis.event,
                bytes: vec![0xff].into(),
            })
            .await
        {
            Err(NookError::Storage(crate::storage::StorageError::StoredEvent(_))) => {}
            _ => anyhow::bail!("expected UTF-8 rejection before the first event write"),
        }
        fixture.snapshot().await?.assert_empty();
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
    async fn remote_union_inventory_pages_require_every_indexed_body_and_no_orphans()
    -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        let mut ids = Vec::new();
        let transaction = EventTransaction::begin(AppendKind::Single).await?;
        for ordinal in 0..65 {
            let id = EventId::from_sha256_hex(&format!("{ordinal:064x}"))?;
            EventString {
                store: &transaction.events,
                key: &vault.event_key(id.as_str()),
                context: RecordContext::TestInventoryRow,
            }
            .put(&ordinal.to_string())
            .await?;
            ids.push(id);
        }
        transaction.complete().await?;
        ids.sort();
        fixture.seed_index(IndexFixture::Events(&ids)).await?;
        let inventory = vault.inventory().await?;
        assert!(matches!(inventory.coverage, InventoryCoverage::Complete));
        assert_eq!(inventory.bodies.len(), ids.len());
        for ordinal in 0..65 {
            let id = EventId::from_sha256_hex(&format!("{ordinal:064x}"))?;
            assert_eq!(
                inventory.bodies.get(&id),
                Some(&Sha256Hex::from_bytes(ordinal.to_string().as_bytes()))
            );
        }
        ids.pop();
        fixture.seed_index(IndexFixture::Events(&ids)).await?;
        assert!(matches!(
            vault.inventory().await?.coverage,
            InventoryCoverage::Repair
        ));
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
    async fn union_rejects_a_padded_physical_id_without_retiring_its_only_body()
    -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        let padded = format!(" {}", fixture.genesis.event.id()?);
        let row_key = vault.event_key(&padded);
        let document = str::from_utf8(&fixture.genesis.bytes)?;
        let transaction = EventTransaction::begin(AppendKind::Single).await?;
        EventString {
            store: &transaction.events,
            key: &row_key,
            context: RecordContext::TestPaddedRow,
        }
        .put(document)
        .await?;
        transaction.complete().await?;
        fixture.seed_index(IndexFixture::Padded([&padded])).await?;
        let before = fixture.snapshot().await?;
        let remote = [fixture.genesis.remote()?];
        assert!(matches!(
            vault.union_remote(RemoteEventUnion { events: &remote }).await,
            Err(NookError::IndexedDb(message)) if message == "Event index contains a noncanonical event ID."
        ));
        assert_eq!(fixture.snapshot().await?, before);
        let transaction = EventTransaction::begin(AppendKind::Single).await?;
        let body = EventString {
            store: &transaction.events,
            key: &row_key,
            context: RecordContext::TestPaddedRow,
        }
        .read()
        .await?;
        transaction.complete().await?;
        assert_eq!(body, StoredStringRecord::Stored(document.to_owned()));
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
    async fn remote_union_repairs_an_indexed_event_with_a_missing_body() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        let id = fixture.genesis.event.id()?;
        fixture
            .seed_index(IndexFixture::Events(slice::from_ref(&id)))
            .await?;
        assert!(vault.inventory().await?.bodies.is_empty());
        let remote = [fixture.genesis.remote()?];
        vault
            .union_remote(RemoteEventUnion { events: &remote })
            .await?;
        let inventory = vault.inventory().await?;
        assert_eq!(
            inventory.bodies.get(&id),
            Some(&Sha256Hex::from_bytes(&fixture.genesis.bytes))
        );
        assert_eq!(inventory.heads, vec![id.clone()]);
        assert_eq!(inventory.index, inventory.heads);
        let reloaded = crate::NookDatabase::load_local_event_store(vault.store_id).await?;
        assert_eq!(
            reloaded.get_bytes(&id),
            LocalEventBytes::Stored(fixture.genesis.bytes.into())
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
    async fn remote_union_commit_matches_pair_persistence_and_duplicate() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        let remote = vec![
            fixture.checkpoint.remote()?,
            fixture.genesis.remote()?,
            fixture.trigger.remote()?,
        ];
        // A valid local union cannot supply a missing advertised epoch trigger.
        let mut ids = BTreeSet::from([fixture.genesis.event.id()?, fixture.checkpoint.event.id()?]);
        assert!(
            vault
                .union_manifest(RemoteEventUnion { events: &remote }, &ids)
                .await
                .is_err()
        );
        assert!(vault.inventory().await?.bodies.is_empty());
        ids.insert(fixture.trigger.event.id()?);
        let (heads, local) = vault
            .union_manifest(RemoteEventUnion { events: &remote }, &ids)
            .await?;
        assert_eq!(heads, vec![fixture.checkpoint.event.id()?]);
        assert_eq!(local.event_ids().len(), 3);
        for (id, bytes) in &remote {
            assert_eq!(
                local.get_bytes(id),
                LocalEventBytes::Stored(bytes.clone().into())
            );
        }
        let snapshot = fixture.snapshot().await?;
        snapshot.assert_committed(&fixture)?;
        let (duplicate_heads, duplicate_local) = vault
            .union_remote(RemoteEventUnion { events: &remote })
            .await?;
        assert_eq!(duplicate_heads, heads);
        assert_eq!(duplicate_local.event_ids(), local.event_ids());
        assert_eq!(fixture.snapshot().await?, snapshot);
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
    async fn prepared_union_drop_and_malformed_union_preserve_existing_rows() -> anyhow::Result<()>
    {
        let fixture = EventFixture::new()?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        vault.append((&fixture.genesis).into()).await?;
        let before = fixture.snapshot().await?;
        let remote = vec![fixture.trigger.remote()?, fixture.checkpoint.remote()?];
        let prepared = vault
            .prepare_union(RemoteEventUnion { events: &remote })
            .await?;
        assert_eq!(prepared.local.event_ids().len(), 3);
        drop(prepared);
        assert_eq!(fixture.snapshot().await?, before);
        let malformed = (fixture.trigger.event.id()?, b"not an event".to_vec());
        match vault
            .union_remote(RemoteEventUnion {
                events: slice::from_ref(&malformed),
            })
            .await
        {
            Err(NookError::Event(nook_core::EventError::ParseRemoteEvent(_))) => {}
            _ => anyhow::bail!("expected malformed remote event rejection"),
        }
        assert_eq!(fixture.snapshot().await?, before);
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
    async fn permissive_missing_index_rows_are_retained_by_append_and_contracted_by_union()
    -> anyhow::Result<()> {
        const MALFORMED: &str = "not-an-event-id";
        let fixture = EventFixture::new()?;
        let missing = fixture.trigger.event.id()?;
        fixture
            .seed_index(IndexFixture::MissingAndMalformed(&missing, MALFORMED))
            .await?;
        let vault = VaultEventPersistence::from(&fixture.store_id);
        vault.append((&fixture.genesis).into()).await?;
        let mut ids = [missing, fixture.genesis.event.id()?];
        ids.sort();
        let [first, second] = ids;
        let before = fixture.snapshot().await?;
        assert_eq!(
            before.index,
            StoredStringRecord::Stored(serde_json::to_string(&(MALFORMED, first, second))?)
        );
        assert!(matches!(before.rows[1], StoredStringRecord::MissingKey));
        let (heads, local) = vault.union_remote(RemoteEventUnion { events: &[] }).await?;
        assert_eq!(local.event_ids(), vec![fixture.genesis.event.id()?]);
        assert_eq!(heads, vec![fixture.genesis.event.id()?]);
        let after = fixture.snapshot().await?;
        assert_eq!(
            after.index,
            StoredStringRecord::Stored(serde_json::to_string(&heads)?)
        );
        assert_eq!(after.heads, before.heads);
        assert_eq!(after.rows, before.rows);
        Ok(())
    }
}
