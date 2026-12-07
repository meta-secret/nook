//! iCloud `CloudKit` shared-zone adapter for immutable event records.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_core::ProviderSecretText;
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
    /// The identity log or vault these records belong to.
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
use wire::{
    EventIdentity, FieldText, ICloudFilter, ICloudLookup, ICloudQuery, ICloudQueryPage,
    ICloudQueryResponse, ICloudQueryResult, ICloudRecordReference, ICloudRecordsResponse,
    ICloudRequest, ICloudTextField, ICloudZone, QueryCompletion, QueryPages, RecordLookup,
};
#[cfg(test)]
use wire::{ICloudFieldValue, ICloudRecord, RecordFields};

const ICLOUD_CONTAINER_ID: &str = match option_env!("NOOK_ICLOUD_CONTAINER_ID") {
    Some(value) => value,
    None => "iCloud.metasecret.project.com",
};
const ICLOUD_API_TOKEN: &str = match option_env!("NOOK_ICLOUD_API_TOKEN") {
    Some(value) => value,
    None => "c31649c685f5f589c1c66f867ab2c013b6765d01e6bda454ec28d246ca4dc7d0",
};
const ICLOUD_ENVIRONMENT: &str = match option_env!("NOOK_ICLOUD_ENVIRONMENT") {
    Some(value) => value,
    None => "production",
};
const ICLOUD_EVENT_RECORD_TYPE: &str = "NookLogEvent";
const ICLOUD_CONTENT_FIELD: &str = "content";
const ICLOUD_EVENT_ID_FIELD: &str = "event_id";
/// Queryable field naming the log a record belongs to: `vault:<store>` or
/// `identity:<id>` (the location's namespace tag).
const ICLOUD_LOCATION_FIELD: &str = "location";
const ICLOUD_LOG_BODY_PREVIEW_CHARS: usize = 2000;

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

struct CloudKitRecordQuery<'a> {
    web_auth_token: &'a str,
    target: &'a ICloudSharedTarget,
    record_name: &'a str,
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

    fn icloud_zone_id(target: &ICloudSharedTarget) -> ICloudZone {
        ICloudZone {
            zone_name: target.zone_name.clone(),
            owner_record_name: target.owner_record_name.clone(),
        }
    }

    fn with_icloud_zone<T: Serialize>(payload: T, target: &ICloudSharedTarget) -> ICloudRequest<T> {
        ICloudRequest {
            payload,
            zone: Self::icloud_zone_id(target),
        }
    }
}

impl ICloudEventStore<'_> {
    /// The namespace tag every record of this store carries.
    fn namespace(&self) -> String {
        self.placed.cloudkit_tag()
    }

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
    async fn lookup_vault_record(
        request: CloudKitRecordQuery<'_>,
    ) -> Result<RecordLookup, NookError> {
        let CloudKitRecordQuery {
            web_auth_token,
            target,
            record_name,
        } = request;
        const OPERATION: &str = "lookup";
        const PATH: &str = "records/lookup";
        Self::log_icloud_request_start(OPERATION, PATH, web_auth_token);
        tracing::info!(
            scope = "wasm-icloud",
            operation = OPERATION,
            path = PATH,
            record_name,
            "CloudKit lookup prepared"
        );
        let client = Client::new();
        let body = Self::with_icloud_zone(
            ICloudLookup {
                records: [ICloudRecordReference {
                    record_name: record_name.to_owned(),
                }],
            },
            target,
        );
        let mut request = client
            .post(Self::icloud_database_url(target, PATH))
            .header("Content-Type", "application/json");
        for (name, value) in Self::icloud_auth_query(web_auth_token) {
            request = request.query(&[(name, value)]);
        }
        let response = request
            .json(&body)
            .send()
            .await
            .map_err(|_| NookError::ICloud("CloudKit lookup request failed".into()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(Self::icloud_error(status, ""));
        }
        let reply: ICloudRecordsResponse = response
            .json()
            .await
            .map_err(|_| NookError::ICloud("Invalid CloudKit lookup response".into()))?;
        reply.lookup(target, record_name)
    }

    async fn lookup_record(request: CloudKitRecordQuery<'_>) -> Result<RecordLookup, NookError> {
        let CloudKitRecordQuery {
            web_auth_token,
            target,
            record_name,
        } = request;
        Self::lookup_vault_record(CloudKitRecordQuery {
            web_auth_token,
            target,
            record_name,
        })
        .await
    }

    pub(crate) async fn list_icloud_event_ids(&self) -> Result<Vec<String>, NookError> {
        let web_auth_token = self.web_auth_token;
        let target = self.target;
        let token = web_auth_token.expose();
        let namespace = self.namespace();
        let client = Client::new();
        let mut event_ids = Vec::new();
        let mut pages = QueryPages::default();
        const OPERATION: &str = "query";
        const PATH: &str = "records/query";

        loop {
            let body = Self::with_icloud_zone(
                ICloudQueryPage {
                    query: ICloudQuery {
                        record_type: ICLOUD_EVENT_RECORD_TYPE,
                        filter_by: vec![ICloudFilter {
                            comparator: "EQUALS",
                            field_name: ICLOUD_LOCATION_FIELD,
                            field_value: ICloudTextField {
                                value: namespace.clone(),
                            },
                        }],
                    },
                    results_limit: 200,
                    continuation_marker: pages.current.clone(),
                },
                target,
            );

            Self::log_icloud_request_start(OPERATION, PATH, token);
            tracing::info!(
                scope = "wasm-icloud",
                operation = OPERATION,
                path = PATH,
                record_type = ICLOUD_EVENT_RECORD_TYPE,
                results_limit = 200,
                continuation_present = !pages.current.is_first(),
                "CloudKit event query prepared"
            );
            let mut request = client
                .post(Self::icloud_database_url(target, PATH))
                .header("Content-Type", "application/json");
            for (name, value) in Self::icloud_auth_query(token) {
                request = request.query(&[(name, value)]);
            }
            let response = request.json(&body).send().await?;
            let status = response.status();
            Self::log_icloud_response(OPERATION, PATH, status);
            if !response.status().is_success() {
                let body = response.text().await.unwrap_or_default();
                Self::log_icloud_error_body(OPERATION, PATH, status, &body, token);
                return Err(Self::icloud_error(status, &body));
            }
            let reply: ICloudQueryResult = response.json().await.map_err(|_| {
                NookError::Serialization("Failed to parse CloudKit event query".into())
            })?;
            let ICloudQueryResponse {
                records,
                continuation_marker: completion,
            } = match reply {
                ICloudQueryResult::Page(page) => page,
                ICloudQueryResult::Refused { .. } => {
                    return Err(NookError::ICloud("CloudKit event query refused".into()));
                }
            };
            let records = records.into_rows();
            tracing::info!(
                scope = "wasm-icloud",
                operation = OPERATION,
                path = PATH,
                returned_records = records.len(),
                continuation_returned = matches!(completion, QueryCompletion::Continue(_)),
                "CloudKit event query parsed"
            );
            for record in &records {
                if let EventIdentity::Declared(event_id) = record.event_id()
                    && let Ok(id) = EventId::parse(&event_id)
                {
                    if record.location() != FieldText::Text(namespace.clone())
                        || record.record_name != Self::icloud_event_record_name(&namespace, &id)
                    {
                        return Err(NookError::CloudInventoryConflict);
                    }
                    event_ids.push(event_id);
                }
            }
            pages = match completion {
                QueryCompletion::Complete => break,
                QueryCompletion::Continue(marker) => pages.advance(marker)?,
            };
        }
        event_ids.sort();
        event_ids.dedup();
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
        let web_auth_token = self.web_auth_token;
        let target = self.target;
        let token = web_auth_token.expose();
        let record_name = Self::icloud_event_record_name(&self.namespace(), event_id);
        tracing::info!(
            scope = "wasm-icloud",
            event_id = event_id.as_str(),
            record_name,
            "CloudKit event fetch started"
        );
        let record = match Self::lookup_record(CloudKitRecordQuery {
            web_auth_token: token,
            target,
            record_name: &record_name,
        })
        .await?
        {
            RecordLookup::Loaded(record) => record,
            RecordLookup::Missing => return Ok(RemoteEventRead::Unavailable),
        };
        if record.location() != FieldText::Text(self.namespace()) {
            return Err(NookError::ICloud("CloudKit event location mismatch".into()));
        }
        let stored_event_id = match record.event_id() {
            EventIdentity::Declared(id) => id,
            EventIdentity::Missing => {
                return Err(NookError::ICloud(format!(
                    "CloudKit event record {record_name} does not include an event id."
                )));
            }
        };
        if stored_event_id != event_id.as_str() {
            return Err(NookError::ICloud(format!(
                "CloudKit event record {record_name} points at {stored_event_id}, expected {}.",
                event_id.as_str()
            )));
        }
        let content = match record.content() {
            FieldText::Text(content) => content,
            FieldText::Unset => {
                return Err(NookError::ICloud(format!(
                    "CloudKit event record {record_name} does not include content."
                )));
            }
        };
        tracing::info!(
            scope = "wasm-icloud",
            event_id = event_id.as_str(),
            record_name,
            content_len = content.len(),
            "CloudKit event fetch completed"
        );
        Ok(RemoteEventRead::Retrieved(content.into_bytes().into()))
    }
}

impl EventStore for ICloudEventStore<'_> {
    async fn event_ids(&self) -> Result<BTreeSet<EventId>, NookError> {
        self.list_icloud_event_ids()
            .await?
            .iter()
            .map(|raw| Ok(EventId::parse(raw)?))
            .collect()
    }

    async fn read(&self, event_id: &EventId) -> Result<RemoteEventRead, NookError> {
        self.read_icloud_event(event_id).await
    }

    async fn delete_events(&self) -> Result<(), NookError> {
        self.delete_icloud_namespace().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::ICloudSharedTarget;
    use wasm_bindgen_test::wasm_bindgen_test;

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
        assert!(last.records.into_rows().is_empty());
        assert_eq!(last.continuation_marker, QueryCompletion::Complete);
        let more: ICloudQueryResponse = serde_json::from_str(
            r#"{"records":[{"recordName":"r"}],"continuationMarker":"next"}"#,
        )?;
        assert_eq!(
            more.continuation_marker,
            QueryCompletion::Continue("next".to_owned())
        );
        let rows = more.records.into_rows();
        assert!(matches!(
            rows.first().map(|record| &record.fields),
            Some(RecordFields::Undisclosed)
        ));
        let null: ICloudQueryResponse =
            serde_json::from_str(r#"{"records":null,"continuationMarker":null}"#)?;
        assert_eq!(null.continuation_marker, QueryCompletion::Complete);
        assert!(serde_json::from_str::<ICloudRecordsResponse>("{}").is_err());
        assert!(
            serde_json::from_str::<ICloudRecordsResponse>(
                r#"{"records":[{"recordName":"r","fields":{"content":{}}}]}"#
            )
            .is_err()
        );
        Ok(())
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
    fn shared_database_scope_depends_on_account_role() -> anyhow::Result<()> {
        assert!(
            ICloudEventStore::icloud_database_url(
                &SharedTargetFixture::new(ICloudShareRole::Owner)?.0,
                "records/query"
            )
            .contains("/private/records/query")
        );
        assert!(
            ICloudEventStore::icloud_database_url(
                &SharedTargetFixture::new(ICloudShareRole::Participant)?.0,
                "records/query"
            )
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

        let shared = SharedTargetFixture::new(ICloudShareRole::Participant)?.0;
        let zone = ICloudEventStore::icloud_zone_id(&shared);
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

        let query = ICloudEventStore::icloud_auth_query("  web-token  ");
        assert_eq!(query[0].0, "ckAPIToken");
        assert_eq!(query[1].1, "web-token");
        assert_eq!(ICloudEventStore::web_auth_token_len("  web-token  "), 9);

        let event_id = EventId::parse(&format!("sha256u:{digest}"))?;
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
                    ICLOUD_CONTENT_FIELD.to_owned(),
                    ICloudFieldValue {
                        value: "encrypted".to_owned(),
                    },
                ),
                (
                    ICLOUD_EVENT_ID_FIELD.to_owned(),
                    ICloudFieldValue {
                        value: event_id.to_string(),
                    },
                ),
                (
                    ICLOUD_LOCATION_FIELD.to_owned(),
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
        assert_eq!(
            record.event_id(),
            EventIdentity::Declared(event_id.to_string())
        );

        // An event id is only ever read from its field, never from the name.
        let undisclosed = ICloudRecord {
            record_name,
            fields: RecordFields::Undisclosed,
        };
        assert_eq!(undisclosed.event_id(), EventIdentity::Missing);
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod fetch_tests {
    use super::*;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::test_fixtures::WasmFixture;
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
            nook_core::IdentityId::parse("idn_abcdefghijk")?,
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
            event_record(a.as_str(), "a"),
            event_record(b.as_str(), "b")
        );
        let stub = FetchStub::install(vec![
            FetchRoute::ok("POST", QUERY, &first),
            FetchRoute::ok("POST", QUERY, &second),
        ])?;
        let web_token = WasmFixture::secret("web-token")?;
        let store = ICloudEventStore {
            web_auth_token: &web_token,
            target: &super::owner_share_fixture()?,
            placed: &location,
        };
        assert_eq!(
            store.list_icloud_event_ids().await?,
            [a.to_string(), b.to_string()]
        );
        assert_eq!(stub.calls().len(), 2);
        drop(stub);

        let forged = second.replace("nook.vault.", "wrong.vault.");
        let stub = FetchStub::install(vec![FetchRoute::ok("POST", QUERY, &forged)])?;
        assert!(store.list_icloud_event_ids().await.is_err());
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::failing("POST", QUERY, 503)])?;
        assert!(store.list_icloud_event_ids().await.is_err());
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
            nook_core::IdentityId::parse("idn_abcdefghijk")?,
            nook_core::StoreId::parse("store_abcdefghijk")?,
        );
        let web_token = WasmFixture::secret("web-token")?;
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
