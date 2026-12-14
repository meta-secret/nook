//! A direct provider read must prove its own complete, signed ancestry.
use crate::NookError;
use nook_core::PlacedNamespace;
use nook_core::{
    EventError, EventGraph, EventGraphInsert, EventGraphRejection, EventId, EventLogLocation,
    KeyringControlLog, KeyringEvent, LocalEventWrite, VaultEvent,
};
use std::collections::BTreeSet;

pub(crate) struct DirectLog<'a> {
    pub(crate) placed: &'a PlacedNamespace,
    pub(crate) events: &'a [LocalEventWrite],
}

impl DirectLog<'_> {
    /// Leave transport downloads and inventory digests intact. Only records
    /// passed into the current graph and storage readers need conversion.
    pub(crate) fn for_storage(
        placed: &PlacedNamespace,
        events: Vec<LocalEventWrite>,
    ) -> Result<Vec<LocalEventWrite>, NookError> {
        events
            .into_iter()
            .map(|event| Ok(event.normalize_provider_copy(placed.location())?))
            .collect()
    }

    /// The listing reader fetches every advertised object before handing it
    /// to us. Verify the actual bytes against their addresses and namespace
    /// before an open, join or recovery flow can use any of those records.
    pub(crate) fn validate(self) -> Result<BTreeSet<EventId>, NookError> {
        let events = self.events;
        let ids = events
            .iter()
            .map(|entry| entry.event_id.clone())
            .collect::<BTreeSet<_>>();
        match self.placed.location() {
            EventLogLocation::Keyring(keyring_id) => {
                let mut log = KeyringControlLog::new(keyring_id.clone());
                for entry in events {
                    let event = KeyringEvent::parse_storage_bytes(&entry.bytes)?;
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
        Ok(ids)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use nook_core::{
        AppKey, IsoTimestamp, KeyringControlOperation, KeyringEventSigning, KeyringGenesisRequest,
        KeyringId, KeyringMemberKeys, MemberLabel, PublicKeyringLabel, SigningIdentity, StoreId,
    };
    use std::slice;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(serde::Serialize)]
    struct HistoricalGenesis<'a> {
        #[serde(flatten)]
        body: &'a nook_core::KeyringEventBody,
        signature: &'a nook_core::Ed25519Signature,
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    fn direct_provider_log_requires_correct_addresses_and_signed_keyring_ancestors()
    -> anyhow::Result<()> {
        let id = KeyringId::generate()?;
        let namespace = PlacedNamespace::keyring_log(id.clone());
        let app = AppKey::generate()?;
        let (signer, _) = SigningIdentity::generate()?;
        let at = IsoTimestamp::from_trusted("2026-06-28T00:00:00Z".to_owned());
        let signing = || KeyringEventSigning {
            signing_key: signer.signing_key(),
            created_at: &at,
        };
        let root = KeyringEvent::genesis(KeyringGenesisRequest {
            keyring_id: &id,
            founder: KeyringMemberKeys {
                app_id: app.app_id().clone(),
                encryption_public_key: app.public_key(),
                signing_public_key: signer.public_key(),
                label: MemberLabel::from_trusted("Laptop".to_owned()),
            },
            signing: signing(),
        })?;
        let log = KeyringControlLog::new(id.clone())
            .insert(root.clone())
            .map_err(|rejection| rejection.cause)?
            .log;
        let child = log.build_append(
            vec![KeyringControlOperation::KeyringPublicNameSet {
                name: PublicKeyringLabel::parse("Team")?,
            }],
            &signing(),
        )?;
        let stored = |event: KeyringEvent| -> anyhow::Result<LocalEventWrite> {
            Ok(LocalEventWrite {
                event_id: event.id()?,
                bytes: event.serialize_storage_yaml()?,
            })
        };
        let tip = stored(child)?;
        assert!(
            DirectLog {
                placed: &namespace,
                events: slice::from_ref(&tip)
            }
            .validate()
            .is_err()
        );
        let expected = BTreeSet::from([root.id()?, tip.event_id.clone()]);
        let original = root.serialize_storage_yaml()?;
        let historical = LocalEventWrite {
            event_id: root.id()?,
            bytes: serde_json::to_vec(&HistoricalGenesis {
                body: &root.body,
                signature: &root.signature,
            })?
            .into(),
        };
        let events = DirectLog::for_storage(&namespace, vec![tip, historical])?;
        let Some(genesis) = events.last() else {
            anyhow::bail!("missing genesis after provider read");
        };
        assert_eq!(genesis.bytes, original);
        assert_eq!(
            DirectLog {
                placed: &namespace,
                events: &events
            }
            .validate()?,
            expected
        );
        let other = PlacedNamespace::keyring_log(KeyringId::generate()?);
        assert!(
            DirectLog {
                placed: &other,
                events: &events
            }
            .validate()
            .is_err()
        );
        let vault = PlacedNamespace::vault(id, StoreId::parse("store_testtoken11")?);
        let fixture = EventFixture::new()?;
        let mut entry = LocalEventWrite {
            event_id: fixture.event_id,
            bytes: fixture.bytes.into(),
        };
        assert_eq!(
            DirectLog {
                placed: &vault,
                events: slice::from_ref(&entry)
            }
            .validate()?,
            BTreeSet::from([entry.event_id.clone()])
        );
        entry.event_id = EventFixture::new()?.event_id;
        assert!(
            DirectLog {
                placed: &vault,
                events: &[entry]
            }
            .validate()
            .is_err()
        );
        Ok(())
    }
}
