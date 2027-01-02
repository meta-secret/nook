//! Writing immutable event records to `CloudKit`: an existing record must
//! match the event byte for byte, and a create conflict is re-checked.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::diagnostics::{CloudKitQuery, CloudKitRequest};
use crate::storage::provider_request::{ProviderOperationError, ProviderRequestExt, ResponseError};
use nook_core::{EventCopyComparison, EventStorageText, ICloudRequest, ProtocolViolation};
use reqwest::Client;

use super::wire::{
    EventIdentity, FieldText, ICloudCreate, ICloudCreateOperation, ICloudCreateRecord,
    ICloudEventContent, ICloudEventFields, ICloudEventIdentity, ICloudRecord,
    ICloudRecordReference, ICloudRecordsResponse, ICloudTextField, RecordLookup, ZoneRequest,
};
use super::{ICLOUD_EVENT_RECORD_TYPE, ICloudEventStore};
use crate::NookError;
use crate::storage::checked_event_write::CheckedEventWrite;

/// A checked event addressed within the selected share. The operation,
/// conflict lookup and reply check all use this one record name.
pub(super) struct CloudKitWrite<'a> {
    store: &'a ICloudEventStore<'a>,
    checked: &'a CheckedEventWrite<'a>,
    name: String,
}

impl ICloudEventStore<'_> {
    pub(super) fn bind<'a>(
        &'a self,
        checked: &'a CheckedEventWrite<'a>,
    ) -> Result<CloudKitWrite<'a>, NookError> {
        match checked.location() {
            location if location == self.placed.location() => Ok(CloudKitWrite {
                store: self,
                checked,
                name: Self::icloud_event_record_name(
                    &self.placed.cloudkit_tag(),
                    checked.event_id(),
                ),
            }),
            _ => Err(NookError::CloudInventoryConflict),
        }
    }
}

impl<'a> TryFrom<&'a CloudKitWrite<'_>> for ZoneRequest<'a, ICloudCreate<'a>> {
    type Error = NookError;

    fn try_from(write: &'a CloudKitWrite<'_>) -> Result<Self, Self::Error> {
        let value = EventStorageText::try_from(write.checked.storage())
            .map_err(ProviderOperationError::CloudKitEvent)?;
        let target = write.store.target;
        let record = ICloudCreateRecord {
            record_type: ICLOUD_EVENT_RECORD_TYPE,
            record_name: &write.name,
            fields: ICloudEventFields {
                location: ICloudTextField {
                    value: write.store.placed.cloudkit_tag(),
                },
                event_id: ICloudEventIdentity {
                    value: write.event_id(),
                },
                content: ICloudEventContent { value },
            },
            parent: ICloudRecordReference {
                record_name: target.root_record_name.clone(),
            },
        };
        Ok(ICloudEventStore::with_icloud_zone(
            ICloudCreate {
                operations: [ICloudCreateOperation::Create { record }],
            },
            target,
        ))
    }
}

impl CloudKitWrite<'_> {
    pub(super) fn event_id(&self) -> &nook_core::EventId {
        self.checked.event_id()
    }

    fn verify_record(
        self,
        record: &ICloudRecord,
        operation: ICloudRequest,
    ) -> Result<(), NookError> {
        let content = match (record.location(), record.event_id()) {
            (FieldText::Text(location), EventIdentity::Declared(id))
                if location == self.store.placed.cloudkit_tag() && &id == self.event_id() =>
            {
                record.content()
            }
            (_, EventIdentity::Invalid(source)) => {
                return Err(operation.response_error(ResponseError::Diverged(source)));
            }
            _ => return Err(operation.protocol(ProtocolViolation::EventContentDiverged)),
        };
        let FieldText::Text(text) = content else {
            return Err(operation.protocol(ProtocolViolation::EventContentDiverged));
        };
        match self
            .checked
            .compare(&text.into_bytes().into())
            .map_err(|source| operation.response_error(ResponseError::Diverged(source)))?
        {
            EventCopyComparison::KeepExisting | EventCopyComparison::PreferIncoming => Ok(()),
            EventCopyComparison::Diverged => {
                Err(operation.protocol(ProtocolViolation::EventContentDiverged))
            }
        }
    }

    pub(super) async fn confirm(self) -> Result<(), NookError> {
        let existing = self.store.lookup_record(self.event_id()).await?;
        match existing {
            RecordLookup::Loaded(record) => {
                self.verify_record(&record, ICloudRequest::RecordLookup)
            }
            RecordLookup::Missing => Err(NookError::CloudInventoryConflict),
        }
    }

    /// A successful HTTP status alone cannot acknowledge the operation.
    pub(super) async fn create(self) -> Result<(), NookError> {
        let operation = ICloudRequest::RecordSave;
        let request = Client::new()
            .post(ICloudEventStore::icloud_database_url(
                self.store.target,
                "records/modify",
            ))
            .query(&CloudKitQuery::from(self.store.web_auth_token))
            .json(&ZoneRequest::<ICloudCreate<'_>>::try_from(&self)?);
        let response = operation.send(request).await?;
        let reply: ICloudRecordsResponse = match response.status() {
            reqwest::StatusCode::CONFLICT => return self.confirm().await,
            status if status.is_success() => operation.decode(response).await?,
            status => return Err(operation.answered(status)),
        };
        if reply.create_conflict(&self.name) {
            return self.confirm().await;
        }
        match reply
            .lookup(self.store.target, &self.name)
            .map_err(|cause| operation.failure(cause))?
        {
            RecordLookup::Loaded(record) => self.verify_record(&record, operation),
            RecordLookup::Missing => Err(NookError::CloudInventoryConflict),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::SharedTargetFixture;
    use super::super::wire::{EventField, ICloudFieldValue, ICloudRecordReference, ICloudZone};
    use super::*;
    use nook_core::{EventId, ICloudShareRole};
    use serde::Deserialize;
    use std::collections;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Deserialize)]
    struct CreateBody<'a> {
        #[serde(rename = "zoneID", borrow)]
        zone: ICloudZone<'a>,
        operations: Vec<CreateOperation>,
    }

    #[derive(Deserialize)]
    struct CreateOperation {
        #[serde(rename = "operationType")]
        operation: String,
        record: CreateRecord,
    }

    #[derive(Deserialize)]
    struct CreateRecord {
        parent: ICloudRecordReference,
        fields: collections::HashMap<EventField, ICloudFieldValue>,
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
        let SharedTargetFixture(target) =
            SharedTargetFixture::try_from(ICloudShareRole::Participant)?;
        let fixture = crate::storage::checked_event_write::tests::EventFixture::new()?;
        let placed = nook_core::PlacedNamespace::vault(
            nook_core::KeyringId::parse("idn_abcdefghijk")?,
            nook_core::StoreId::parse("store_testtoken11")?,
        );
        let store = ICloudEventStore {
            web_auth_token: &nook_core::ProviderSecretText::try_from("web-token".to_owned())?,
            target: &target,
            placed: &placed,
        };
        let checked = fixture.checked(placed.location())?;
        let write = store.bind(&checked)?;
        let body = ZoneRequest::<ICloudCreate<'_>>::try_from(&write)?;
        let encoded = serde_json::to_string(&body)?;
        let body: CreateBody<'_> = serde_json::from_str(&encoded)?;
        let zone = body.zone;
        assert_eq!(zone.zone_name, "shared-zone");
        assert_eq!(zone.owner_record_name, "owner-record");
        let [operation] = body.operations.as_slice() else {
            anyhow::bail!("expected a single shared event operation")
        };
        assert_eq!(operation.operation, "create");
        let record = &operation.record;
        let parent = &record.parent;
        assert_eq!(parent.record_name, "shared-root");
        let identity = record
            .fields
            .get(&EventField::EventId)
            .map(|field| EventId::parse(&field.value))
            .transpose()?;
        assert_eq!(identity.as_ref(), Some(&fixture.event_id));
        assert_eq!(
            record
                .fields
                .get(&EventField::Content)
                .ok_or_else(|| anyhow::anyhow!("content field must be present"))?
                .value,
            std::str::from_utf8(&fixture.bytes)?
        );
        // The record names the log it belongs to, so a vault can be listed and
        // deleted on its own.
        assert_eq!(
            record
                .fields
                .get(&EventField::Location)
                .ok_or_else(|| anyhow::anyhow!("location field must be present"))?
                .value,
            "vault:store_testtoken11:idn_abcdefghijk"
        );
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod fetch_tests {
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use nook_core::{EventStorageBytes, ProviderSecretText};
    use serde::Serialize;
    use std::error::Error;
    use wasm_bindgen_test::wasm_bindgen_test;

    const LOOKUP: &str = "records/lookup";
    const MODIFY: &str = "records/modify";

    #[derive(Serialize)]
    struct ExistingRecords<'a> {
        records: [ICloudCreateRecord<'a>; 1],
    }

    impl EventFixture {
        fn existing(&self, content: &str) -> anyhow::Result<String> {
            let location = nook_core::PlacedNamespace::vault(
                nook_core::KeyringId::parse("idn_abcdefghijk")?,
                nook_core::StoreId::parse("store_testtoken11")?,
            );
            let store = ICloudEventStore {
                web_auth_token: &ProviderSecretText::try_from("web-token".to_owned())?,
                target: &super::super::owner_share_fixture()?,
                placed: &location,
            };
            let checked = self.checked(location.location())?;
            let write = store.bind(&checked)?;
            let replay = EventStorageBytes::from(Vec::from(content));
            let [ICloudCreateOperation::Create { mut record }] =
                ZoneRequest::<ICloudCreate<'_>>::try_from(&write)?
                    .payload
                    .operations;
            record.fields.content.value = EventStorageText::try_from(&replay)?;
            Ok(serde_json::to_string(&ExistingRecords {
                records: [record],
            })?)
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
    async fn publication_creates_once_and_confirms_only_identical_replays() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let location = nook_core::PlacedNamespace::vault(
            nook_core::KeyringId::parse("idn_abcdefghijk")?,
            nook_core::StoreId::parse("store_testtoken11")?,
        );
        let web_token = ProviderSecretText::try_from("web-token".to_owned())?;
        let store = ICloudEventStore {
            web_auth_token: &web_token,
            target: &super::super::owner_share_fixture()?,
            placed: &location,
        };
        let stub = FetchStub::install(vec![FetchRoute::ok(
            "POST",
            MODIFY,
            &fixture.existing(std::str::from_utf8(&fixture.bytes)?)?,
        )])?;
        store
            .bind(&fixture.checked(location.location())?)?
            .create()
            .await?;
        assert_eq!(stub.calls().len(), 1);
        drop(stub);

        let content = std::str::from_utf8(&fixture.bytes)?;
        let stub = FetchStub::install(vec![FetchRoute::ok(
            "POST",
            LOOKUP,
            &fixture.existing(content)?,
        )])?;
        store
            .bind(&fixture.checked(location.location())?)?
            .confirm()
            .await?;
        assert_eq!(stub.calls().len(), 1);
        drop(stub);

        let padded = fixture.existing(content)?.replace(
            r#""event_id":{"value":"sha256u:"#,
            r#""event_id":{"value":" sha256u:"#,
        );
        let stub = FetchStub::install(vec![FetchRoute::ok("POST", LOOKUP, &padded)])?;
        let Err(NookError::Provider(failure)) = store
            .bind(&fixture.checked(location.location())?)?
            .confirm()
            .await
        else {
            anyhow::bail!("expected rejection of the padded replay identity")
        };
        assert_eq!(
            failure.cause,
            nook_core::ProviderFailureCause::Protocol(ProtocolViolation::EventContentDiverged)
        );
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::ok(
            "POST",
            LOOKUP,
            &fixture.existing("different")?,
        )])?;
        let Err(error) = store
            .bind(&fixture.checked(location.location())?)?
            .confirm()
            .await
        else {
            anyhow::bail!("malformed stored content must reject replay")
        };
        assert!(matches!(
            nook_core::NookFailure::from(&error),
            nook_core::NookFailure::Provider(nook_core::ProviderFailure {
                cause: nook_core::ProviderFailureCause::Protocol(
                    ProtocolViolation::EventContentDiverged
                ),
                ..
            })
        ));
        assert!(
            error
                .source()
                .and_then(Error::source)
                .and_then(Error::source)
                .is_some_and(|cause| cause.is::<nook_core::EventError>())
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
            nook_core::KeyringId::parse("idn_abcdefghijk")?,
            nook_core::StoreId::parse("store_testtoken11")?,
        );
        let web_token = ProviderSecretText::try_from("web-token".to_owned())?;
        let store = ICloudEventStore {
            web_auth_token: &web_token,
            target: &super::super::owner_share_fixture()?,
            placed: &location,
        };
        let content = std::str::from_utf8(&fixture.bytes)?;
        let name =
            ICloudEventStore::icloud_event_record_name(&location.cloudkit_tag(), &fixture.event_id);
        let exists =
            format!(r#"{{"records":[{{"serverErrorCode":"EXISTS","recordName":"{name}"}}]}}"#);
        let stub = FetchStub::install(vec![
            FetchRoute::ok("POST", MODIFY, &exists),
            FetchRoute::ok("POST", LOOKUP, &fixture.existing(content)?),
        ])?;
        store
            .bind(&fixture.checked(location.location())?)?
            .create()
            .await?;
        assert_eq!(stub.calls().len(), 2);
        drop(stub);

        let conflict = FetchRoute {
            method: "POST",
            url_contains: MODIFY.to_owned(),
            status: 409,
            body: r#"{"serverErrorCode":"ALREADY_EXISTS"}"#.to_owned(),
        };
        let stub = FetchStub::install(vec![
            conflict,
            FetchRoute::ok("POST", LOOKUP, &fixture.existing(content)?),
        ])?;
        store
            .bind(&fixture.checked(location.location())?)?
            .create()
            .await?;
        assert_eq!(stub.calls().len(), 2);
        drop(stub);

        let conflict = FetchRoute {
            method: "POST",
            url_contains: MODIFY.to_owned(),
            status: 409,
            body: r#"{"serverErrorCode":"ALREADY_EXISTS"}"#.to_owned(),
        };
        let stub = FetchStub::install(vec![
            conflict,
            FetchRoute::ok("POST", LOOKUP, &fixture.existing("different")?),
        ])?;
        assert!(
            store
                .bind(&fixture.checked(location.location())?)?
                .create()
                .await
                .is_err()
        );
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::failing("POST", MODIFY, 500)])?;
        assert!(
            store
                .bind(&fixture.checked(location.location())?)?
                .create()
                .await
                .is_err()
        );
        Ok(())
    }
}
