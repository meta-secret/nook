//! iCloud `CloudKit` shared-zone adapter for immutable event records.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::provider_request::{ProviderRequestExt, ResponseError};
use diagnostics::{CloudKitQuery, CloudKitRequest};
use nook_core::{AnswerDefect, ICloudRequest, ICloudViolation, ProviderSecretText};
use reqwest::Client;
#[cfg(test)]
use std::collections;
use std::str;

use super::event_store::EventStore;
use super::remote_event::RemoteEventRead;
use crate::NookError;
use nook_core::{EventId, ICloudShareRole, ICloudSharedTarget, PlacedNamespace};
use serde::Serialize;
use std::collections::BTreeSet;

pub(crate) struct ICloudEventStore<'a> {
    pub(crate) web_auth_token: &'a ProviderSecretText,
    pub(crate) target: &'a ICloudSharedTarget,
    /// The keyring log or vault these records belong to.
    pub(crate) placed: &'a PlacedNamespace,
}

mod changes;
pub(crate) use changes::{
    ICloudCheckpoint, ICloudDiscovery, ICloudDiscoveryRequest, ICloudListing,
};
mod diagnostics;
mod event_write;
mod namespace;
mod publication;
pub(crate) use publication::ICloudPublication;
mod vault_listing;
pub(crate) use vault_listing::ICloudLocation;
mod wire;
#[cfg(test)]
use wire::{EventField, ICloudFieldValue, ICloudRecord, RecordFields, ReturnedField};
use wire::{
    EventIdentity, FieldText, ICloudLookup, ICloudQuery, ICloudQueryPage, ICloudQueryResponse,
    ICloudQueryResult, ICloudRecordReference, ICloudRecordsResponse, ICloudZone, QueryCompletion,
    QueryPages, RecordLookup, ZoneRequest,
};

pub(super) const ICLOUD_CONTAINER_ID: &str = match option_env!("NOOK_ICLOUD_CONTAINER_ID") {
    Some(value) => value,
    None => "iCloud.metasecret.project.com",
};
const ICLOUD_API_TOKEN: &str = match option_env!("NOOK_ICLOUD_API_TOKEN") {
    Some(value) => value,
    None => "c31649c685f5f589c1c66f867ab2c013b6765d01e6bda454ec28d246ca4dc7d0",
};
pub(super) const ICLOUD_ENVIRONMENT: &str = match option_env!("NOOK_ICLOUD_ENVIRONMENT") {
    Some(value) => value,
    None => "production",
};
const ICLOUD_EVENT_RECORD_TYPE: wire::RecordKind = wire::RecordKind::NookLogEvent;

/// An owner share every adapter test routes through.
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
fn owner_share_fixture() -> Result<ICloudSharedTarget, nook_core::ValidationError> {
    ICloudSharedTarget::new(ICloudShareRole::Owner, "zone", "owner", "root", "guid")
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
fn owner_caller_fixture() -> crate::storage::fetch_stub::FetchRoute {
    crate::storage::fetch_stub::FetchRoute::ok(
        "GET",
        "/public/users/caller",
        r#"{"users":[{"userRecordName":"owner"}]}"#,
    )
}

impl ICloudEventStore<'_> {
    /// The share owner reaches its zone through its private database; every
    /// participant reaches it through its shared database.
    fn icloud_database_url(target: &ICloudSharedTarget, path: &str) -> String {
        let database = match target.role {
            ICloudShareRole::Owner => "private",
            ICloudShareRole::Participant => "shared",
        };
        format!(
            "https://api.apple-cloudkit.com/database/1/{ICLOUD_CONTAINER_ID}/{ICLOUD_ENVIRONMENT}/{database}/{path}"
        )
    }

    fn with_icloud_zone<T: Serialize>(
        payload: T,
        target: &ICloudSharedTarget,
    ) -> ZoneRequest<'_, T> {
        ZoneRequest {
            payload,
            zone: ICloudZone::from(target),
        }
    }
}

impl ICloudEventStore<'_> {
    /// One record per event and log: the same event id never collides
    /// across namespaces.
    fn icloud_event_record_name(namespace: &str, event_id: &EventId) -> String {
        format!(
            "nook.{}.{}",
            namespace.replace(':', "."),
            event_id.encoded_digest()
        )
    }
}

impl ICloudEventStore<'_> {
    async fn lookup_record(&self, id: &EventId) -> Result<RecordLookup, NookError> {
        let target = self.target;
        let web_auth_token = self.web_auth_token;
        let record_name = Self::icloud_event_record_name(&self.placed.cloudkit_tag(), id);
        const PATH: &str = "records/lookup";
        let client = Client::new();
        let body = Self::with_icloud_zone(
            ICloudLookup {
                records: [ICloudRecordReference {
                    record_name: record_name.clone(),
                }],
            },
            target,
        );
        let request = client
            .post(Self::icloud_database_url(target, PATH))
            .header("Content-Type", "application/json")
            .query(&CloudKitQuery::from(web_auth_token));
        let operation = ICloudRequest::RecordLookup;
        let reply: ICloudRecordsResponse = operation.json(request.json(&body)).await?;
        reply
            .lookup(target, &record_name)
            .map_err(|cause| operation.failure(cause))
    }

    async fn list_icloud_event_ids(&self) -> Result<BTreeSet<EventId>, NookError> {
        let web_auth_token = self.web_auth_token;
        let target = self.target;
        let namespace = self.placed.cloudkit_tag();
        let client = Client::new();
        let mut event_ids = BTreeSet::new();
        let mut pages = QueryPages::default();

        const PATH: &str = "records/query";

        loop {
            let body = Self::with_icloud_zone(
                ICloudQueryPage {
                    query: ICloudQuery {
                        record_type: ICLOUD_EVENT_RECORD_TYPE,
                        filter_by: vec![wire::Comparator::Equals.on_location(namespace.clone())],
                    },
                    results_limit: 200,
                    continuation_marker: pages.current.clone(),
                },
                target,
            );

            let request = client
                .post(Self::icloud_database_url(target, PATH))
                .header("Content-Type", "application/json")
                .query(&CloudKitQuery::from(web_auth_token));
            let operation = ICloudRequest::RecordQuery;
            let reply: ICloudQueryResult = operation.json(request.json(&body)).await?;
            let ICloudQueryResponse {
                records,
                continuation_marker: completion,
            } = match reply {
                ICloudQueryResult::Page(page) => page,
                ICloudQueryResult::Refused { code } => {
                    return Err(operation.violation(code.into()));
                }
            };
            let records = records.into_iter();
            tracing::info!(
                scope = "wasm-icloud",
                operation = ?operation,
                returned_records = records.len(),
                continuation_returned = matches!(completion, QueryCompletion::Continue(_)),
                "CloudKit event query parsed"
            );
            for record in records {
                if let EventIdentity::Declared(id) | EventIdentity::Padded(id) = record.event_id() {
                    if record.location() != FieldText::Text(namespace.clone())
                        || record.record_name != Self::icloud_event_record_name(&namespace, &id)
                    {
                        return Err(NookError::CloudInventoryConflict);
                    }
                    event_ids.insert(id);
                }
            }
            pages = match completion {
                QueryCompletion::Complete => break,
                QueryCompletion::Continue(marker) => pages.advance(marker)?,
            };
        }
        tracing::info!(
            scope = "wasm-icloud",
            event_count = event_ids.len(),
            "CloudKit event ids listed"
        );
        Ok(event_ids)
    }

    /// A lookup answered with no record reads as an event the namespace does
    /// not hold.
    async fn read_icloud_event(&self, event_id: &EventId) -> Result<RemoteEventRead, NookError> {
        tracing::info!(scope = "wasm-icloud", "CloudKit event fetch started");
        let record = match self.lookup_record(event_id).await? {
            RecordLookup::Loaded(record) => record,
            RecordLookup::Missing => return Ok(RemoteEventRead::Unavailable),
        };
        if record.location() != FieldText::Text(self.placed.cloudkit_tag()) {
            return Err(
                ICloudRequest::RecordLookup.violation(ICloudViolation::EventLocationMismatch)
            );
        }
        match record.event_id() {
            EventIdentity::Declared(id) if &id == event_id => {}
            EventIdentity::Missing => {
                return Err(ICloudRequest::RecordLookup.malformed(AnswerDefect::UnexpectedShape));
            }
            EventIdentity::Invalid(source) => {
                return Err(
                    ICloudRequest::RecordLookup.response_error(ResponseError::Identity(source))
                );
            }
            EventIdentity::Declared(_) | EventIdentity::Padded(_) => {
                return Err(ICloudRequest::RecordLookup.violation(ICloudViolation::EventIdMismatch));
            }
        }
        let content = match record.content() {
            FieldText::Text(content) => content,
            FieldText::Unset => {
                return Err(ICloudRequest::RecordLookup.malformed(AnswerDefect::UnexpectedShape));
            }
        };
        tracing::info!(
            scope = "wasm-icloud",
            content_len = content.len(),
            "CloudKit event fetch completed"
        );
        Ok(RemoteEventRead::Retrieved(content.into_bytes().into()))
    }
}

impl EventStore for ICloudEventStore<'_> {
    async fn event_ids(&self) -> Result<BTreeSet<EventId>, NookError> {
        self.list_icloud_event_ids().await
    }

    async fn read(&self, event_id: &EventId) -> Result<RemoteEventRead, NookError> {
        self.read_icloud_event(event_id).await
    }

    async fn delete_events(&self) -> Result<(), NookError> {
        self.delete_icloud_namespace().await
    }
}

#[cfg(test)]
struct SharedTargetFixture(ICloudSharedTarget);

#[cfg(test)]
impl TryFrom<ICloudShareRole> for SharedTargetFixture {
    type Error = nook_core::ValidationError;

    fn try_from(role: ICloudShareRole) -> Result<Self, Self::Error> {
        Ok(Self(ICloudSharedTarget::new(
            role,
            "shared-zone",
            "owner-record",
            "shared-root",
            "share-guid",
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct QuerySelector {
        field_name: EventField,
    }

    /// `CloudKit`'s answers: a query page may omit its records and its marker,
    /// a record may omit its fields; a lookup or modify answer always names
    /// its records, and a field object always carries its value.
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn cloudkit_answers_decode_documented_absence_and_refuse_the_rest() -> anyhow::Result<()> {
        let last: ICloudQueryResponse = serde_json::from_str("{}")?;
        assert_eq!(last.records.into_iter().len(), 0);
        assert_eq!(last.continuation_marker, QueryCompletion::Complete);
        let more: ICloudQueryResponse = serde_json::from_str(
            r#"{"records":[{"recordName":"r"}],"continuationMarker":"next"}"#,
        )?;
        assert_eq!(
            more.continuation_marker,
            QueryCompletion::Continue("next".to_owned())
        );
        assert!(matches!(
            more.records.into_iter().next().map(|record| record.fields),
            Some(RecordFields::Undisclosed)
        ));
        let null: ICloudQueryResponse =
            serde_json::from_str(r#"{"records":null,"continuationMarker":null}"#)?;
        assert_eq!(null.continuation_marker, QueryCompletion::Complete);
        // Provider extensions are distinct and still require a text value.
        let extended: ICloudRecord = serde_json::from_str(
            r#"{"recordName":"r","fields":{"location":{"value":"share-root"},"eventId":{"value":"future"},"extra":{"value":"another"}}}"#,
        )?;
        assert_eq!(
            extended.location(),
            FieldText::Text("share-root".to_owned())
        );
        assert!(matches!(extended.event_id(), EventIdentity::Missing));
        assert!(matches!(extended.fields, RecordFields::Declared(fields) if fields.len() == 3));
        assert!(
            serde_json::from_str::<ICloudRecord>(r#"{"recordName":"r","fields":{"extra":{}}}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<ICloudRecordsResponse>("{}").is_err());
        assert!(
            serde_json::from_str::<ICloudRecordsResponse>(
                r#"{"records":[{"recordName":"r","fields":{"content":{}}}]}"#
            )
            .is_err()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn shared_database_scope_depends_on_account_role() -> anyhow::Result<()> {
        let SharedTargetFixture(owner) = SharedTargetFixture::try_from(ICloudShareRole::Owner)?;
        let SharedTargetFixture(participant) =
            SharedTargetFixture::try_from(ICloudShareRole::Participant)?;
        assert!(
            ICloudEventStore::icloud_database_url(&owner, "records/query")
                .contains("/private/records/query")
        );
        assert!(
            ICloudEventStore::icloud_database_url(&participant, "records/query")
                .contains("/shared/records/query")
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn icloud_helpers_cover_digest_scope_query_and_record_projection() -> anyhow::Result<()> {
        let digest = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";

        let SharedTargetFixture(shared) =
            SharedTargetFixture::try_from(ICloudShareRole::Participant)?;
        let zone = ICloudZone::from(&shared);
        assert_eq!(zone.zone_name, "shared-zone");
        assert_eq!(zone.owner_record_name, "owner-record");
        let zoned = ICloudEventStore::with_icloud_zone(
            ICloudLookup {
                records: [ICloudRecordReference {
                    record_name: "record".to_owned(),
                }],
            },
            &shared,
        );
        assert_eq!(zoned.zone, zone);
        for comparator in [wire::Comparator::Equals, wire::Comparator::BeginsWith] {
            let filter = comparator.on_location("vault:store_abcdefghijk".to_owned());
            let selector: QuerySelector = serde_json::from_str(&serde_json::to_string(&filter)?)?;
            assert_eq!(selector.field_name, EventField::Location);
        }

        let token = ProviderSecretText::try_from("  web-token  ".to_owned())?;
        let request = Client::new()
            .get("https://api.apple-cloudkit.com/")
            .query(&CloudKitQuery::from(&token))
            .build()?;
        let mut query = request.url().query_pairs();
        assert_eq!(
            query.next().map(|(name, _)| name),
            Some("ckAPIToken".into())
        );
        assert_eq!(
            query.next(),
            Some(("ckWebAuthToken".into(), "web-token".into()))
        );
        assert_eq!(query.next(), None);

        let raw_id = format!("sha256u:{digest}");
        let event_id = EventId::parse(&raw_id)?;
        // The same event in two logs gets two records.
        let record_name =
            ICloudEventStore::icloud_event_record_name("vault:store_abcdefghijk", &event_id);
        assert_eq!(
            record_name,
            format!("nook.vault.store_abcdefghijk.{digest}")
        );
        assert_ne!(
            record_name,
            ICloudEventStore::icloud_event_record_name("identity:idn_abcdefghijk", &event_id)
        );
        let record = ICloudRecord {
            record_name: record_name.clone(),
            fields: RecordFields::Declared(collections::HashMap::from([
                (
                    ReturnedField::Event(EventField::Content),
                    ICloudFieldValue {
                        value: "encrypted".to_owned(),
                    },
                ),
                (
                    ReturnedField::Event(EventField::EventId),
                    ICloudFieldValue { value: raw_id },
                ),
                (
                    ReturnedField::Event(EventField::Location),
                    ICloudFieldValue {
                        value: "vault:store_abcdefghijk".to_owned(),
                    },
                ),
            ])),
        };
        assert_eq!(record.content(), FieldText::Text("encrypted".to_owned()));
        assert_eq!(
            record.location(),
            FieldText::Text("vault:store_abcdefghijk".to_owned())
        );
        assert!(matches!(record.event_id(), EventIdentity::Declared(id) if id == event_id));

        // An event id is only ever read from its field, never from the name.
        let undisclosed = ICloudRecord {
            record_name,
            fields: RecordFields::Undisclosed,
        };
        assert!(matches!(undisclosed.event_id(), EventIdentity::Missing));
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod fetch_tests {
    use super::*;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use wasm_bindgen_test::wasm_bindgen_test;

    const QUERY: &str = "records/query";
    const LOOKUP: &str = "records/lookup";

    fn event_record(event_id: &str, content: &str) -> String {
        format!(
            r#"{{"recordName":"nook.vault.store_abcdefghijk.idn_abcdefghijk.{}","recordType":"NookLogEvent","parent":{{"recordName":"root"}},"fields":{{"location":{{"value":"vault:store_abcdefghijk:idn_abcdefghijk"}},"event_id":{{"value":"{event_id}"}},"content":{{"value":"{content}"}}}}}}"#,
            event_id.trim_start_matches("sha256u:")
        )
    }

    fn event_id(fill: char) -> anyhow::Result<EventId> {
        Ok(EventId::parse(&format!(
            "sha256u:{}",
            fill.to_string().repeat(43)
        ))?)
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn event_ids_page_and_skip_undeclared_records() -> anyhow::Result<()> {
        let location = nook_core::PlacedNamespace::vault(
            nook_core::KeyringId::parse("idn_abcdefghijk")?,
            nook_core::StoreId::parse("store_abcdefghijk")?,
        );
        let (a, b) = (event_id('A')?, event_id('E')?);
        let first = format!(
            r#"{{"records":[{},{},{{"recordName":"bare"}}],"continuationMarker":"more"}}"#,
            event_record(b.as_str(), "b"),
            event_record("not-an-event", "x"),
        );
        let second = format!(
            r#"{{"records":[{},{}]}}"#,
            // Listing accepts a padded field while the record name remains canonical.
            event_record(a.as_str(), "a").replace("sha256u:", " sha256u:"),
            event_record(b.as_str(), "b")
        );
        let stub = FetchStub::install(vec![
            FetchRoute::ok("POST", QUERY, &first),
            FetchRoute::ok("POST", QUERY, &second),
        ])?;
        let web_token = ProviderSecretText::try_from("web-token".to_owned())?;
        let store = ICloudEventStore {
            web_auth_token: &web_token,
            target: &super::owner_share_fixture()?,
            placed: &location,
        };
        assert_eq!(store.list_icloud_event_ids().await?, BTreeSet::from([a, b]));
        assert_eq!(stub.calls().len(), 2);
        drop(stub);

        let forged = second.replace("nook.vault.", "wrong.vault.");
        let stub = FetchStub::install(vec![FetchRoute::ok("POST", QUERY, &forged)])?;
        assert!(store.list_icloud_event_ids().await.is_err());
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::failing("POST", QUERY, 503)])?;
        let Err(NookError::Provider(failure)) = store.list_icloud_event_ids().await else {
            anyhow::bail!("refused query did not yield a provider failure");
        };
        assert_eq!(
            failure.request,
            nook_core::ProviderRequest::ICloud(ICloudRequest::RecordQuery)
        );
        assert_eq!(
            failure.cause,
            nook_core::ProviderFailureCause::Answered(
                reqwest::StatusCode::SERVICE_UNAVAILABLE.into()
            )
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
    async fn fetch_returns_content_only_for_the_named_event() -> anyhow::Result<()> {
        let location = nook_core::PlacedNamespace::vault(
            nook_core::KeyringId::parse("idn_abcdefghijk")?,
            nook_core::StoreId::parse("store_abcdefghijk")?,
        );
        let web_token = ProviderSecretText::try_from("web-token".to_owned())?;
        let store = ICloudEventStore {
            web_auth_token: &web_token,
            target: &super::owner_share_fixture()?,
            placed: &location,
        };
        let wanted = event_id('A')?;
        let other = event_id('E')?;
        let found = format!(
            r#"{{"records":[{}]}}"#,
            event_record(wanted.as_str(), "body")
        );
        let stub = FetchStub::install(vec![FetchRoute::ok("POST", LOOKUP, &found)])?;
        assert_eq!(
            store.read(&wanted).await?,
            RemoteEventRead::Retrieved(b"body".to_vec().into())
        );
        drop(stub);

        // Addressed reads require the exact field, even for a valid record name.
        let padded = found.replace("sha256u:", " sha256u:");
        let stub = FetchStub::install(vec![FetchRoute::ok("POST", LOOKUP, &padded)])?;
        let Err(NookError::Provider(failure)) = store.read(&wanted).await else {
            anyhow::bail!("expected an event identity mismatch")
        };
        assert_eq!(
            failure.cause,
            nook_core::ProviderFailureCause::Protocol(nook_core::ProtocolViolation::ICloud(
                ICloudViolation::EventIdMismatch,
            ))
        );
        drop(stub);

        // CloudKit answers an absent record with no record.
        let stub = FetchStub::install(vec![FetchRoute::ok("POST", LOOKUP, r#"{"records":[]}"#)])?;
        assert_eq!(store.read(&wanted).await?, RemoteEventRead::Unavailable);
        drop(stub);

        for response in [
            format!(
                r#"{{"records":[{}]}}"#,
                event_record(other.as_str(), "body")
            ),
            r#"{"records":[{"recordName":"r","fields":{}}]}"#.to_owned(),
            format!(
                r#"{{"records":[{{"recordName":"r","fields":{{"event_id":{{"value":"{}"}}}}}}]}}"#,
                wanted.as_str()
            ),
        ] {
            let _stub = FetchStub::install(vec![FetchRoute::ok("POST", LOOKUP, &response)])?;
            assert!(store.read(&wanted).await.is_err());
        }
        let _stub = FetchStub::install(vec![FetchRoute::failing("POST", LOOKUP, 500)])?;
        assert!(store.read(&wanted).await.is_err());
        Ok(())
    }
}
