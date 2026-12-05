//! A saved cursor is a starting point for fresh, authenticated provider I/O.
//! Its stamp is independent of membership. Two observations of the same IDs
//! can still refer to different provider cursors.
use super::{CloudFloor, Keys, Receipt, Snapshot};
use crate::NookError;
use crate::storage::ResumeEvidence;
use js_sys::{JsString, Uint8Array};
use nook_core::{
    AppKey, CloudCheckpointCipher, CloudCheckpointError, CloudCheckpointSize, EventId,
    EventLogLocation, IdentityId, PlacedNamespace, Sha256Hex,
};
use rexie::TransactionMode;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::BTreeSet, rc::Rc};
use wasm_bindgen::JsCast;

pub(crate) struct CloudCheckpoint<'a, T> {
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
    identity: IdentityId,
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
    fn open<T: DeserializeOwned>(&self, device: &AppKey, row: Uint8Array) -> Option<Envelope<T>> {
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
            .and_then(|row| guard.open::<T>(device, row));
        let restored = if let Some(Envelope {
            identity,
            checkpoint,
        }) = envelope
        {
            let placed = match location {
                EventLogLocation::Vault(store) => PlacedNamespace::vault(identity, store.clone()),
                EventLogLocation::Identity(id) if id == &identity => {
                    PlacedNamespace::identity_log(identity)
                }
                EventLogLocation::Identity(_) => return Err(Self::rollback()),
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

    pub(crate) async fn admit_checkpoint<T: Serialize>(
        &self,
        request: CloudCheckpoint<'_, T>,
    ) -> Result<(), NookError> {
        self.checkpoint(request).await
    }

    pub(crate) async fn published_checkpoint<T: Serialize>(
        &self,
        request: CloudCheckpoint<'_, T>,
    ) -> Result<(), NookError> {
        self.checkpoint(request).await
    }

    async fn checkpoint<T: Serialize>(
        &self,
        request: CloudCheckpoint<'_, T>,
    ) -> Result<(), NookError> {
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        let result = self.stage_checkpoint(&db, request).await;
        let (snapshot, guard) = match result {
            Ok(staged) => staged,
            Err(error) => {
                let _ = db.transaction.abort().await;
                return Err(error);
            }
        };
        db.finish().await?;
        self.cached.replace(snapshot);
        self.guard.replace(Some(guard));
        Ok(())
    }

    async fn stage_checkpoint<T: Serialize>(
        &self,
        db: &Receipt,
        request: CloudCheckpoint<'_, T>,
    ) -> Result<(Rc<Snapshot>, CloudGuard), NookError> {
        let mut guard = self.current_guard(db).await?;
        let prior = self.read(db).await?;
        if !prior.ids.is_subset(request.ids) {
            return Err(Self::rollback());
        }
        if request.ids.is_empty() {
            return Ok((prior, guard));
        }
        let mut rows = Vec::new();
        let current = if prior.ids.len() == request.ids.len() {
            prior
        } else {
            self.pack(request.ids.clone(), &mut rows)?
        };
        let revision = current.revision.as_ref().ok_or_else(Self::rollback)?;
        let cipher = CloudCheckpointCipher {
            device: request.device,
            target: &guard.target,
            revision,
        };
        let encoded = cipher.seal(&Envelope {
            identity: self.identity.clone(),
            checkpoint: request.checkpoint,
        });
        let bytes = match encoded {
            Ok(bytes) => bytes,
            Err(CloudCheckpointError::Oversize) => {
                tracing::warn!(
                    "Cloud checkpoint exceeds the local limit. Restart will use fresh discovery."
                );
                Default::default()
            }
            Err(CloudCheckpointError::Unavailable) => {
                return Err(NookError::Database(
                    "Could not protect cloud checkpoint.".to_owned(),
                ));
            }
        };
        let stamp = Sha256Hex::from_bytes(&bytes);
        rows.extend([
            (
                Uint8Array::from(bytes.as_ref()).into(),
                Some(self.keys.resume.clone().into()),
            ),
            (
                JsString::from(stamp.as_str()).into(),
                Some(self.keys.stamp.clone().into()),
            ),
        ]);
        db.rows
            .put_all(rows.into_iter())
            .await
            .map_err(Receipt::failed)?;
        guard.revision.clone_from(&current.revision);
        guard.stamp = Some(stamp);
        Ok((current, guard))
    }
}
