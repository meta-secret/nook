//! A saved cursor is a starting point for fresh, authenticated provider I/O.
//! Its stamp is independent of membership. Two observations of the same IDs
//! can still refer to different provider cursors.
use super::{CloudFloor, Keys, Receipt, ReceiptRow, Snapshot};
use crate::NookError;
use crate::storage::ResumeEvidence;
use js_sys::{JsString, Uint8Array};
use nook_core::{
    AppKey, CloudCheckpointCipher, CloudCheckpointError, CloudCheckpointSize, EventId,
    EventLogLocation, KeyringId, PlacedNamespace, Sha256Hex,
};
use rexie::TransactionMode;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::BTreeSet, rc::Rc};
use wasm_bindgen::JsCast;

pub(crate) struct CloudCheckpoint<'a, T: ?Sized> {
    pub(crate) device: &'a AppKey,
    pub(crate) ids: &'a BTreeSet<EventId>,
    pub(crate) checkpoint: &'a T,
}

pub(crate) struct Restored<T> {
    pub(crate) placed: PlacedNamespace,
    pub(crate) ids: BTreeSet<EventId>,
    pub(crate) checkpoint: T,
}

pub(crate) struct CloudResume<T> {
    pub(crate) guard: CloudGuard,
    pub(crate) restored: ResumeEvidence<Restored<T>>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct CloudGuard {
    target: Sha256Hex,
    pub(super) revision: Option<Sha256Hex>,
    stamp: Option<Sha256Hex>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    #[serde(rename = "identity")]
    keyring: KeyringId,
    checkpoint: T,
}

impl Keys {
    pub(super) async fn guard(&self, db: &Receipt) -> Result<CloudGuard, NookError> {
        let revision = self.revision(db).await?;
        let stamp = db
            .rows
            .get(self.stamp.clone().into())
            .await
            .map_err(Receipt::failed)?
            .and_then(|row| row.dyn_into::<JsString>().ok())
            .filter(|text| text.length() == 64)
            .and_then(|text| Sha256Hex::parse(&String::from(text)).ok());
        Ok(CloudGuard {
            target: self.target.clone(),
            revision,
            stamp,
        })
    }
}

impl CloudGuard {
    fn open<T: DeserializeOwned>(&self, device: &AppKey, row: &Uint8Array) -> Option<Envelope<T>> {
        let stamp = self.stamp.as_ref()?;
        let revision = self.revision.as_ref()?;
        if !CloudCheckpointSize::from(row.length()).supported() {
            return None;
        }
        let bytes = row.to_vec();
        if Sha256Hex::from_bytes(&bytes) != *stamp {
            return None;
        }
        CloudCheckpointCipher {
            device,
            target: &self.target,
            revision,
        }
        .open(&bytes.into())
        .ok()
    }
}

impl CloudFloor {
    pub(crate) fn with_guard(provider: &str, placed: &PlacedNamespace, guard: CloudGuard) -> Self {
        let floor = Self::new(provider, placed);
        floor.guard.replace(Some(guard));
        floor
    }

    pub(crate) async fn guard_at(
        provider: &str,
        location: &EventLogLocation,
    ) -> Result<CloudGuard, NookError> {
        let db = Receipt::open(TransactionMode::ReadOnly).await?;
        let guard = Keys::new(provider, location).guard(&db).await?;
        db.finish().await?;
        Ok(guard)
    }

    pub(crate) async fn open_at<T: DeserializeOwned>(
        provider: &str,
        location: &EventLogLocation,
        device: &AppKey,
    ) -> Result<CloudResume<T>, NookError> {
        let keys = Keys::new(provider, location);
        let db = Receipt::open(TransactionMode::ReadOnly).await?;
        let guard = keys.guard(&db).await?;
        let envelope = db
            .rows
            .get(keys.resume.into())
            .await
            .map_err(Receipt::failed)?
            .and_then(|row| row.dyn_into::<Uint8Array>().ok())
            .and_then(|row| guard.open::<T>(device, &row));
        let restored = if let Some(Envelope {
            keyring,
            checkpoint,
        }) = envelope
        {
            let placed = match location {
                EventLogLocation::Vault(store) => PlacedNamespace::vault(keyring, store.clone()),
                EventLogLocation::Keyring(id) if id == &keyring => {
                    PlacedNamespace::keyring_log(keyring)
                }
                EventLogLocation::Keyring(_) => return Err(Self::rollback()),
            };
            let floor = Self::new(provider, &placed);
            let prior = floor.read(&db).await?;
            ResumeEvidence::Available(Restored {
                placed,
                ids: prior.ids.clone(),
                checkpoint,
            })
        } else {
            ResumeEvidence::Cold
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

    pub(crate) async fn admit_checkpoint<T: Serialize + ?Sized>(
        &self,
        request: CloudCheckpoint<'_, T>,
    ) -> Result<(), NookError> {
        self.checkpoint(request.ids, Some(request)).await
    }

    pub(crate) async fn published_checkpoint<T: Serialize + ?Sized>(
        &self,
        request: CloudCheckpoint<'_, T>,
    ) -> Result<(), NookError> {
        self.checkpoint(request.ids, Some(request)).await
    }

    pub(crate) async fn omit_checkpoint(&self, ids: &BTreeSet<EventId>) -> Result<(), NookError> {
        self.checkpoint::<()>(ids, None).await
    }

    async fn checkpoint<T: Serialize + ?Sized>(
        &self,
        ids: &BTreeSet<EventId>,
        request: Option<CloudCheckpoint<'_, T>>,
    ) -> Result<(), NookError> {
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        let result = self.stage_checkpoint(&db, ids, request).await;
        let (snapshot, guard) = match result {
            Ok(staged) => staged,
            Err(error) => {
                db.transaction.abort().await.map_err(Receipt::failed)?;
                return Err(error);
            }
        };
        db.finish().await?;
        self.cached.replace(snapshot);
        self.guard.replace(Some(guard));
        Ok(())
    }

    async fn stage_checkpoint<T: Serialize + ?Sized>(
        &self,
        db: &Receipt,
        ids: &BTreeSet<EventId>,
        request: Option<CloudCheckpoint<'_, T>>,
    ) -> Result<(Rc<Snapshot>, CloudGuard), NookError> {
        let mut guard = self.current_guard(db).await?;
        let prior = self.read(db).await?;
        if !prior.ids.is_subset(ids) {
            return Err(Self::rollback());
        }
        if ids.is_empty() {
            return Ok((prior, guard));
        }
        let mut rows = Vec::new();
        let current = if prior.ids.len() == ids.len() {
            prior
        } else {
            self.pack(ids.clone(), &mut rows)?
        };
        let revision = current.revision.as_ref().ok_or_else(Self::rollback)?;
        let encoded = match request {
            Some(snapshot) => CloudCheckpointCipher {
                device: snapshot.device,
                target: &guard.target,
                revision,
            }
            .seal(&Envelope {
                keyring: self.keyring.clone(),
                checkpoint: snapshot.checkpoint,
            })
            .map(Some),
            None => Ok(None),
        };
        let bytes = match encoded {
            Ok(bytes) => bytes,
            Err(CloudCheckpointError::Oversize) => {
                tracing::warn!(
                    "Cloud checkpoint exceeds the local limit. Restart will use fresh discovery."
                );
                None
            }
            Err(CloudCheckpointError::Unavailable) => {
                return Err(NookError::Database(
                    "Could not protect cloud checkpoint.".to_owned(),
                ));
            }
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
        Ok((current, guard))
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use nook_core::StoreId;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn keyring_checkpoint_keeps_its_persisted_field() -> anyhow::Result<()> {
        let encoded = r#"{"identity":"idn_abcdefghijk","checkpoint":"cursor"}"#;
        let envelope: Envelope<String> = serde_json::from_str(encoded)?;
        assert_eq!(envelope.keyring.as_str(), "idn_abcdefghijk");
        assert_eq!(serde_json::to_string(&envelope)?, encoded);
        Ok(())
    }

    struct Fixture {
        target: String,
        placed: PlacedNamespace,
        device: AppKey,
        ids: BTreeSet<EventId>,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                target: format!("drive:{}", StoreId::generate()?.as_str()),
                placed: PlacedNamespace::vault(
                    KeyringId::parse("idn_abcdefghijk")?,
                    StoreId::generate()?,
                ),
                device: AppKey::generate()?,
                ids: BTreeSet::from([EventId::from_sha256_hex(&"bd".repeat(32))?]),
            })
        }

        async fn restart(&self) -> Result<CloudResume<String>, NookError> {
            CloudFloor::open_at(&self.target, self.placed.location(), &self.device).await
        }

        fn floor(&self, guard: CloudGuard) -> CloudFloor {
            CloudFloor::with_guard(&self.target, &self.placed, guard)
        }

        fn proposal<'a>(&'a self, checkpoint: &'a str) -> CloudCheckpoint<'a, str> {
            CloudCheckpoint {
                device: &self.device,
                ids: &self.ids,
                checkpoint,
            }
        }

        async fn saved(&self, cursor: &str) -> anyhow::Result<CloudFloor> {
            let resumed = self.restart().await?;
            let ResumeEvidence::Available(saved) = resumed.restored else {
                anyhow::bail!("Checkpoint unexpectedly unavailable");
            };
            assert_eq!(saved.ids, self.ids);
            assert_eq!(saved.placed, self.placed);
            assert_eq!(saved.checkpoint, cursor);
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
        writer.admit_checkpoint(data.proposal("initial")).await?;
        let first = data.ids.clone();
        data.ids.insert(EventId::from_sha256_hex(&"cf".repeat(32))?);
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        writer
            .stage_checkpoint(&db, &data.ids, Some(data.proposal("interrupted")))
            .await?;
        db.transaction.abort().await.map_err(Receipt::failed)?;
        let mut previous = data.ids.clone();
        data.ids.clone_from(&first);
        data.saved("initial").await?;
        std::mem::swap(&mut data.ids, &mut previous);
        writer
            .published_checkpoint(data.proposal("committed"))
            .await?;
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
        assert!(matches!(cold.restored, ResumeEvidence::Cold));
        let writer = data.floor(cold.guard);
        writer.admit_checkpoint(data.proposal("initial")).await?;
        let other = data.saved("initial").await?;
        let stale = other.before_removal().await?;
        writer.admit_checkpoint(data.proposal("advanced")).await?;
        assert!(matches!(
            other.admit_unchanged(&data.ids).await,
            Err(NookError::CloudInventoryConflict)
        ));
        assert!(matches!(
            other.published_checkpoint(data.proposal("stale")).await,
            Err(NookError::CloudInventoryConflict)
        ));
        assert!(stale.retire().await.is_err());
        let latest = data.saved("advanced").await?;
        latest.before_removal().await?.retire().await?;
        CloudFloor::require_unfiled(&data.target, data.placed.location()).await?;
        assert!(matches!(
            data.restart().await?.restored,
            ResumeEvidence::Cold
        ));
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
        writer.admit_checkpoint(data.proposal("cursor")).await?;
        let wrong = CloudFloor::open_at::<String>(
            &data.target,
            data.placed.location(),
            &AppKey::generate()?,
        )
        .await?;
        assert!(matches!(wrong.restored, ResumeEvidence::Cold));
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        db.rows
            .put(&Uint8Array::new_with_length(60), Some(&writer.keys.resume))
            .await
            .map_err(Receipt::failed)?;
        db.finish().await?;
        let corrupt = data.restart().await?;
        assert!(matches!(corrupt.restored, ResumeEvidence::Cold));
        let floor = data.floor(corrupt.guard);
        assert!(floor.check(&BTreeSet::new()).await.is_err());
        floor.admit_checkpoint(data.proposal("refreshed")).await?;
        data.saved("refreshed").await?;
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        db.rows
            .delete(writer.keys.history.into())
            .await
            .map_err(Receipt::failed)?;
        db.rows
            .delete(writer.keys.revision.into())
            .await
            .map_err(Receipt::failed)?;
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
        writer.admit_checkpoint(data.proposal("cursor")).await?;
        let stale = data.saved("cursor").await?;
        writer.omit_checkpoint(&data.ids).await?;
        assert!(matches!(
            data.restart().await?.restored,
            ResumeEvidence::Cold
        ));
        assert!(stale.omit_checkpoint(&data.ids).await.is_err());
        writer.admit_unchanged(&data.ids).await?;
        assert!(writer.check(&BTreeSet::new()).await.is_err());
        writer.admit_checkpoint(data.proposal("new")).await?;
        data.saved("new").await?;
        let old = data.ids.clone();
        data.ids.insert(EventId::from_sha256_hex(&"ef".repeat(32))?);
        let direct = CloudFloor::new(&data.target, &data.placed);
        direct.published(&data.ids).await?;
        let fresh = data.restart().await?;
        assert!(matches!(fresh.restored, ResumeEvidence::Cold));
        assert!(data.floor(fresh.guard).check(&old).await.is_err());
        assert!(matches!(
            writer.admit_unchanged(&old).await,
            Err(NookError::CloudInventoryConflict)
        ));
        Ok(())
    }
}
