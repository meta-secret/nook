//! Whole-namespace `CloudKit` operations: which identities and vaults a target holds,
//! and deleting every record of one log (a vault deleted everywhere).

use super::{ICloudDiscovery, ICloudDiscoveryRequest, ICloudLocation};
use nook_core::{ProviderSecretText, VaultPlacement};
use reqwest::Client;
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::BTreeSet;

use super::wire::{
    FieldText, ICloudDelete, ICloudDeleteOperation, ICloudFilter, ICloudQuery, ICloudQueryPage,
    ICloudQueryResult, ICloudRecord, ICloudRecordReference, ICloudTextField, QueryCompletion,
    QueryPages,
};
use super::{ICLOUD_EVENT_RECORD_TYPE, ICLOUD_LOCATION_FIELD, ICloudEventStore};
use crate::NookError;
use nook_core::{EventLogNamespaceKind, ICloudSharedTarget, PlacedNamespace, StoreId};

/// Named values required by `ICloudEventStore::namespaces_tagged`.
struct TaggedNamespaces<'a> {
    web_auth_token: &'a ProviderSecretText,
    target: &'a ICloudSharedTarget,
    prefix: &'a str,
}

/// `CloudKit` accepts at most 200 operations per modify request.
const DELETE_BATCH: usize = 200;

/// Named values required by `ICloudEventStore::query_records`.
struct RecordQuery<'a> {
    web_auth_token: &'a str,
    target: &'a ICloudSharedTarget,
    comparator: &'static str,
    location: &'a str,
}

impl ICloudEventStore<'_> {
    /// Every `NookLogEvent` record whose location matches, across pages.
    async fn query_records(request: RecordQuery<'_>) -> Result<Vec<ICloudRecord>, NookError> {
        let RecordQuery {
            web_auth_token,
            target,
            comparator,
            location,
        } = request;
        const OPERATION: &str = "query";
        const PATH: &str = "records/query";
        let client = Client::new();
        let mut records = Vec::new();
        let mut pages = QueryPages::default();
        loop {
            let body = Self::with_icloud_zone(
                ICloudQueryPage {
                    query: ICloudQuery {
                        record_type: ICLOUD_EVENT_RECORD_TYPE,
                        filter_by: vec![ICloudFilter {
                            comparator,
                            field_name: ICLOUD_LOCATION_FIELD,
                            field_value: ICloudTextField {
                                value: location.to_owned(),
                            },
                        }],
                    },
                    results_limit: 200,
                    continuation_marker: pages.current.clone(),
                },
                target,
            );
            Self::log_icloud_request_start(OPERATION, PATH, web_auth_token);
            let mut request = client
                .post(Self::icloud_database_url(target, PATH))
                .header("Content-Type", "application/json");
            for (name, value) in Self::icloud_auth_query(web_auth_token) {
                request = request.query(&[(name, value)]);
            }
            let response = request.json(&body).send().await?;
            let status = response.status();
            Self::log_icloud_response(OPERATION, PATH, status);
            if !status.is_success() {
                let body = response.text().await.unwrap_or_default();
                Self::log_icloud_error_body(OPERATION, PATH, status, &body, web_auth_token);
                return Err(Self::icloud_error(status, &body));
            }
            let result: ICloudQueryResult = response.json().await.map_err(|e| {
                NookError::Serialization(format!("Failed to parse CloudKit query: {e}"))
            })?;
            let parsed = match result {
                ICloudQueryResult::Page(page) => page,
                ICloudQueryResult::Refused { code } => return Err(NookError::ICloud(code)),
            };
            records.extend(parsed.records.into_rows());
            pages = match parsed.continuation_marker {
                QueryCompletion::Complete => break,
                QueryCompletion::Continue(marker) => pages.advance(marker)?,
            };
        }
        Ok(records)
    }

    /// Ids of every namespace of one kind with a log on this target.
    pub(crate) async fn list_icloud_namespaces(
        web_auth_token: &ProviderSecretText,
        target: &ICloudSharedTarget,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        Self::namespaces_tagged(TaggedNamespaces {
            web_auth_token,
            target,
            prefix: PlacedNamespace::cloudkit_kind_prefix(kind),
        })
        .await
    }

    /// Where this target files one vault: every namespace whose tag names its
    /// store id, whichever identity filed it.
    pub(crate) async fn find_icloud_vault(
        web_auth_token: &ProviderSecretText,
        target: &ICloudSharedTarget,
        store_id: &StoreId,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        Self::namespaces_tagged(TaggedNamespaces {
            web_auth_token,
            target,
            prefix: &PlacedNamespace::cloudkit_vault_prefix(store_id),
        })
        .await
    }

    async fn namespaces_tagged(
        request: TaggedNamespaces<'_>,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        let TaggedNamespaces {
            web_auth_token,
            target,
            prefix,
        } = request;
        let token = web_auth_token.expose();
        let records = Self::query_records(RecordQuery {
            web_auth_token: token,
            target,
            comparator: "BEGINS_WITH",
            location: prefix,
        })
        .await?;
        let mut placed = records
            .iter()
            .filter_map(|record| match record.location() {
                FieldText::Text(tag) => PlacedNamespace::from_cloudkit_tag(&tag),
                FieldText::Unset => None,
            })
            .collect::<Vec<_>>();
        placed.sort();
        placed.dedup();
        Ok(placed)
    }

    /// A deletion retires rollback evidence, so neither an incomplete query
    /// nor a transport-level success can certify that a log is gone.
    pub(super) async fn delete_icloud_namespace(&self) -> Result<(), NookError> {
        let cloud = ICloudLocation {
            token: self.web_auth_token,
            share: Cow::Borrowed(self.target),
        };
        let location = self.placed.location();
        let mut discovery = ICloudDiscovery::transient();
        let current = cloud
            .discover(ICloudDiscoveryRequest {
                location,
                discovery: &mut discovery,
            })
            .await?;
        if matches!(current.placement, VaultPlacement::Filed(ref placed) if placed != self.placed) {
            return Err(NookError::CloudInventoryConflict);
        }
        let namespace = self.namespace();
        let names = current
            .ids
            .iter()
            .map(|id| Self::icloud_event_record_name(&namespace, id))
            .collect::<Vec<_>>();
        let client = Client::new();
        for batch in names.chunks(DELETE_BATCH) {
            let body = Self::with_icloud_zone(
                ICloudDelete {
                    operations: batch
                        .iter()
                        .map(|name| ICloudDeleteOperation {
                            operation_type: "forceDelete",
                            record: ICloudRecordReference {
                                record_name: name.clone(),
                            },
                        })
                        .collect(),
                },
                self.target,
            );
            let response = client
                .post(Self::icloud_database_url(self.target, "records/modify"))
                .query(&Self::icloud_auth_query(self.web_auth_token.expose()))
                .json(&body)
                .send()
                .await
                .map_err(|_| NookError::ICloud("CloudKit deletion request failed".into()))?;
            if !response.status().is_success() {
                return Err(Self::icloud_error(response.status(), ""));
            }
            let reply: Deletion = response
                .json()
                .await
                .map_err(|_| NookError::ICloud("Invalid CloudKit deletion response".into()))?;
            reply.confirm(batch)?;
        }
        if !names.is_empty() {
            let remaining = cloud
                .discover(ICloudDiscoveryRequest {
                    location,
                    discovery: &mut discovery,
                })
                .await?;
            if !remaining.ids.is_empty() {
                return Err(NookError::CloudInventoryConflict);
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Deletion {
    Refused {
        #[serde(rename = "serverErrorCode")]
        _code: String,
    },
    Results {
        records: Vec<DeletionResult>,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DeletionResult {
    Refused {
        #[serde(rename = "serverErrorCode")]
        _code: String,
    },
    Deleted {
        #[serde(rename = "recordName")]
        name: String,
        deleted: bool,
    },
}

impl Deletion {
    fn confirm(self, batch: &[String]) -> Result<(), NookError> {
        let Self::Results { records } = self else {
            return Err(NookError::CloudInventoryConflict);
        };
        let mut outstanding = batch.iter().collect::<BTreeSet<_>>();
        for record in records {
            let DeletionResult::Deleted {
                name,
                deleted: true,
            } = record
            else {
                return Err(NookError::CloudInventoryConflict);
            };
            if !outstanding.remove(&name) {
                return Err(NookError::CloudInventoryConflict);
            }
        }
        if !outstanding.is_empty() {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod fetch_tests {
    use super::*;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::test_fixtures::WasmFixture;
    use nook_core::{IdentityId, PlacedNamespace, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    const QUERY: &str = "records/query";
    const MODIFY: &str = "records/modify";

    fn record(name: &str, location: &str) -> String {
        format!(r#"{{"recordName":"{name}","fields":{{"location":{{"value":"{location}"}}}}}}"#)
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn namespaces_page_through_matching_records() -> anyhow::Result<()> {
        let first = format!(
            r#"{{"records":[{},{},{},{{"recordName":"bare"}}],"continuationMarker":"next"}}"#,
            record("r1", "vault:store_bbbbbbbbbbb:idn_bbbbbbbbbbb"),
            record("r2", "vault:store_aaaaaaaaaaa:idn_aaaaaaaaaaa"),
            record("r4", "vault:store_ccccccccccc"),
        );
        let second = format!(
            r#"{{"records":[{}]}}"#,
            record("r3", "vault:store_aaaaaaaaaaa:idn_aaaaaaaaaaa")
        );
        let stub = FetchStub::install(vec![
            FetchRoute::ok("POST", QUERY, &first),
            FetchRoute::ok("POST", QUERY, &second),
        ])?;
        let placed = ICloudEventStore::list_icloud_namespaces(
            &WasmFixture::secret("web-token")?,
            &super::super::owner_share_fixture()?,
            EventLogNamespaceKind::Vault,
        )
        .await?;
        // Each vault is read back with the identity that filed it; a tag
        // without one names no namespace.
        assert_eq!(
            placed,
            [
                PlacedNamespace::vault(
                    IdentityId::parse("idn_aaaaaaaaaaa")?,
                    StoreId::parse("store_aaaaaaaaaaa")?
                ),
                PlacedNamespace::vault(
                    IdentityId::parse("idn_bbbbbbbbbbb")?,
                    StoreId::parse("store_bbbbbbbbbbb")?
                ),
            ]
        );
        assert_eq!(stub.calls().len(), 2);
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::failing("POST", QUERY, 421)])?;
        assert!(
            ICloudEventStore::list_icloud_namespaces(
                &WasmFixture::secret("web-token")?,
                &super::super::owner_share_fixture()?,
                EventLogNamespaceKind::Identity,
            )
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
    async fn namespace_deletion_removes_every_record_or_fails() -> anyhow::Result<()> {
        let location = PlacedNamespace::vault(
            IdentityId::parse("idn_abcdefghijk")?,
            StoreId::parse("store_testtoken11")?,
        );
        let tag = location.cloudkit_tag();
        let web_token = WasmFixture::secret("web-token")?;
        let store = ICloudEventStore {
            web_auth_token: &web_token,
            target: &super::super::owner_share_fixture()?,
            placed: &location,
        };
        let event = crate::storage::checked_event_write::tests::EventFixture::new()?;
        let name = ICloudEventStore::icloud_event_record_name(&tag, &event.event_id);
        let body = ICloudEventStore::icloud_event_create_body(
            store.target,
            &tag,
            &event.event_id,
            &name,
            str::from_utf8(&event.bytes)?,
        );
        let [operation] = body.payload.operations;
        let row = serde_json::to_string(&operation.record)?;
        let removed = format!(r#"{{"recordName":"{name}","deleted":true}}"#);
        let ack = format!(r#"{{"records":[{removed}]}}"#);
        let changes = |token: &str, rows: &str| {
            FetchRoute::ok(
                "POST",
                "changes/zone",
                &format!(
                    r#"{{"zones":[{{"zoneID":{{"zoneName":"zone","ownerRecordName":"owner"}},"syncToken":"{token}","moreComing":false,"records":[{rows}]}}]}}"#
                ),
            )
        };
        let stub = FetchStub::install(vec![
            changes("first", &row),
            FetchRoute::ok("POST", MODIFY, &ack),
            changes("next", &removed),
        ])?;
        store.delete_icloud_namespace().await?;
        assert_eq!(stub.calls().len(), 3);
        drop(stub);

        for failure in [
            r#"{"records":[]}"#,
            r#"{"records":[{"recordName":"r1","serverErrorCode":"ACCESS_DENIED"}]}"#,
        ] {
            let stub = FetchStub::install(vec![
                changes("first", &row),
                FetchRoute::ok("POST", MODIFY, failure),
            ])?;
            assert!(store.delete_icloud_namespace().await.is_err());
            assert_eq!(stub.calls().len(), 2);
        }
        let stub = FetchStub::install(vec![
            changes("first", &row),
            FetchRoute::ok("POST", MODIFY, &ack),
            changes("next", ""),
        ])?;
        assert!(store.delete_icloud_namespace().await.is_err());
        drop(stub);
        let stub = FetchStub::install(vec![changes("empty", "")])?;
        store.delete_icloud_namespace().await?;
        assert_eq!(stub.calls().len(), 1);
        Ok(())
    }
}
