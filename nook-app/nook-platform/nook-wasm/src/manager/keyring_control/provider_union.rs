//! Pull the complete advertised membership history before any keyring write.

use super::NookKeyringLogSyncOutcome;
use crate::manager::ManagerError;
use crate::manager::NookVaultManager;
use crate::manager::event_log::ManifestWrite;
use crate::storage::keyring_log::KeyringLogWrite;
use crate::storage::remote_event::RemoteEventRead;
use crate::{NookDatabase, NookError};
use nook_core::{
    EventLogLocation, KeyringControlLog, KeyringControlState, KeyringEvent, KeyringId,
    LocalEventWrite, MultiDeviceError, StorageMode,
};

impl NookVaultManager {
    pub(in crate::manager) async fn union_keyring_log_with_current_provider(
        &mut self,
        keyring_id: &KeyringId,
    ) -> Result<(KeyringControlLog, NookKeyringLogSyncOutcome), NookError> {
        let log = NookDatabase::load_keyring_log(keyring_id).await?;
        let before = log.event_ids().len();
        match self.union_provider_keyring_events(log).await {
            Err(error) if error.is_publication_conflict() => {
                let retry = async {
                    let durable = NookDatabase::load_keyring_log(keyring_id).await?;
                    self.union_provider_keyring_events(durable).await
                }
                .await;
                match retry {
                    Ok((merged, mut outcome)) => {
                        outcome.pulled_new_events |= merged.event_ids().len() > before;
                        Ok((merged, outcome))
                    }
                    Err(retry) => Err(ManagerError::PublicationRetry {
                        retry: Box::new(retry),
                        conflict: Box::new(error),
                    }
                    .into()),
                }
            }
            result => result,
        }
    }

    async fn authorize_keyring_publisher(
        &mut self,
        log: &KeyringControlLog,
    ) -> Result<(), NookError> {
        let publisher = self.unlocked_app_key()?;
        let state = KeyringControlState::project(log)?;
        if state.revoked.contains(publisher.app_id()) {
            Self::apply_keyring_state_locally(&publisher, &state).await?;
            return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
        }
        let member = state
            .member(publisher.app_id())
            .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
        if member.keys.encryption_public_key != publisher.public_key()
            || member.keys.signing_public_key
                != nook_core::DeviceSigningPublicKey::from(&self.ensure_signing_identity().await?)
        {
            return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
        }

        Ok(())
    }

    async fn union_provider_keyring_events(
        &mut self,
        mut log: KeyringControlLog,
    ) -> Result<(KeyringControlLog, NookKeyringLogSyncOutcome), NookError> {
        let location = EventLogLocation::Keyring(log.keyring_id().clone());
        let remote_ids = self.discover_provider_event_ids_at(&location).await?;
        let mut outgoing = log.event_ids();
        outgoing.retain(|id| !remote_ids.contains(id));
        let mut pulled = Vec::new();
        for event_id in &remote_ids {
            if let Some(_known) = log.event(event_id) {
                continue;
            }
            let RemoteEventRead::Retrieved(bytes) =
                self.read_provider_event_at(&location, event_id).await?
            else {
                return Err(NookError::Precondition(
                    nook_core::EnginePrecondition::KeyringEventMissing,
                ));
            };
            let bytes = LocalEventWrite {
                event_id: event_id.clone(),
                bytes,
            }
            .normalize_provider_copy(&location)
            .map_err(|error| match error {
                nook_core::EventError::RemoteEventIdMismatch { .. } => {
                    NookError::from(ManagerError::KeyringMismatch(error))
                }
                other => other.into(),
            })?
            .bytes;
            let event = KeyringEvent::parse_storage_bytes(&bytes)?;
            log = log.insert(event).map_err(|rejection| rejection.cause)?.log;
            pulled.push((event_id.clone(), bytes));
        }
        if StorageMode::from(&self.storage) != StorageMode::Local {
            if !remote_ids.is_empty() {
                log.validate_manifest(&remote_ids)?;
                self.admit_manifest(&location, &remote_ids).await?;
            }
            log.validate_manifest(&log.event_ids().into_iter().collect())?;
        }
        NookDatabase::save_keyring_events(KeyringLogWrite {
            keyring_id: log.keyring_id(),
            events: &pulled,
        })
        .await?;
        if StorageMode::from(&self.storage) != StorageMode::Local {
            if !outgoing.is_empty() {
                // A second tab can commit a revocation while this pull is in flight.
                log = NookDatabase::load_keyring_log(log.keyring_id()).await?;
                log.validate_manifest(&log.event_ids().into_iter().collect())?;
                self.authorize_keyring_publisher(&log).await?;
            }
            let events = log
                .ordered_applicable_events()?
                .into_iter()
                .filter(|(id, _)| !remote_ids.contains(*id))
                .map(|(id, event)| Ok((id.clone(), event.serialize_storage_yaml()?)))
                .collect::<Result<Vec<_>, NookError>>()?;
            self.publish_events_at(
                &location,
                ManifestWrite {
                    approved: &remote_ids,
                    events: &events,
                },
            )
            .await?;
        }
        Ok((
            log,
            NookKeyringLogSyncOutcome {
                pulled_new_events: !pulled.is_empty(),
                pushed_new_events: !outgoing.is_empty(),
            },
        ))
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::manager::PreparedProvider;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use nook_core::{
        AppKey, EventId, EventStorageBytes, GitBlobChecksum, KeyringControlOperation,
        KeyringEventSigning, KeyringGenesisRequest, KeyringMemberKeys, MemberLabel,
        PlacedNamespace, PublicKeyringLabel, SigningIdentity, StoreId,
    };
    use serde::Serialize;
    use wasm_bindgen_test::wasm_bindgen_test;

    const TREE_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[derive(Serialize)]
    struct BranchTip {
        sha: &'static str,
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
        sha: GitBlobChecksum,
        mode: &'static str,
        path: String,
        r#type: &'static str,
    }

    #[derive(Serialize)]
    struct File {
        sha: GitBlobChecksum,
        encoding: &'static str,
        content: String,
    }

    #[derive(Serialize)]
    struct HistoricalEnvelope {
        #[serde(flatten)]
        body: nook_core::KeyringEventBody,
        signature: nook_core::Ed25519Signature,
    }

    struct MembershipHistory {
        app: AppKey,
        id: KeyringId,
        events: Vec<(EventId, EventStorageBytes)>,
    }

    impl MembershipHistory {
        fn new() -> anyhow::Result<Self> {
            let id = KeyringId::generate()?;
            let app = AppKey::generate();
            let (signer, _) = SigningIdentity::generate()?;
            let at = NookVaultManager::keyring_event_time()?;
            let signing = || KeyringEventSigning {
                signing_key: signer.signing_key(),
                created_at: &at,
            };
            let genesis = KeyringEvent::genesis(KeyringGenesisRequest {
                keyring_id: &id,
                founder: KeyringMemberKeys {
                    app_id: app.app_id().clone(),
                    encryption_public_key: app.public_key(),
                    signing_public_key: (&signer).into(),
                    label: MemberLabel::from("Laptop".to_owned()),
                },
                signing: signing(),
            })?;
            let log = KeyringControlLog::from(id.clone())
                .insert(genesis)
                .map_err(|rejection| rejection.cause)?
                .log;
            let name = log.build_append(
                vec![KeyringControlOperation::KeyringPublicNameSet {
                    name: PublicKeyringLabel::parse("Team")?,
                }],
                &signing(),
            )?;
            let events = log
                .insert(name)
                .map_err(|rejection| rejection.cause)?
                .log
                .storage_bytes()?;
            Ok(Self { id, events, app })
        }

        fn tip() -> anyhow::Result<FetchRoute> {
            let tip = BranchTip {
                sha: TREE_SHA,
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
            let placed = PlacedNamespace::from(self.id.clone());
            let tree = self
                .events
                .iter()
                .map(|(id, bytes)| Blob {
                    sha: GitBlobChecksum::from(bytes),
                    mode: "100644",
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
                sha: GitBlobChecksum::from(bytes),
                encoding: "base64",
                content: STANDARD.encode(bytes.as_ref()),
            };
            Ok(FetchRoute::ok(
                "GET",
                "/git/blobs/",
                &serde_json::to_string(&file)?,
            ))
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
    async fn restart_uses_the_signed_keyring_checkpoint_only_after_a_live_probe()
    -> anyhow::Result<()> {
        let history = MembershipHistory::new()?;
        let [(_, first), (_, second)] = history.events.as_slice() else {
            anyhow::bail!("expected two signed events");
        };
        let stub = FetchStub::install(vec![
            MembershipHistory::tip()?,
            history.tree()?,
            MembershipHistory::file(first)?,
            MembershipHistory::file(second)?,
            MembershipHistory::tip()?,
            MembershipHistory::tip()?,
            // A different authenticated device cannot resume this receipt.
            MembershipHistory::tip()?,
            history.tree()?,
        ])?;
        let mut initial = NookVaultManager::new();
        initial.set_test_app_key(&history.app);
        initial.storage.provider = PreparedProvider::github_fixture("token", "owner/repo")?;
        initial
            .union_keyring_log_with_current_provider(&history.id)
            .await?;
        drop(initial);
        let mut restarted = NookVaultManager::new();
        restarted.set_test_app_key(&history.app);
        restarted.storage.provider = PreparedProvider::github_fixture("rotated", "owner/repo")?;
        for _ in 0..2 {
            let (log, outcome) = restarted
                .union_keyring_log_with_current_provider(&history.id)
                .await?;
            assert_eq!(log.storage_bytes()?, history.events);
            assert!(!outcome.pulled_new_events);
            assert!(!outcome.pushed_new_events);
        }
        let calls = stub.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.contains("/git/trees/"))
                .count(),
            1
        );
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.contains("/commits?"))
                .count(),
            3
        );
        let mut other = NookVaultManager::new();
        other.set_test_app_key(&AppKey::generate());
        other.storage.provider = PreparedProvider::github_fixture("other", "owner/repo")?;
        other
            .union_keyring_log_with_current_provider(&history.id)
            .await?;
        assert_eq!(
            stub.calls()
                .iter()
                .filter(|call| call.contains("/git/trees/"))
                .count(),
            2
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
    async fn historical_github_pull_stores_current_copies_without_republishing()
    -> anyhow::Result<()> {
        let mut history = MembershipHistory::new()?;
        let expected = history.events.clone();
        for (_, bytes) in &mut history.events {
            let event = KeyringEvent::parse_storage_bytes(bytes)?;
            *bytes = serde_json::to_vec(&HistoricalEnvelope {
                body: event.body,
                signature: event.signature,
            })?
            .into();
            assert!(KeyringEvent::parse_storage_bytes(bytes).is_err());
        }
        let [(_, first), (_, second)] = history.events.as_slice() else {
            anyhow::bail!("expected genesis and keyring name");
        };
        let stub = FetchStub::install(vec![
            MembershipHistory::tip()?,
            history.tree()?,
            MembershipHistory::file(first)?,
            MembershipHistory::file(second)?,
        ])?;
        let mut manager = NookVaultManager::new();
        manager.set_test_app_key(&history.app);
        manager.storage.provider = PreparedProvider::github_fixture("token", "owner/repo")?;
        let (log, outcome) = manager
            .union_keyring_log_with_current_provider(&history.id)
            .await?;
        assert!(outcome.pulled_new_events);
        assert!(!outcome.pushed_new_events);
        assert_eq!(log.storage_bytes()?, expected);
        assert_eq!(
            NookDatabase::load_keyring_log(&history.id)
                .await?
                .storage_bytes()?,
            expected
        );
        assert!(stub.calls().iter().all(|call| call.starts_with("GET ")));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn incomplete_keyring_pull_saves_nothing_and_rechecks_the_inventory() -> anyhow::Result<()>
    {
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
            FetchRoute::failing("GET", "/git/blobs/", 404),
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
                .union_keyring_log_with_current_provider(&history.id)
                .await,
            Err(NookError::Provider(nook_core::ProviderFailure { request: nook_core::ProviderRequest::GitHub(nook_core::GitHubRequest::BlobRead), cause: nook_core::ProviderFailureCause::Answered(answer) })) if answer == nook_core::ProviderAnswer::from(reqwest::StatusCode::NOT_FOUND)
        ));
        assert!(
            NookDatabase::load_keyring_log(&history.id)
                .await?
                .is_empty()
        );
        let (log, pulled) = manager
            .union_keyring_log_with_current_provider(&history.id)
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
            .union_keyring_log_with_current_provider(&history.id)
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
                .filter(|call| call.contains("/git/blobs/"))
                .count(),
            4
        );
        assert!(calls.iter().all(|call| call.starts_with("GET ")));
        Ok(())
    }
}
