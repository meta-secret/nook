//! A saved cursor is a starting point for fresh, authenticated provider I/O.
//! Its stamp is independent of membership. Two observations of the same IDs
//! can still refer to different provider cursors.
use super::{CloudFloor, Keys, ProviderFloorRef, Receipt, ReceiptRow, Snapshot};
use crate::NookError;
use crate::storage::drive_events::DriveCheckpoint;
use crate::storage::github_events::GitHubCheckpointVersions;
use crate::storage::icloud::ICloudCheckpoint;
use crate::storage::provider_request::{ProviderOperationError, store::StoreOperation};
use js_sys::{JsString, Uint8Array};
use nook_core::{
    AppKey, CloudCheckpointCipher, CloudCheckpointError, CloudCheckpointSize,
    CloudInventoryCheckpoint, EventId, EventLogLocation, KeyringId, PlacedNamespace, Sha256Hex,
};
use rexie::TransactionMode;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, rc::Rc};
use wasm_bindgen::JsCast;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Restart {
    pub(crate) membership: CloudInventoryCheckpoint,
    pub(crate) cursor: Cursor,
    pub(crate) revision: Sha256Hex,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum Cursor {
    Github {
        account: Sha256Hex,
        state: GitHubCheckpointVersions,
    },
    Drive {
        account: Sha256Hex,
        state: DriveCheckpoint,
    },
    ICloud(ICloudCheckpoint),
}

pub(crate) enum CloudCheckpoint<'a> {
    Record {
        device: &'a AppKey,
        ids: &'a BTreeSet<EventId>,
        checkpoint: Box<Restart>,
    },
    Omit(&'a BTreeSet<EventId>),
}

impl CloudCheckpoint<'_> {
    fn ids(&self) -> &BTreeSet<EventId> {
        match self {
            Self::Record { ids, .. } | Self::Omit(ids) => ids,
        }
    }
}

pub(crate) struct Restored {
    pub(crate) placed: PlacedNamespace,
    pub(crate) ids: BTreeSet<EventId>,
    pub(crate) checkpoint: Restart,
}

pub(crate) enum Restoration {
    Cold,
    Available(Box<Restored>),
}

pub(crate) struct CloudResume {
    pub(crate) guard: CloudGuard,
    pub(crate) restored: Restoration,
}

struct StagedCheckpoint {
    snapshot: Rc<Snapshot>,
    guard: CloudGuard,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct CloudGuard {
    target: Sha256Hex,
    pub(super) revision: Option<Sha256Hex>,
    stamp: Option<Sha256Hex>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    #[serde(rename = "identity")]
    keyring: KeyringId,
    checkpoint: Restart,
}

impl Keys {
    pub(super) async fn guard(&self, db: &Receipt) -> Result<CloudGuard, NookError> {
        let revision = self.revision(db).await?;
        let row = db
            .rows
            .get(self.stamp.clone().into())
            .await
            .map_err(|error| StoreOperation::History.failed(error))?;
        // An invalid optional stamp prevents resume. It cannot invalidate
        // the independent, mandatory membership revision checked above.
        let stamp = match row
            .as_ref()
            .and_then(JsCast::dyn_ref::<JsString>)
            .filter(|text| text.length() == 64)
            .map(|text| Sha256Hex::parse(&String::from(text)))
            .transpose()
        {
            Ok(stamp) => stamp,
            Err(cause) => {
                tracing::debug!(%cause, "Discarded invalid cloud checkpoint stamp");
                None
            }
        };
        Ok(CloudGuard {
            target: self.target.clone(),
            revision,
            stamp,
        })
    }
}

impl CloudGuard {
    fn open(
        &self,
        device: &AppKey,
        row: &Uint8Array,
    ) -> Result<Option<Envelope>, CloudCheckpointError> {
        let (Some(stamp), Some(revision)) = (&self.stamp, &self.revision) else {
            return Ok(None);
        };
        if !CloudCheckpointSize::from(row.length()).supported() {
            return Ok(None);
        }
        let bytes = row.to_vec();
        if Sha256Hex::from_bytes(&bytes) != *stamp {
            return Ok(None);
        }
        CloudCheckpointCipher {
            device,
            target: &self.target,
            revision,
        }
        .open(&bytes.into())
        .map(Some)
    }
}

impl CloudFloor {
    pub(crate) fn with_guard(
        provider: &ProviderFloorRef,
        placed: &PlacedNamespace,
        guard: CloudGuard,
    ) -> Self {
        let floor = Self::new(provider, placed);
        floor.guard.replace(Some(guard));
        floor
    }

    pub(crate) async fn guard_at(
        provider: &ProviderFloorRef,
        location: &EventLogLocation,
    ) -> Result<CloudGuard, NookError> {
        let db = Receipt::open(TransactionMode::ReadOnly).await?;
        let guard = Keys::new(provider, location).guard(&db).await?;
        db.finish().await?;
        Ok(guard)
    }

    pub(crate) async fn open_at(
        provider: &ProviderFloorRef,
        location: &EventLogLocation,
        device: &AppKey,
    ) -> Result<CloudResume, NookError> {
        let keys = Keys::new(provider, location);
        let db = Receipt::open(TransactionMode::ReadOnly).await?;
        let guard = keys.guard(&db).await?;
        let row = db
            .rows
            .get(keys.resume.into())
            .await
            .map_err(|error| StoreOperation::History.failed(error))?;
        let envelope = match row.as_ref().and_then(JsCast::dyn_ref::<Uint8Array>) {
            Some(bytes) => match guard.open(device, bytes) {
                Ok(envelope) => envelope,
                Err(cause) => {
                    // The public display is fixed and never includes cache data.
                    tracing::debug!(%cause, "Cloud checkpoint rejected, using fresh discovery");
                    None
                }
            },
            None => None,
        };
        let restored = if let Some(Envelope {
            keyring,
            checkpoint,
        }) = envelope
        {
            let placed = match location {
                EventLogLocation::Vault(store) => PlacedNamespace::vault(keyring, store.clone()),
                EventLogLocation::Keyring(id) if id == &keyring => PlacedNamespace::from(keyring),
                EventLogLocation::Keyring(_) => return Err(Self::rollback()),
            };
            let floor = Self::new(provider, &placed);
            let prior = floor.read(&db).await?;
            Restoration::Available(Box::new(Restored {
                placed,
                ids: prior.ids.clone(),
                checkpoint,
            }))
        } else {
            Restoration::Cold
        };
        db.finish().await?;
        Ok(CloudResume { guard, restored })
    }

    async fn current_guard(&self, db: &Receipt) -> Result<CloudGuard, NookError> {
        let actual = self.keys.guard(db).await?;
        if self.guard.borrow().as_ref() != Some(&actual) {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(actual)
    }

    pub(crate) async fn admit_unchanged(&self, ids: &BTreeSet<EventId>) -> Result<(), NookError> {
        let db = Receipt::open(TransactionMode::ReadOnly).await?;
        self.current_guard(&db).await?;
        let current = self.read(&db).await?;
        if current.ids != *ids {
            return Err(NookError::CloudInventoryConflict);
        }
        db.finish().await?;
        self.cached.replace(current);
        Ok(())
    }

    pub(crate) async fn omit_checkpoint(&self, ids: &BTreeSet<EventId>) -> Result<(), NookError> {
        self.checkpoint(CloudCheckpoint::Omit(ids)).await
    }

    pub(crate) async fn checkpoint(&self, request: CloudCheckpoint<'_>) -> Result<(), NookError> {
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        let result = self.stage_checkpoint(&db, request).await;
        let StagedCheckpoint { snapshot, guard } = match result {
            Ok(staged) => staged,
            Err(error) => {
                return Err(error.abort_transaction(db.transaction).await);
            }
        };
        db.finish().await?;
        self.cached.replace(snapshot);
        self.guard.replace(Some(guard));
        Ok(())
    }

    async fn stage_checkpoint(
        &self,
        db: &Receipt,
        request: CloudCheckpoint<'_>,
    ) -> Result<StagedCheckpoint, NookError> {
        let ids = request.ids();
        let mut guard = self.current_guard(db).await?;
        let prior = self.read(db).await?;
        if !prior.ids.is_subset(ids) {
            return Err(Self::rollback());
        }
        if ids.is_empty() {
            return Ok(StagedCheckpoint {
                snapshot: prior,
                guard,
            });
        }
        let mut rows = Vec::new();
        let current = if prior.ids.len() == ids.len() {
            prior
        } else {
            self.pack(ids.clone(), &mut rows)?
        };
        let revision = current.revision.as_ref().ok_or_else(Self::rollback)?;
        let encoded = match request {
            CloudCheckpoint::Record {
                device, checkpoint, ..
            } => CloudCheckpointCipher {
                device,
                target: &guard.target,
                revision,
            }
            .seal(&Envelope {
                keyring: self.keyring.clone(),
                checkpoint: *checkpoint,
            })
            .map(Some),
            CloudCheckpoint::Omit(_) => Ok(None),
        };
        let bytes = match encoded {
            Ok(bytes) => bytes,
            Err(cause @ (CloudCheckpointError::Oversize | CloudCheckpointError::WriteLimit(_))) => {
                tracing::warn!(
                    %cause,
                    "Cloud checkpoint exceeds the local limit. Restart will use fresh discovery."
                );
                None
            }
            Err(source) => return Err(ProviderOperationError::Checkpoint(source).into()),
        };
        let body = bytes.as_deref().unwrap_or_default();
        let stamp = Sha256Hex::from_bytes(body);
        rows.extend([
            ReceiptRow::Body(self.keys.resume.clone(), Uint8Array::from(body)),
            ReceiptRow::Digest(self.keys.stamp.clone(), JsString::from(stamp.as_str())),
        ]);
        db.write(rows).await?;
        guard.revision.clone_from(&current.revision);
        guard.stamp = Some(stamp);
        Ok(StagedCheckpoint {
            snapshot: current,
            guard,
        })
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use nook_core::{CloudInventory, CloudInventorySave, CloudInventoryUpdate, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn keyring_checkpoint_keeps_its_persisted_field() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let CloudCheckpoint::Record { checkpoint, .. } = fixture.proposal("first")? else {
            anyhow::bail!("missing checkpoint")
        };
        let encoded = format!(
            r#"{{"identity":"idn_abcdefghijk","checkpoint":{}}}"#,
            serde_json::to_string(&checkpoint)?
        );
        let envelope: Envelope = serde_json::from_str(&encoded)?;
        assert_eq!(envelope.keyring.as_str(), "idn_abcdefghijk");
        assert_eq!(serde_json::to_string(&envelope)?, encoded);
        Ok(())
    }

    struct Fixture {
        target: ProviderFloorRef,
        placed: PlacedNamespace,
        device: AppKey,
        ids: BTreeSet<EventId>,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                target: ProviderFloorRef {
                    target: format!("github:{}", StoreId::generate()?),
                },
                placed: PlacedNamespace::vault(
                    KeyringId::parse("idn_abcdefghijk")?,
                    StoreId::generate()?,
                ),
                device: AppKey::generate(),
                ids: BTreeSet::from([EventId::from_sha256_hex(&"bd".repeat(32))?]),
            })
        }

        async fn restart(&self) -> Result<CloudResume, NookError> {
            CloudFloor::open_at(&self.target, self.placed.location(), &self.device).await
        }

        fn floor(&self, guard: CloudGuard) -> CloudFloor {
            CloudFloor::with_guard(&self.target, &self.placed, guard)
        }

        fn proposal(&self, cursor: &str) -> anyhow::Result<CloudCheckpoint<'_>> {
            let target = Sha256Hex::from(&self.target);
            let inventory = CloudInventory::default().observe(CloudInventoryUpdate {
                scope: &target,
                placement: &self.placed,
                ids: &self.ids,
            })?;
            let CloudInventorySave::Ready(membership) = inventory.bounded_checkpoint()? else {
                anyhow::bail!("fixture exceeds checkpoint budget")
            };
            let state = serde_json::from_value(serde_json::json!({
                "version": "V1",
                "target": target,
                "commit": "a".repeat(40),
                "tree": "b".repeat(40),
                "entries": self.ids.iter().map(|id| (id, "c".repeat(40))).collect::<Vec<_>>(),
            }))?;
            Ok(CloudCheckpoint::Record {
                device: &self.device,
                ids: &self.ids,
                checkpoint: Box::new(Restart {
                    membership,
                    cursor: Cursor::Github {
                        account: target,
                        state,
                    },
                    revision: Sha256Hex::from_bytes(cursor.as_bytes()),
                }),
            })
        }

        async fn saved(&self, cursor: &str) -> anyhow::Result<CloudFloor> {
            let resumed = self.restart().await?;
            let Restoration::Available(saved) = resumed.restored else {
                anyhow::bail!("Checkpoint unexpectedly unavailable");
            };
            assert_eq!(saved.ids, self.ids);
            assert_eq!(saved.placed, self.placed);
            assert_eq!(
                saved.checkpoint.revision,
                Sha256Hex::from_bytes(cursor.as_bytes())
            );
            Ok(self.floor(resumed.guard))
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
    async fn cloud_checkpoint_never_mixes_aborted_and_committed_history() -> anyhow::Result<()> {
        let mut data = Fixture::new()?;
        let guard = CloudFloor::guard_at(&data.target, data.placed.location()).await?;
        let writer = data.floor(guard);
        writer.checkpoint(data.proposal("initial")?).await?;
        let first = data.ids.clone();
        data.ids.insert(EventId::from_sha256_hex(&"cf".repeat(32))?);
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        writer
            .stage_checkpoint(&db, data.proposal("interrupted")?)
            .await?;
        db.transaction
            .abort()
            .await
            .map_err(|error| StoreOperation::History.failed(error))?;
        let mut previous = data.ids.clone();
        data.ids.clone_from(&first);
        data.saved("initial").await?;
        std::mem::swap(&mut data.ids, &mut previous);
        writer.checkpoint(data.proposal("committed")?).await?;
        let resumed = data.saved("committed").await?;
        assert!(resumed.admit(&first).await.is_err());
        resumed.admit_unchanged(&data.ids).await?;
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
    async fn cloud_checkpoint_cursor_only_progress_rejects_stale_tabs_and_removal()
    -> anyhow::Result<()> {
        let data = Fixture::new()?;
        let cold = data.restart().await?;
        assert!(matches!(cold.restored, Restoration::Cold));
        let writer = data.floor(cold.guard);
        writer.checkpoint(data.proposal("initial")?).await?;
        let other = data.saved("initial").await?;
        let stale = other.before_removal().await?;
        writer.checkpoint(data.proposal("advanced")?).await?;
        assert!(matches!(
            other.admit_unchanged(&data.ids).await,
            Err(NookError::CloudInventoryConflict)
        ));
        assert!(matches!(
            other.checkpoint(data.proposal("stale")?).await,
            Err(NookError::CloudInventoryConflict)
        ));
        assert!(stale.retire().await.is_err());
        let latest = data.saved("advanced").await?;
        latest.before_removal().await?.retire().await?;
        CloudFloor::require_unfiled(&data.target, data.placed.location()).await?;
        assert!(matches!(data.restart().await?.restored, Restoration::Cold));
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
    async fn cloud_checkpoint_corruption_forces_cold_without_erasing_the_floor()
    -> anyhow::Result<()> {
        let data = Fixture::new()?;
        let writer = data.floor(data.restart().await?.guard);
        writer.checkpoint(data.proposal("cursor")?).await?;
        let wrong =
            CloudFloor::open_at(&data.target, data.placed.location(), &AppKey::generate()).await?;
        assert!(matches!(wrong.restored, Restoration::Cold));
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        db.rows
            .put(&Uint8Array::new_with_length(60), Some(&writer.keys.resume))
            .await
            .map_err(|error| StoreOperation::History.failed(error))?;
        db.finish().await?;
        let corrupt = data.restart().await?;
        assert!(matches!(corrupt.restored, Restoration::Cold));
        let floor = data.floor(corrupt.guard);
        assert!(floor.check(&BTreeSet::new()).await.is_err());
        floor.checkpoint(data.proposal("refreshed")?).await?;
        data.saved("refreshed").await?;
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        db.rows
            .delete(writer.keys.history.into())
            .await
            .map_err(|error| StoreOperation::History.failed(error))?;
        db.rows
            .delete(writer.keys.revision.into())
            .await
            .map_err(|error| StoreOperation::History.failed(error))?;
        db.finish().await?;
        assert!(data.restart().await.is_err());
        assert!(
            CloudFloor::require_unfiled(&data.target, data.placed.location())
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
    async fn cloud_checkpoint_omission_and_direct_writes_require_fresh_discovery()
    -> anyhow::Result<()> {
        let mut data = Fixture::new()?;
        let writer = data.floor(data.restart().await?.guard);
        writer.checkpoint(data.proposal("cursor")?).await?;
        let stale = data.saved("cursor").await?;
        writer.omit_checkpoint(&data.ids).await?;
        assert!(matches!(data.restart().await?.restored, Restoration::Cold));
        assert!(stale.omit_checkpoint(&data.ids).await.is_err());
        writer.admit_unchanged(&data.ids).await?;
        assert!(writer.check(&BTreeSet::new()).await.is_err());
        writer.checkpoint(data.proposal("new")?).await?;
        data.saved("new").await?;
        let old = data.ids.clone();
        data.ids.insert(EventId::from_sha256_hex(&"ef".repeat(32))?);
        let direct = CloudFloor::new(&data.target, &data.placed);
        direct.published(&data.ids).await?;
        let fresh = data.restart().await?;
        assert!(matches!(fresh.restored, Restoration::Cold));
        assert!(data.floor(fresh.guard).check(&old).await.is_err());
        assert!(matches!(
            writer.admit_unchanged(&old).await,
            Err(NookError::CloudInventoryConflict)
        ));
        Ok(())
    }
}
