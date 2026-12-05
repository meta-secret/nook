//! Writing immutable event records to `CloudKit`: an existing record must
//! match the event byte for byte, and a create conflict is re-checked.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use reqwest::Client;
use std::str;

use super::wire::{
    EventIdentity, FieldText, ICloudCreate, ICloudCreateOperation, ICloudCreateRecord,
    ICloudEventFields, ICloudRecord, ICloudRecordReference, ICloudRecordsResponse, ICloudRequest,
    ICloudTextField, RecordLookup,
};
use super::{CloudKitRecordQuery, ICLOUD_EVENT_RECORD_TYPE, ICloudEventStore};
use crate::NookError;
use crate::storage::checked_event_write::CheckedEventWrite;
use nook_core::{EventId, ICloudSharedTarget};

impl ICloudEventStore<'_> {
    fn verify_record(
        &self,
        record: &ICloudRecord,
        checked: &CheckedEventWrite<'_>,
    ) -> Result<(), NookError> {
        if record.location() == FieldText::Text(self.namespace())
            && record.event_id() == EventIdentity::Declared(checked.event_id().to_string())
            && matches!(record.content(), FieldText::Text(content) if checked.matches(content.as_bytes()))
        {
            return Ok(());
        }
        Err(NookError::ICloud(
            "CloudKit event differs from the submitted record".into(),
        ))
    }

    async fn existing_event(
        &self,
        checked: &CheckedEventWrite<'_>,
    ) -> Result<RecordLookup, NookError> {
        Self::lookup_record(CloudKitRecordQuery {
            web_auth_token: self.web_auth_token.expose(),
            target: self.target,
            record_name: &Self::icloud_event_record_name(&self.namespace(), checked.event_id()),
        })
        .await
    }

    pub(super) async fn confirm_event(
        &self,
        checked: &CheckedEventWrite<'_>,
    ) -> Result<(), NookError> {
        match self.existing_event(checked).await? {
            RecordLookup::Loaded(record) => self.verify_record(&record, checked),
            RecordLookup::Missing => Err(NookError::CloudInventoryConflict),
        }
    }

    pub(super) fn icloud_event_create_body(
        target: &ICloudSharedTarget,
        namespace: &str,
        event_id: &EventId,
        record_name: &str,
        content: &str,
    ) -> ICloudRequest<ICloudCreate> {
        let parent = ICloudRecordReference {
            record_name: target.root_record_name.clone(),
        };
        Self::with_icloud_zone(
            ICloudCreate {
                operations: [ICloudCreateOperation {
                    operation_type: "create",
                    record: ICloudCreateRecord {
                        record_type: ICLOUD_EVENT_RECORD_TYPE,
                        record_name: record_name.to_owned(),
                        fields: ICloudEventFields {
                            location: ICloudTextField {
                                value: namespace.to_owned(),
                            },
                            event_id: ICloudTextField {
                                value: event_id.to_string(),
                            },
                            content: ICloudTextField {
                                value: content.to_owned(),
                            },
                        },
                        parent,
                    },
                }],
            },
            target,
        )
    }

    /// Create the event's record unless the namespace already holds it; the
    /// record's text is the checked event's UTF-8 bytes.
    pub(super) async fn put_icloud_event(
        &self,
        checked: CheckedEventWrite<'_>,
    ) -> Result<(), NookError> {
        if checked.location() != self.placed.location() {
            return Err(NookError::CloudInventoryConflict);
        }
        match self.existing_event(&checked).await? {
            RecordLookup::Loaded(record) => self.verify_record(&record, &checked),
            RecordLookup::Missing => self.create_event(&checked).await,
        }
    }

    /// Each create is an independent immutable operation. A successful HTTP
    /// status alone cannot acknowledge an operation inside a `CloudKit` reply.
    pub(super) async fn create_event(
        &self,
        checked: &CheckedEventWrite<'_>,
    ) -> Result<(), NookError> {
        let content = str::from_utf8(checked.bytes())
            .map_err(|_| NookError::Serialization("Event YAML must be UTF-8".into()))?;
        let namespace = self.namespace();
        let name = Self::icloud_event_record_name(&namespace, checked.event_id());
        let body = Self::icloud_event_create_body(
            self.target,
            &namespace,
            checked.event_id(),
            &name,
            content,
        );
        let response = Client::new()
            .post(Self::icloud_database_url(self.target, "records/modify"))
            .query(&Self::icloud_auth_query(self.web_auth_token.expose()))
            .json(&body)
            .send()
            .await
            .map_err(|_| NookError::ICloud("CloudKit create request failed".into()))?;
        let status = response.status();
        if status == reqwest::StatusCode::CONFLICT {
            return self.confirm_event(checked).await;
        }
        if !status.is_success() {
            return Err(Self::icloud_error(status, ""));
        }
        let reply: ICloudRecordsResponse = response
            .json()
            .await
            .map_err(|_| NookError::ICloud("Invalid CloudKit create response".into()))?;
        if reply.create_conflict(&name) {
            return self.confirm_event(checked).await;
        }
        match reply.lookup(self.target, &name)? {
            RecordLookup::Loaded(record) => self.verify_record(&record, checked),
            RecordLookup::Missing => Err(NookError::CloudInventoryConflict),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::wire::{ICloudFieldValue, ICloudRecordReference, ICloudZone};
    use super::super::{ICLOUD_CONTENT_FIELD, ICLOUD_LOCATION_FIELD};
    use super::*;
    use nook_core::{ICloudShareRole, ICloudSharedTarget};
    use serde::Deserialize;
    use std::collections;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Deserialize)]
    struct CreateBody {
        #[serde(rename = "zoneID")]
        zone: ICloudZone,
        operations: Vec<CreateOperation>,
    }

    #[derive(Deserialize)]
    struct CreateOperation {
        record: CreateRecord,
    }

    #[derive(Deserialize)]
    struct CreateRecord {
        parent: ICloudRecordReference,
        fields: collections::HashMap<String, ICloudFieldValue>,
    }

    struct SharedTargetFixture(ICloudSharedTarget);

    impl SharedTargetFixture {
        fn new(role: ICloudShareRole) -> anyhow::Result<Self> {
            Ok(Self(ICloudSharedTarget::new(
                role,
                "shared-zone",
                "owner-record",
                "shared-root",
                "share-guid",
            )?))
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
    fn shared_event_create_is_scoped_to_the_shared_root_hierarchy() -> anyhow::Result<()> {
        let target = SharedTargetFixture::new(ICloudShareRole::Participant)?.0;
        let event_id = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        let body = ICloudEventStore::icloud_event_create_body(
            &target,
            "vault:store_abcdefghijk",
            &event_id,
            "nook-event-test",
            "encrypted-event",
        );

        let body: CreateBody = serde_json::from_str(&serde_json::to_string(&body)?)?;
        let zone = body.zone;
        assert_eq!(zone.zone_name, "shared-zone");
        assert_eq!(zone.owner_record_name, "owner-record");
        let record = &body
            .operations
            .first()
            .ok_or_else(|| anyhow::anyhow!("shared event operation must be present"))?
            .record;
        let parent = &record.parent;
        assert_eq!(parent.record_name, "shared-root");
        assert_eq!(
            record
                .fields
                .get(ICLOUD_CONTENT_FIELD)
                .ok_or_else(|| anyhow::anyhow!("content field must be present"))?
                .value,
            "encrypted-event"
        );
        // The record names the log it belongs to, so a vault can be listed and
        // deleted on its own.
        assert_eq!(
            record
                .fields
                .get(ICLOUD_LOCATION_FIELD)
                .ok_or_else(|| anyhow::anyhow!("location field must be present"))?
                .value,
            "vault:store_abcdefghijk"
        );
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod fetch_tests {
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::event_store::EventStore;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::test_fixtures::WasmFixture;
    use wasm_bindgen_test::wasm_bindgen_test;

    const LOOKUP: &str = "records/lookup";
    const MODIFY: &str = "records/modify";

    fn existing(fixture: &EventFixture, content: &str) -> anyhow::Result<String> {
        let target = super::super::owner_share_fixture()?;
        let namespace = "vault:store_testtoken11:idn_abcdefghijk";
        let name = ICloudEventStore::icloud_event_record_name(namespace, &fixture.event_id);
        let body = ICloudEventStore::icloud_event_create_body(
            &target,
            namespace,
            &fixture.event_id,
            &name,
            content,
        );
        let [operation] = body.payload.operations;
        Ok(format!(
            r#"{{"records":[{}]}}"#,
            serde_json::to_string(&operation.record)?
        ))
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn put_creates_absent_events_and_accepts_identical_ones() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let location = nook_core::PlacedNamespace::vault(
            nook_core::IdentityId::parse("idn_abcdefghijk")?,
            nook_core::StoreId::parse("store_testtoken11")?,
        );
        let web_token = WasmFixture::secret("web-token")?;
        let store = ICloudEventStore {
            web_auth_token: &web_token,
            target: &super::super::owner_share_fixture()?,
            placed: &location,
        };
        let stub = FetchStub::install(vec![
            FetchRoute::ok("POST", LOOKUP, r#"{"records":[]}"#),
            FetchRoute::ok(
                "POST",
                MODIFY,
                &existing(&fixture, str::from_utf8(&fixture.bytes)?)?,
            ),
        ])?;
        store
            .put_checked(fixture.checked(location.location())?)
            .await?;
        assert_eq!(stub.calls().len(), 2);
        drop(stub);

        let content = str::from_utf8(&fixture.bytes)?;
        let stub = FetchStub::install(vec![FetchRoute::ok(
            "POST",
            LOOKUP,
            &existing(&fixture, content)?,
        )])?;
        store
            .put_checked(fixture.checked(location.location())?)
            .await?;
        assert_eq!(stub.calls().len(), 1);
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::ok(
            "POST",
            LOOKUP,
            &existing(&fixture, "different")?,
        )])?;
        assert!(
            store
                .put_checked(fixture.checked(location.location())?)
                .await
                .is_err()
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
    async fn create_conflicts_recheck_the_stored_record() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let location = nook_core::PlacedNamespace::vault(
            nook_core::IdentityId::parse("idn_abcdefghijk")?,
            nook_core::StoreId::parse("store_testtoken11")?,
        );
        let web_token = WasmFixture::secret("web-token")?;
        let store = ICloudEventStore {
            web_auth_token: &web_token,
            target: &super::super::owner_share_fixture()?,
            placed: &location,
        };
        let content = str::from_utf8(&fixture.bytes)?;
        let name =
            ICloudEventStore::icloud_event_record_name(&location.cloudkit_tag(), &fixture.event_id);
        let exists =
            format!(r#"{{"records":[{{"serverErrorCode":"EXISTS","recordName":"{name}"}}]}}"#);
        let stub = FetchStub::install(vec![
            FetchRoute::ok("POST", LOOKUP, r#"{"records":[]}"#),
            FetchRoute::ok("POST", MODIFY, &exists),
            FetchRoute::ok("POST", LOOKUP, &existing(&fixture, content)?),
        ])?;
        store
            .put_checked(fixture.checked(location.location())?)
            .await?;
        assert_eq!(stub.calls().len(), 3);
        drop(stub);

        let conflict = FetchRoute {
            method: "POST",
            url_contains: MODIFY.to_owned(),
            status: 409,
            body: r#"{"serverErrorCode":"ALREADY_EXISTS"}"#.to_owned(),
        };
        let stub = FetchStub::install(vec![
            FetchRoute::ok("POST", LOOKUP, r#"{"records":[]}"#),
            conflict,
            FetchRoute::ok("POST", LOOKUP, &existing(&fixture, content)?),
        ])?;
        store
            .put_checked(fixture.checked(location.location())?)
            .await?;
        assert_eq!(stub.calls().len(), 3);
        drop(stub);

        let conflict = FetchRoute {
            method: "POST",
            url_contains: MODIFY.to_owned(),
            status: 409,
            body: r#"{"serverErrorCode":"ALREADY_EXISTS"}"#.to_owned(),
        };
        let stub = FetchStub::install(vec![
            FetchRoute::ok("POST", LOOKUP, r#"{"records":[]}"#),
            conflict,
            FetchRoute::ok("POST", LOOKUP, &existing(&fixture, "different")?),
        ])?;
        assert!(
            store
                .put_checked(fixture.checked(location.location())?)
                .await
                .is_err()
        );
        drop(stub);

        let _stub = FetchStub::install(vec![
            FetchRoute::ok("POST", LOOKUP, r#"{"records":[]}"#),
            FetchRoute::failing("POST", MODIFY, 500),
        ])?;
        assert!(
            store
                .put_checked(fixture.checked(location.location())?)
                .await
                .is_err()
        );
        Ok(())
    }
}
