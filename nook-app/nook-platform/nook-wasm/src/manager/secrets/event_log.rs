use super::super::event_log::{
    EventLogStorageRecord, ExtensionEventLogImportStatus, ExtensionImportTargets,
    ExternalEventLogRecord,
};
use super::super::search_catalog::extension_hint::{
    ExtensionSearchCatalogSeed, NookEncryptedSearchCatalogHint, NookExtensionLocalEventLogUpdate,
};
use super::NookVaultManager;
use crate::NookError;
use crate::NookSecurityConflict;
use crate::{NookDatabase, NookReplacementConflict};
use crate::{TypedInput, TypedOutput};
use nook_companion_core::{ExtensionEventLogProjection, ImportedExtensionEventLogReceipt};
use nook_core::StoreId;
#[cfg(all(test, target_arch = "wasm32"))]
use serde::Serialize;
#[cfg(all(test, target_arch = "wasm32"))]
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
pub struct NookEventLogStorageRecord(EventLogStorageRecord);

#[wasm_bindgen]
pub struct NookEventLogRecords(Vec<EventLogStorageRecord>);

#[wasm_bindgen]
impl NookEventLogRecords {
    #[wasm_bindgen]
    pub fn to_array(&self) -> Result<Vec<tsify::Ts<EventLogStorageRecord>>, crate::NookRejection> {
        let result = { self.0.clone() };
        Ok(result
            .iter()
            .map(TypedOutput::encode)
            .collect::<Result<Vec<_>, _>>()?)
    }
}

#[wasm_bindgen]
pub struct NookExternalEventLogRecords(pub(in crate::manager) Vec<ExternalEventLogRecord>);

/// Opaque typed update that holds the already-parsed external event records.
#[wasm_bindgen]
pub struct NookPreparedExtensionLocalEventLogUpdate {
    request: NookExtensionLocalEventLogUpdate,
    records: Vec<ExternalEventLogRecord>,
}

#[wasm_bindgen]
impl NookExternalEventLogRecords {
    #[wasm_bindgen]
    pub fn from_array(
        records: Vec<tsify::Ts<ExternalEventLogRecord>>,
    ) -> Result<Self, crate::NookRejection> {
        let records = records
            .into_iter()
            .map(|value| value.decode())
            .collect::<Result<Vec<_>, _>>()?;
        let result = { Self(records) };
        Ok(result)
    }

    #[wasm_bindgen]
    pub fn with_local_update(
        self,
        request: &tsify::Ts<NookExtensionLocalEventLogUpdate>,
    ) -> Result<NookPreparedExtensionLocalEventLogUpdate, crate::NookRejection> {
        Ok(NookPreparedExtensionLocalEventLogUpdate {
            request: request.decode()?,
            records: self.0,
        })
    }
}

#[wasm_bindgen]
pub struct NookExtensionEventLogImportStatus(ExtensionEventLogImportStatus);

#[wasm_bindgen]
impl NookExtensionEventLogImportStatus {
    #[wasm_bindgen]
    pub fn to_object(
        &self,
    ) -> Result<tsify::Ts<ImportedExtensionEventLogReceipt>, crate::NookRejection> {
        let evidence = ExtensionEventLogProjection {
            vault_store_id: StoreId::parse(&self.0.vault_store_id).map_err(NookError::from)?,
            event_count: u32::try_from(self.0.event_count)
                .map_err(|_| {
                    NookError::invariant("imported event count exceeds the browser contract")
                })?
                .into(),
            heads: self.0.heads.clone(),
            access_granted: self.0.access_granted,
        };
        let result =
            ImportedExtensionEventLogReceipt::try_from(evidence).map_err(NookError::from)?;
        Ok(result.encode()?)
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen]
    pub async fn export_event_log_records_js(
        &self,
    ) -> Result<NookEventLogRecords, crate::NookRejection> {
        let records = self.export_event_log_records().await?;
        Ok(NookEventLogRecords(records))
    }

    /// One vault's stored event log, open or not: the web app hands every
    /// vault of the keyring to an app it just added.
    #[wasm_bindgen]
    pub async fn export_vault_event_log_records_js(
        &self,
        store_id: &str,
    ) -> Result<NookEventLogRecords, crate::NookRejection> {
        let store_id = StoreId::parse(store_id)?;
        let records = Self::export_vault_event_records(store_id.as_str()).await?;
        Ok(NookEventLogRecords(records))
    }

    #[wasm_bindgen]
    pub fn parse_event_log_storage_record_js(
        &self,
        event_id: &str,
        content: &str,
    ) -> Result<NookEventLogStorageRecord, crate::NookRejection> {
        let record = Self::parse_event_log_storage_record(event_id, content)?;
        Ok(NookEventLogStorageRecord(record))
    }

    #[wasm_bindgen]
    pub fn serialize_event_log_storage_record_js(
        &self,
        record: &NookEventLogStorageRecord,
    ) -> Result<String, crate::NookRejection> {
        Ok(Self::serialize_event_log_storage_record(&record.0)?)
    }

    #[wasm_bindgen]
    pub async fn sync_external_event_log_records_js(
        &mut self,
        records: NookExternalEventLogRecords,
    ) -> Result<NookEventLogRecords, crate::NookRejection> {
        let merged = self.sync_external_event_log_records(records.0).await?;
        Ok(NookEventLogRecords(merged))
    }

    #[wasm_bindgen]
    pub async fn import_extension_event_log_records_js(
        &mut self,
        expected_store_id: &str,
        expected_device_id: &str,
        expected_device_public_key: &str,
        expected_device_signing_public_key: &str,
        records: NookExternalEventLogRecords,
    ) -> Result<NookExtensionEventLogImportStatus, crate::NookRejection> {
        let NookExternalEventLogRecords(records) = records;
        let status = self
            .import_extension_event_log_records(records, || {
                Ok(ExtensionImportTargets {
                    store_id: StoreId::parse(expected_store_id)?,
                    device_id: nook_core::AppId::parse(expected_device_id)?,
                    device_public_key: nook_core::DevicePublicKey::try_from(
                        expected_device_public_key.to_owned(),
                    )?,
                    device_signing_public_key: nook_core::DeviceSigningPublicKey::parse(
                        expected_device_signing_public_key,
                    )?,
                })
            })
            .await?;
        Ok(NookExtensionEventLogImportStatus(status))
    }

    #[wasm_bindgen]
    pub async fn import_extension_local_event_log_update_js(
        &mut self,
        update: NookPreparedExtensionLocalEventLogUpdate,
    ) -> Result<NookExtensionEventLogImportStatus, crate::NookRejection> {
        let NookPreparedExtensionLocalEventLogUpdate { request, records } = update;
        let published_event_ids = match &request.catalog_hint {
            NookEncryptedSearchCatalogHint::Absent => Vec::new(),
            NookEncryptedSearchCatalogHint::Sealed { .. } => records
                .iter()
                .map(|record| record.event_id.clone())
                .collect(),
        };
        let status = self
            .import_extension_event_log_records(records, || {
                Ok(ExtensionImportTargets {
                    store_id: request.vault_store_id.clone(),
                    device_id: request.device_id.clone(),
                    device_public_key: request.device_public_key.clone(),
                    device_signing_public_key: request.device_signing_public_key.clone(),
                })
            })
            .await?;
        if status.access_granted
            && self
                .seed_extension_search_catalog_hint(ExtensionSearchCatalogSeed {
                    update: request,
                    published_event_ids,
                })
                .await
                .is_err()
        {
            tracing::warn!(
                scope = "wasm-search",
                action = "seed-extension-catalog",
                "could not seed optional encrypted catalog hint"
            );
        }
        Ok(NookExtensionEventLogImportStatus(status))
    }

    #[wasm_bindgen]
    pub fn event_log_mode(&self) -> bool {
        self.event_log.enabled
    }

    #[wasm_bindgen]
    pub async fn list_projection_conflicts(
        &self,
    ) -> Result<Vec<crate::NookReplacementConflict>, crate::NookRejection> {
        if self.vault.store_id.is_empty() {
            return Ok(Vec::new());
        }
        let store = NookDatabase::load_local_event_store(&self.vault.store_id).await?;
        let graph = store.load_graph(&self.vault.store_id)?;
        let projection = nook_core::VaultProjection::from_graph(&graph, &self.vault.store_id)?;
        NookReplacementConflict::replacement_conflicts_to_vec(
            &graph.heads(),
            projection.replacement_conflicts,
        )
        .map_err(Into::into)
    }

    #[wasm_bindgen]
    pub async fn list_projection_security_conflicts(
        &self,
    ) -> Result<Vec<crate::NookSecurityConflict>, crate::NookRejection> {
        let projection = self.load_projection_conflicts().await?;
        NookSecurityConflict::security_conflicts_to_vec(projection.security_conflicts)
            .map_err(Into::into)
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_tests {
    use super::*;
    use crate::NookError;
    use js_sys::{Array, JSON, JsString, Object, Reflect};
    #[cfg(all(test, target_arch = "wasm32"))]
    #[cfg(all(test, target_arch = "wasm32"))]
    use nook_core::AppendEventInput;
    #[cfg(all(test, target_arch = "wasm32"))]
    #[cfg(all(test, target_arch = "wasm32"))]
    use nook_core::EventId;
    #[cfg(all(test, target_arch = "wasm32"))]
    #[cfg(all(test, target_arch = "wasm32"))]
    use nook_core::IsoTimestamp;
    #[cfg(all(test, target_arch = "wasm32"))]
    #[cfg(all(test, target_arch = "wasm32"))]
    use nook_core::SigningIdentity;
    use nook_core::StoreId;
    #[cfg(all(test, target_arch = "wasm32"))]
    #[cfg(all(test, target_arch = "wasm32"))]
    use nook_core::VaultOperation;
    use serde_wasm_bindgen::Serializer;
    use tsify::Ts;
    use wasm_bindgen_test::*;

    #[derive(Serialize)]
    struct SignedEventBody {
        schema_version: u32,
    }

    #[derive(Serialize)]
    struct SignedEvent {
        #[serde(flatten)]
        body: SignedEventBody,
        signature: String,
    }

    #[derive(Serialize)]
    struct ExportedRecord {
        event_id: String,
        event: SignedEvent,
    }

    fn get(target: &js_sys::Object, field: &str) -> Result<js_sys::Object, crate::NookError> {
        Ok(Reflect::get(target, &JsString::from(field))
            .map_err(|_| NookError::invariant("failed to read reflected field"))?
            .unchecked_into())
    }

    fn get_number(target: &js_sys::Object, field: &str) -> Result<f64, crate::NookError> {
        Reflect::get(target, &JsString::from(field))
            .map_err(|_| NookError::invariant("failed to read reflected numeric field"))?
            .as_f64()
            .ok_or_else(|| NookError::invariant("field is not a number"))
    }

    fn get_string(target: &js_sys::Object, field: &str) -> Result<String, crate::NookError> {
        Reflect::get(target, &JsString::from(field))
            .map_err(|_| NookError::invariant("failed to read reflected string field"))?
            .as_string()
            .ok_or_else(|| NookError::invariant("field is not a string"))
    }

    fn event_fixture() -> Result<(nook_core::VaultEvent, String, String), NookError> {
        let (signing_identity, _) = SigningIdentity::generate().map_err(NookError::from)?;
        let store_id = StoreId::generate().map_err(NookError::from)?;
        let key_epoch = EventId::from_sha256_hex(
            nook_auth2::Sha256Hex::from_bytes(b"nook-wasm-event-log-wrapper-test").as_str(),
        )
        .map_err(NookError::from)?;
        let actor_id = signing_identity.actor_id().map_err(NookError::from)?;
        let created_at = IsoTimestamp::parse("2026-01-01T00:00:00Z").map_err(NookError::from)?;
        let (event, bytes) = AppendEventInput::build(nook_core::AppendEventInput {
            store_id: &store_id,
            actor_id: &actor_id,
            signing_identity: &signing_identity,
            parents: Vec::new(),
            key_epoch: &key_epoch,
            created_at: &created_at,
            operations: vec![VaultOperation::VaultCleared],
        })
        .map_err(NookError::from)?;
        let event_id = event.id().map_err(NookError::from)?.to_string();
        let content = String::from_utf8(bytes.into())
            .map_err(|_| NookError::invariant("invalid UTF-8 fixture"))?;
        Ok((event, event_id, content))
    }

    #[wasm_bindgen_test]
    fn event_log_export_serializes_flattened_signed_events_as_plain_objects()
    -> Result<(), crate::NookError> {
        let value = vec![ExportedRecord {
            event_id: "event-1".to_owned(),
            event: SignedEvent {
                body: SignedEventBody { schema_version: 1 },
                signature: "ed25519:test-signature".to_owned(),
            },
        }]
        .serialize(&Serializer::new().serialize_maps_as_objects(true))
        .map_err(NookError::from)?;
        let value: Array = value.unchecked_into();
        let record: js_sys::Object = value.get(0).unchecked_into();
        let event = get(&record, "event")?;

        assert_eq!(get_number(&event, "schema_version")?, 1.0);
        assert_eq!(get_string(&event, "signature")?, "ed25519:test-signature");
        Ok(())
    }

    #[wasm_bindgen_test]
    fn event_log_storage_records_round_trip_through_js_wrappers() -> Result<(), crate::NookRejection>
    {
        let (event, event_id, content) = event_fixture()?;
        let records = NookEventLogRecords(vec![EventLogStorageRecord {
            event_id: event_id.clone(),
            event: event.clone(),
        }]);
        let array = Array::new();
        for record in records.to_array()? {
            array.push(&record.js_value());
        }
        let transport = JSON::stringify(&array).map_err(|_| {
            NookError::invariant("failed to encode event records for browser transport")
        })?;
        let transport: String = transport.into();
        let array: Array = JSON::parse(&transport)
            .map_err(|_| {
                NookError::invariant("failed to decode event records after browser transport")
            })?
            .unchecked_into();
        assert_eq!(array.length(), 1);
        let record: Object = array.get(0).unchecked_into();
        assert_eq!(get_string(&record, "eventId")?, event_id);
        let event_object = get(&record, "event")?;
        assert_eq!(get_number(&event_object, "schema_version")?, 3.0);

        let manager = NookVaultManager::new();
        let parsed = manager
            .parse_event_log_storage_record_js(&get_string(&record, "eventId")?, &content)?;
        assert_eq!(
            manager.serialize_event_log_storage_record_js(&parsed)?,
            content
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn external_event_log_records_accept_valid_objects_and_reject_missing_events()
    -> Result<(), crate::NookRejection> {
        let (event, event_id, _) = event_fixture()?;
        let valid = Object::new();
        Reflect::set(
            &valid,
            &JsString::from("eventId"),
            &JsString::from(event_id.as_str()),
        )
        .map_err(|_| NookError::invariant("failed to set event id"))?;
        let event_value = serde_wasm_bindgen::to_value(&event)?;
        Reflect::set(&valid, &JsString::from("event"), &event_value)
            .map_err(|_| NookError::invariant("failed to set event"))?;
        let valid_records = Array::new();
        valid_records.push(&valid);
        let _admitted: Vec<ExternalEventLogRecord> =
            serde_wasm_bindgen::from_value(valid_records.clone().into())?;
        let admitted = valid_records.iter().map(Ts::new_unchecked).collect();
        let _records = NookExternalEventLogRecords::from_array(admitted)?;

        let malformed = Object::new();
        Reflect::set(
            &malformed,
            &JsString::from("eventId"),
            &JsString::from(event_id.as_str()),
        )
        .map_err(|_| NookError::invariant("failed to set malformed event id"))?;
        let malformed_records = Array::new();
        malformed_records.push(&malformed);
        assert!(
            serde_wasm_bindgen::from_value::<Vec<ExternalEventLogRecord>>(malformed_records.into())
                .is_err()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn extension_import_status_projects_plain_js_values() -> Result<(), crate::NookRejection> {
        let expected = [
            "sha256u:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo",
        ];
        let status = NookExtensionEventLogImportStatus(ExtensionEventLogImportStatus {
            vault_store_id: "store_abcdefghijk".to_owned(),
            event_count: 3,
            heads: expected
                .into_iter()
                .map(nook_core::EventId::parse)
                .collect::<Result<_, _>>()
                .map_err(NookError::from)?,
            access_granted: true,
        });
        let object: nook_core::ImportedExtensionEventLog =
            serde_wasm_bindgen::from_value(status.to_object()?.into()).map_err(NookError::from)?;
        let expected_store_id = StoreId::parse("store_abcdefghijk").map_err(NookError::from)?;
        assert_eq!(object.vault_store_id, expected_store_id);
        assert_eq!(object.event_count, 3.into());
        assert!(object.access_granted);
        assert_eq!(object.heads, expected);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn extension_import_status_rejects_malformed_vault_store_id() -> anyhow::Result<()> {
        let status = NookExtensionEventLogImportStatus(ExtensionEventLogImportStatus {
            vault_store_id: "store-fixture".to_owned(),
            event_count: 3,
            heads: vec![nook_core::EventId::parse(
                "sha256u:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            )?],
            access_granted: true,
        });

        assert!(status.to_object().is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn empty_manager_exports_no_event_log_records() -> Result<(), crate::NookRejection> {
        let manager = NookVaultManager::new();
        let records = manager.export_event_log_records_js().await?;
        assert_eq!(records.to_array()?.len(), 0);
        assert!(!manager.event_log_mode());
        Ok(())
    }

    struct ExtensionImportCase {
        application: nook_core::VaultApplication,
        records: Vec<ExternalEventLogRecord>,
    }

    #[wasm_bindgen_test]
    async fn event_log_sync_and_extension_import_fail_closed_without_a_vault()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        let synced = manager
            .sync_external_event_log_records_js(NookExternalEventLogRecords(Vec::new()))
            .await?;
        assert_eq!(synced.to_array()?.len(), 0);
        let (event, event_id, _) = event_fixture()?;
        for ExtensionImportCase {
            application,
            records,
        } in [
            ExtensionImportCase {
                application: nook_core::VaultApplication::Simple,
                records: vec![ExternalEventLogRecord { event_id, event }],
            },
            ExtensionImportCase {
                application: nook_core::VaultApplication::Extension,
                records: Vec::new(),
            },
        ] {
            manager.application = application;
            let result = manager
                .import_extension_event_log_records_js(
                    "store-fixture",
                    "device-fixture",
                    "public-key-fixture",
                    "signing-key-fixture",
                    NookExternalEventLogRecords(records),
                )
                .await;
            assert!(result.is_err_and(|error| matches!(
                error.failure(),
                nook_core::NookFailure::Engine(nook_core::EngineFailure::Precondition(
                    nook_core::EnginePrecondition::StateInvariant
                ))
            )));
        }
        Ok(())
    }
}
