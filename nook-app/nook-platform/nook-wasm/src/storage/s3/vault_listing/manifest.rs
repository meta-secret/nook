//! Cold S3 reads cannot borrow membership or ancestry from another device.
use super::S3EventStore;
use crate::NookError;
use nook_core::{
    EventError, EventGraph, EventGraphInsert, EventGraphRejection, EventLogLocation,
    IdentityControlLog, IdentityEvent, LocalEventWrite, VaultEvent,
};
use std::collections::BTreeSet;

impl S3EventStore<'_> {
    /// The listing reader fetches every advertised object before handing it
    /// to us. Verify the actual bytes against their addresses and namespace
    /// before an open, join or recovery flow can use any of those records.
    pub(in crate::storage::s3) fn validate_manifest_events(
        &self,
        events: &[LocalEventWrite],
    ) -> Result<(), NookError> {
        let ids = events
            .iter()
            .map(|entry| entry.event_id.clone())
            .collect::<BTreeSet<_>>();
        match self.placed.location() {
            EventLogLocation::Identity(identity_id) => {
                let mut log = IdentityControlLog::new(identity_id.clone());
                for entry in events {
                    let event = IdentityEvent::parse_storage_bytes(&entry.bytes)?;
                    if event.id()? != entry.event_id {
                        return Err(EventError::RemoteEventIdMismatch {
                            event_id: entry.event_id.to_string(),
                        }
                        .into());
                    }
                    log = log.insert(event).map_err(|rejection| rejection.cause)?.log;
                }
                log.validate_manifest(&ids)?;
            }
            EventLogLocation::Vault(store_id) => {
                let mut graph = EventGraph::new();
                for entry in events {
                    let event = VaultEvent::parse_remote_event_storage_bytes(&entry.bytes)?;
                    if event.id()? != entry.event_id {
                        return Err(EventError::RemoteEventIdMismatch {
                            event_id: entry.event_id.to_string(),
                        }
                        .into());
                    }
                    graph = graph
                        .insert(EventGraphInsert {
                            event,
                            expected_store_id: store_id.as_str(),
                        })
                        .map_err(EventGraphRejection::into_cause)?
                        .graph;
                }
                graph.validate_manifest(&ids)?;
            }
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::s3::S3Storage;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{
        AppKey, IdentityControlOperation, IdentityEventSigning, IdentityGenesisRequest, IdentityId,
        IdentityMemberKeys, IsoTimestamp, MemberLabel, PlacedNamespace, PublicKeyringLabel,
        SigningIdentity, StoreId,
    };
    use std::slice;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    fn cold_s3_manifest_requires_correct_addresses_and_signed_identity_ancestors()
    -> anyhow::Result<()> {
        let connection = WasmFixture::s3_connection()?;
        let storage = S3Storage {
            connection: &connection,
        };
        let id = IdentityId::generate()?;
        let namespace = PlacedNamespace::identity_log(id.clone());
        let identity = S3EventStore {
            storage,
            placed: &namespace,
        };
        let app = AppKey::generate()?;
        let (signer, _) = SigningIdentity::generate()?;
        let at = IsoTimestamp::from_trusted("2026-06-28T00:00:00Z".to_owned());
        let signing = || IdentityEventSigning {
            signing_key: signer.signing_key(),
            created_at: &at,
        };
        let root = IdentityEvent::genesis(IdentityGenesisRequest {
            identity_id: &id,
            founder: IdentityMemberKeys {
                app_id: app.app_id().clone(),
                encryption_public_key: app.public_key(),
                signing_public_key: signer.public_key(),
                label: MemberLabel::from_trusted("Laptop".to_owned()),
            },
            signing: signing(),
        })?;
        let log = IdentityControlLog::new(id.clone())
            .insert(root.clone())
            .map_err(|rejection| rejection.cause)?
            .log;
        let child = log.build_append(
            vec![IdentityControlOperation::IdentityPublicNameSet {
                name: PublicKeyringLabel::parse("Team")?,
            }],
            &signing(),
        )?;
        let stored = |event: IdentityEvent| -> anyhow::Result<LocalEventWrite> {
            Ok(LocalEventWrite {
                event_id: event.id()?,
                bytes: event.serialize_storage_yaml()?,
            })
        };
        let tip = stored(child)?;
        assert!(
            identity
                .validate_manifest_events(slice::from_ref(&tip))
                .is_err()
        );
        identity.validate_manifest_events(&[tip, stored(root)?])?;
        let vault = PlacedNamespace::vault(id, StoreId::parse("store_testtoken11")?);
        let store = S3EventStore {
            storage,
            placed: &vault,
        };
        let fixture = EventFixture::new()?;
        let mut entry = LocalEventWrite {
            event_id: fixture.event_id,
            bytes: fixture.bytes.into(),
        };
        store.validate_manifest_events(slice::from_ref(&entry))?;
        entry.event_id = EventFixture::new()?.event_id;
        assert!(store.validate_manifest_events(&[entry]).is_err());
        Ok(())
    }
}
