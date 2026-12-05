//! Pull the complete advertised membership history before any identity write.

use super::NookIdentityLogSyncOutcome;
use crate::manager::event_log::ManifestWrite;
use crate::manager::{NookVaultManager, PreparedProvider};
use crate::storage::checked_event_write::{CheckedEventWrite, CheckedEventWriteRequest};
use crate::storage::identity_log::IdentityLogWrite;
use crate::storage::remote_event::RemoteEventRead;
use crate::{NookDatabase, NookError};
use nook_core::{
    EventLogLocation, IdentityControlLog, IdentityControlState, IdentityEvent, IdentityId,
    MultiDeviceError, S3RequestFailure, StorageMode,
};

impl NookVaultManager {
    pub(in crate::manager) async fn union_identity_log_with_current_provider(
        &mut self,
        identity_id: &IdentityId,
    ) -> Result<(IdentityControlLog, NookIdentityLogSyncOutcome), NookError> {
        let log = NookDatabase::load_identity_log(identity_id).await?;
        let before = log.event_ids().len();
        let result = match self.union_provider_identity_events(log).await {
            Err(NookError::S3Request(S3RequestFailure::ManifestConflict)) => {
                let durable = NookDatabase::load_identity_log(identity_id).await?;
                self.union_provider_identity_events(durable)
                    .await
                    .map(|(merged, mut outcome)| {
                        outcome.pulled_new_events |= merged.event_ids().len() > before;
                        (merged, outcome)
                    })
            }
            result => result,
        };
        result.inspect_err(|_| {
            self.event_log
                .inventories
                .invalidate(&EventLogLocation::Identity(identity_id.clone()));
        })
    }

    async fn authorize_identity_publisher(
        &mut self,
        log: &IdentityControlLog,
    ) -> Result<(), NookError> {
        let publisher = self.unlocked_app_key()?;
        let state = IdentityControlState::project(log)?;
        if state.revoked.contains(publisher.app_id()) {
            Self::apply_identity_state_locally(&publisher, &state).await?;
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }
        let member = state
            .member(publisher.app_id())
            .ok_or(MultiDeviceError::IdentityEnrollmentRequired)?;
        if member.keys.encryption_public_key != publisher.public_key()
            || member.keys.signing_public_key != self.ensure_signing_identity().await?.public_key()
        {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }

        Ok(())
    }

    async fn union_provider_identity_events(
        &mut self,
        mut log: IdentityControlLog,
    ) -> Result<(IdentityControlLog, NookIdentityLogSyncOutcome), NookError> {
        let location = EventLogLocation::Identity(log.identity_id().clone());
        let mut remote_ids = self.discover_provider_event_ids_at(&location).await?;
        let mut outgoing = log.event_ids();
        outgoing.retain(|id| !remote_ids.contains(id));
        // Only a fresh full listing can authorize a write. A concurrent
        // change may also have introduced a new revocation to pull first.
        if !outgoing.is_empty() && self.storage.mode() != StorageMode::S3 {
            let current = self.list_provider_event_ids_at(&location).await?;
            if let Some(_removed) = remote_ids.difference(&current).next() {
                return Err(NookError::Database(
                    "Identity events disappeared during sync.".to_owned(),
                ));
            }
            outgoing.retain(|id| !current.contains(id));
            remote_ids = current;
        }

        let mut pulled = Vec::new();
        for event_id in &remote_ids {
            if let Some(_known) = log.event(event_id) {
                continue;
            }
            let RemoteEventRead::Retrieved(bytes) =
                self.read_provider_event_at(&location, event_id).await?
            else {
                return Err(NookError::Database(
                    "A listed identity event is unavailable.".to_owned(),
                ));
            };
            let event = IdentityEvent::parse_storage_bytes(&bytes)?;
            if &event.id()? != event_id {
                return Err(NookError::Database(format!(
                    "Identity event {event_id} does not match its content."
                )));
            }
            log = log.insert(event).map_err(|rejection| rejection.cause)?.log;
            pulled.push((event_id.clone(), bytes));
        }
        if self.storage.mode() == StorageMode::S3 {
            if !remote_ids.is_empty() {
                log.validate_manifest(&remote_ids)?;
                self.admit_s3_manifest(&location).await?;
            }
            log.validate_manifest(&log.event_ids().into_iter().collect())?;
        }
        NookDatabase::save_identity_events(IdentityLogWrite {
            identity_id: log.identity_id(),
            events: &pulled,
        })
        .await?;
        if self.storage.mode() == StorageMode::S3 {
            if !outgoing.is_empty() {
                self.authorize_identity_publisher(&log).await?;
            }
            let events = outgoing
                .iter()
                .map(|id| {
                    let event = log.event(id).ok_or_else(|| {
                        NookError::Database("Local identity event is unavailable.".to_owned())
                    })?;
                    Ok((id.clone(), event.serialize_storage_yaml()?))
                })
                .collect::<Result<Vec<_>, NookError>>()?;
            self.publish_s3_events_at(
                &location,
                ManifestWrite {
                    approved: &remote_ids,
                    events: &events,
                },
            )
            .await?;
        } else if let PreparedProvider::Remote(remote) = &self.storage.provider {
            for event_id in &outgoing {
                let bytes = log
                    .event(event_id)
                    .ok_or_else(|| {
                        NookError::Database("Local identity event is unavailable.".to_owned())
                    })?
                    .serialize_storage_yaml()?;
                let event = CheckedEventWrite::parse(CheckedEventWriteRequest {
                    bytes: bytes.as_ref(),
                    event_id,
                    location: &location,
                    provider: remote.label(),
                })?;
                self.put_provider_event_at(remote, event).await?;
            }
        }
        Ok((
            log,
            NookIdentityLogSyncOutcome {
                pulled_new_events: !pulled.is_empty(),
                pushed_new_events: !outgoing.is_empty(),
            },
        ))
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use nook_core::{
        AppKey, EventId, EventStorageBytes, IdentityControlOperation, IdentityEventSigning,
        IdentityGenesisRequest, IdentityMemberKeys, MemberLabel, PlacedNamespace,
        PublicKeyringLabel, SigningIdentity, StoreId,
    };
    use serde::Serialize;
    use wasm_bindgen_test::wasm_bindgen_test;

    const TREE_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[derive(Serialize)]
    struct BranchTip {
        commit: Commit,
    }

    #[derive(Serialize)]
    struct Commit {
        tree: TreeRef,
    }

    #[derive(Serialize)]
    struct TreeRef {
        sha: &'static str,
    }

    #[derive(Serialize)]
    struct RepositoryTree {
        sha: &'static str,
        tree: Vec<Blob>,
        truncated: bool,
    }

    #[derive(Serialize)]
    struct Blob {
        path: String,
        r#type: &'static str,
    }

    #[derive(Serialize)]
    struct File {
        content: String,
    }

    struct MembershipHistory {
        id: IdentityId,
        events: Vec<(EventId, EventStorageBytes)>,
    }

    impl MembershipHistory {
        fn new() -> anyhow::Result<Self> {
            let id = IdentityId::generate()?;
            let app = AppKey::generate()?;
            let (signer, _) = SigningIdentity::generate()?;
            let at = NookVaultManager::identity_event_time()?;
            let signing = || IdentityEventSigning {
                signing_key: signer.signing_key(),
                created_at: &at,
            };
            let genesis = IdentityEvent::genesis(IdentityGenesisRequest {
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
                .insert(genesis)
                .map_err(|rejection| rejection.cause)?
                .log;
            let name = log.build_append(
                vec![IdentityControlOperation::IdentityPublicNameSet {
                    name: PublicKeyringLabel::parse("Team")?,
                }],
                &signing(),
            )?;
            let events = log
                .insert(name)
                .map_err(|rejection| rejection.cause)?
                .log
                .storage_bytes()?;
            Ok(Self { id, events })
        }

        fn tip() -> anyhow::Result<FetchRoute> {
            let tip = BranchTip {
                commit: Commit {
                    tree: TreeRef { sha: TREE_SHA },
                },
            };
            Ok(FetchRoute::ok(
                "GET",
                "/commits?per_page=1",
                &serde_json::to_string(&[tip])?,
            ))
        }

        fn tree(&self) -> anyhow::Result<FetchRoute> {
            let placed = PlacedNamespace::identity_log(self.id.clone());
            let tree = self
                .events
                .iter()
                .map(|(id, _)| Blob {
                    path: placed.event_path(id),
                    r#type: "blob",
                })
                .collect();
            let reply = RepositoryTree {
                sha: TREE_SHA,
                tree,
                truncated: false,
            };
            Ok(FetchRoute::ok(
                "GET",
                "/git/trees/",
                &serde_json::to_string(&reply)?,
            ))
        }

        fn file(bytes: &EventStorageBytes) -> anyhow::Result<FetchRoute> {
            let file = File {
                content: STANDARD.encode(bytes.as_ref()),
            };
            Ok(FetchRoute::ok(
                "GET",
                "/contents/",
                &serde_json::to_string(&file)?,
            ))
        }
    }

    #[wasm_bindgen_test]
    async fn incomplete_identity_pull_saves_nothing_and_rechecks_the_inventory()
    -> anyhow::Result<()> {
        let history = MembershipHistory::new()?;
        let [(_, first), (_, second)] = history.events.as_slice() else {
            anyhow::bail!("expected genesis and keyring name");
        };
        let mut manager = NookVaultManager::new();
        manager.storage.provider = PreparedProvider::github_fixture("token", "owner/repo")?;
        let stub = FetchStub::install(vec![
            MembershipHistory::tip()?,
            history.tree()?,
            MembershipHistory::file(first)?,
            FetchRoute::failing("GET", "/contents/", 404),
            MembershipHistory::tip()?,
            history.tree()?,
            MembershipHistory::file(first)?,
            MembershipHistory::file(second)?,
            MembershipHistory::tip()?,
            history.tree()?,
            MembershipHistory::tip()?,
        ])?;
        assert!(matches!(
            manager
                .union_identity_log_with_current_provider(&history.id)
                .await,
            Err(NookError::Database(_))
        ));
        assert!(
            NookDatabase::load_identity_log(&history.id)
                .await?
                .is_empty()
        );
        let (log, pulled) = manager
            .union_identity_log_with_current_provider(&history.id)
            .await?;
        assert!(pulled.pulled_new_events);
        assert!(!pulled.pushed_new_events);
        assert_eq!(log.storage_bytes()?, history.events);

        let vault = EventLogLocation::Vault(StoreId::parse("store_abcdefghijk")?);
        assert!(
            manager
                .discover_provider_event_ids_at(&vault)
                .await?
                .is_empty()
        );
        let (again, unchanged) = manager
            .union_identity_log_with_current_provider(&history.id)
            .await?;
        assert_eq!(again.storage_bytes()?, history.events);
        assert!(!unchanged.pulled_new_events);
        assert!(!unchanged.pushed_new_events);
        let calls = stub.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.contains("/git/trees/"))
                .count(),
            3
        );
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.contains("/contents/"))
                .count(),
            4
        );
        assert!(calls.iter().all(|call| call.starts_with("GET ")));
        Ok(())
    }
}
