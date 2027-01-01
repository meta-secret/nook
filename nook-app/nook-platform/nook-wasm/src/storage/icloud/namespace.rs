//! Whole-namespace `CloudKit` operations: which keyrings and vaults a target holds,
//! and deleting every record of one log (a vault deleted everywhere).

use super::diagnostics::{CloudKitQuery, CloudKitRequest, ServerError};
use super::{ICloudDiscovery, ICloudDiscoveryRequest, ICloudLocation};
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::ICloudRequest;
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
    web_auth_token: &'a ProviderSecretText,
    target: &'a ICloudSharedTarget,
    comparator: super::wire::Comparator,
    location: &'a str,
}

impl From<&[String]> for ICloudDelete {
    fn from(batch: &[String]) -> Self {
        Self {
            operations: batch
                .iter()
                .map(|name| ICloudDeleteOperation::ForceDelete {
                    record: ICloudRecordReference {
                        record_name: name.clone(),
                    },
                })
                .collect(),
        }
    }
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
            let request = client
                .post(Self::icloud_database_url(target, PATH))
                .header("Content-Type", "application/json")
                .query(&CloudKitQuery::from(web_auth_token));
            let operation = ICloudRequest::RecordQuery;
            let result: ICloudQueryResult = operation.json(request.json(&body)).await?;
            let parsed = match result {
                ICloudQueryResult::Page(page) => page,
                ICloudQueryResult::Refused { code } => return Err(operation.violation(code.into())),
            };
            records.extend(Vec::from(parsed.records));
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
            prefix: match kind {
                EventLogNamespaceKind::Vault => "vault:",
                EventLogNamespaceKind::Keyring => "identity:",
            },
        })
        .await
    }

    /// Where this target files one vault: every namespace whose tag names its
    /// store id, whichever keyring filed it.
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
        let records = Self::query_records(RecordQuery {
            web_auth_token,
            target,
            comparator: super::wire::Comparator::BeginsWith,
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
        let namespace = self.placed.cloudkit_tag();
        let names = current
            .ids
            .iter()
            .map(|id| Self::icloud_event_record_name(&namespace, id))
            .collect::<Vec<_>>();
        let client = Client::new();
        for batch in names.chunks(DELETE_BATCH) {
            let body = Self::with_icloud_zone(ICloudDelete::from(batch), self.target);
            let request = client
                .post(Self::icloud_database_url(self.target, "records/modify"))
                .query(&CloudKitQuery::from(self.web_auth_token))
                .json(&body);
            let reply: Deletion = ICloudRequest::RecordDelete.json(request).await?;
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
        code: ServerError,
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
        code: ServerError,
    },
    Deleted {
        #[serde(rename = "recordName")]
        name: String,
        deleted: bool,
    },
}

impl Deletion {
    fn confirm(self, batch: &[String]) -> Result<(), NookError> {
        let records = match self {
            Self::Results { records } => records,
            Self::Refused { code } => {
                return Err(ICloudRequest::RecordDelete.violation(code.into()));
            }
        };
        let mut outstanding = batch.iter().collect::<BTreeSet<_>>();
        for record in records {
            let name = match record {
                DeletionResult::Deleted {
                    name,
                    deleted: true,
                } => name,
                DeletionResult::Deleted { deleted: false, .. } => {
                    return Err(NookError::CloudInventoryConflict);
                }
                DeletionResult::Refused { code } => {
                    return Err(ICloudRequest::RecordDelete.violation(code.into()));
                }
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
    use super::super::wire::{ICloudCreate, ICloudCreateOperation, ZoneRequest};
    use super::*;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use nook_core::{KeyringId, PlacedNamespace, StoreId};
    use std::slice;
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
            &ProviderSecretText::try_from("web-token".to_owned())?,
            &super::super::owner_share_fixture()?,
            EventLogNamespaceKind::Vault,
        )
        .await?;
        // Each vault is read back with the keyring that filed it; a tag
        // without one names no namespace.
        assert_eq!(
            placed,
            [
                PlacedNamespace::vault(
                    KeyringId::parse("idn_aaaaaaaaaaa")?,
                    StoreId::parse("store_aaaaaaaaaaa")?
                ),
                PlacedNamespace::vault(
                    KeyringId::parse("idn_bbbbbbbbbbb")?,
                    StoreId::parse("store_bbbbbbbbbbb")?
                ),
            ]
        );
        assert_eq!(stub.calls().len(), 2);
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::failing("POST", QUERY, 421)])?;
        assert!(
            ICloudEventStore::list_icloud_namespaces(
                &ProviderSecretText::try_from("web-token".to_owned())?,
                &super::super::owner_share_fixture()?,
                EventLogNamespaceKind::Keyring,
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
            KeyringId::parse("idn_abcdefghijk")?,
            StoreId::parse("store_testtoken11")?,
        );
        let tag = location.cloudkit_tag();
        let web_token = ProviderSecretText::try_from("web-token".to_owned())?;
        let store = ICloudEventStore {
            web_auth_token: &web_token,
            target: &super::super::owner_share_fixture()?,
            placed: &location,
        };
        let event = crate::storage::checked_event_write::tests::EventFixture::new()?;
        let name = ICloudEventStore::icloud_event_record_name(&tag, &event.event_id);
        let deletion = ICloudDelete::from(slice::from_ref(&name));
        assert_eq!(
            serde_json::to_value(&deletion)?,
            serde_json::json!({"operations": [{
                "operationType": "forceDelete",
                "record": { "recordName": name }
            }]})
        );
        let checked = event.checked(location.location())?;
        let write = store.bind(&checked)?;
        let [ICloudCreateOperation::Create { record }] =
            ZoneRequest::<ICloudCreate<'_>>::try_from(&write)?
                .payload
                .operations;
        let row = serde_json::to_string(&record)?;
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
