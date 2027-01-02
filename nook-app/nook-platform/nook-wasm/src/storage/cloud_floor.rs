//! A lower bound on admitted cloud history, never a source of membership.
//! A device-authenticated checkpoint can resume a provider feed. Only a
//! fresh authorized response and signed graph admission can advance history.
mod checkpoint;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
pub(crate) use checkpoint::{
    CloudCheckpoint, CloudGuard, CloudResume, Cursor, Restart, Restoration, Restored,
};
use js_sys::{JsString, Uint8Array};
use nook_core::{
    DriveEventParent, EventId, EventLogLocation, ICloudRequest, KeyringId, PlacedNamespace,
    Sha256Hex,
};
use rexie::{Store, Transaction, TransactionMode};
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};
use wasm_bindgen::JsCast;

enum ReceiptRow {
    Digest(JsString, JsString),
    Body(JsString, Uint8Array),
}

use super::icloud::{ICLOUD_CONTAINER_ID, ICLOUD_ENVIRONMENT, ICloudLocation};
use super::provider_request::{
    HistoryError, ProviderRequestExt, ResponseError, store::StoreOperation,
};
use crate::{NookDatabase, NookError};

const RECEIPTS: &str = "provider_receipts";
const MAX_EVENTS: usize = 1_000_000;
const DIGEST_BYTES: usize = 32;

/// The credential-free identity shared by native discovery and durable receipts.
/// Its precise spelling is part of the stored rollback key.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ProviderFloorRef {
    target: String,
}

impl ProviderFloorRef {
    pub(crate) fn github(repository: &str) -> Self {
        Self {
            target: format!("github:{}:", repository.to_ascii_lowercase()),
        }
    }
}

impl From<&DriveEventParent> for ProviderFloorRef {
    fn from(root: &DriveEventParent) -> Self {
        Self {
            target: format!("drive:{}", root.folder_id),
        }
    }
}

impl TryFrom<&ICloudLocation<'_>> for ProviderFloorRef {
    type Error = NookError;

    fn try_from(location: &ICloudLocation<'_>) -> Result<Self, Self::Error> {
        let target = serde_json::to_string(&(
            "icloud",
            ICLOUD_CONTAINER_ID,
            ICLOUD_ENVIRONMENT,
            location.share.as_ref(),
        ))
        .map_err(|source| ICloudRequest::ZoneLookup.response_error(ResponseError::Share(source)))?;
        Ok(Self { target })
    }
}

impl From<&ProviderFloorRef> for Sha256Hex {
    fn from(provider: &ProviderFloorRef) -> Self {
        Self::from_bytes(provider.target.as_bytes())
    }
}

struct Receipt {
    transaction: Transaction,
    rows: Store,
}

impl Receipt {
    async fn open(mode: TransactionMode) -> Result<Self, NookError> {
        let database = NookDatabase::open_nook_database().await?;
        let transaction = database
            .transaction(&[RECEIPTS], mode)
            .map_err(|error| StoreOperation::History.failed(error))?;
        let rows = transaction
            .store(RECEIPTS)
            .map_err(|error| StoreOperation::History.failed(error))?;
        Ok(Self { transaction, rows })
    }

    // Rexie queues every put before yielding, so cancellation cannot commit
    // just the membership revision while losing the corresponding cursor.
    async fn write(&self, rows: Vec<ReceiptRow>) -> Result<(), NookError> {
        self.rows
            .put_all(rows.into_iter().map(|row| match row {
                ReceiptRow::Digest(key, value) => (value.into(), Some(key.into())),
                ReceiptRow::Body(key, value) => (value.into(), Some(key.into())),
            }))
            .await
            .map_err(|error| StoreOperation::History.failed(error))
    }

    async fn finish(self) -> Result<(), NookError> {
        if !self
            .transaction
            .done()
            .await
            .map_err(|error| StoreOperation::History.failed(error))?
            .is_committed()
        {
            return Err(NookError::IndexedDb(
                "Cloud history transaction aborted".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Keys {
    revision: JsString,
    history: JsString,
    target: Sha256Hex,
    stamp: JsString,
    resume: JsString,
}

impl Keys {
    fn new(provider: &ProviderFloorRef, location: &EventLogLocation) -> Self {
        let target = Sha256Hex::from(provider);
        let log = match location {
            EventLogLocation::Vault(store) => format!("{target}:vault:{}", store.as_str()),
            EventLogLocation::Keyring(keyring) => {
                format!("{target}:identity:{}", keyring.as_str())
            }
        };
        let key = Sha256Hex::from_bytes(log.as_bytes());
        Self {
            revision: format!("cloud_floor_v1:{key}").into(),
            history: format!("cloud_ids_v1:{key}").into(),
            stamp: format!("cloud_stamp_v1:{key}").into(),
            resume: format!("cloud_resume_v1:{key}").into(),
            target: key,
        }
    }

    async fn revision(&self, db: &Receipt) -> Result<Option<Sha256Hex>, NookError> {
        let row = db
            .rows
            .get(self.revision.clone().into())
            .await
            .map_err(|error| StoreOperation::History.failed(error))?;
        let Some(row) = row else {
            for key in [&self.history, &self.resume, &self.stamp] {
                if db
                    .rows
                    .key_exists(key.clone().into())
                    .await
                    .map_err(|error| StoreOperation::History.failed(error))?
                {
                    return Err(CloudFloor::rollback());
                }
            }
            return Ok(None);
        };
        let text = row
            .dyn_ref::<JsString>()
            .ok_or(HistoryError::RevisionType)?;
        if text.length() != 64 {
            return Err(CloudFloor::rollback());
        }
        Sha256Hex::parse(&String::from(text))
            .map(Some)
            .map_err(|source| HistoryError::Revision(source).into())
    }
}

#[derive(Default)]
struct Snapshot {
    revision: Option<Sha256Hex>,
    ids: BTreeSet<EventId>,
}

pub(crate) struct CloudFloor {
    keys: Keys,
    binding: Sha256Hex,
    keyring: KeyringId,
    guard: RefCell<Option<CloudGuard>>,
    cached: RefCell<Rc<Snapshot>>,
}

pub(crate) struct CloudRemoval {
    keys: Keys,
    guard: CloudGuard,
}

enum Operation {
    Check,
    RequirePrior,
    Admit,
    Publish,
}

impl CloudFloor {
    pub(crate) fn new(provider: &ProviderFloorRef, placed: &PlacedNamespace) -> Self {
        Self {
            keys: Keys::new(provider, placed.location()),
            binding: Self::binding(provider, placed),
            keyring: placed.keyring().clone(),
            cached: RefCell::default(),
            guard: RefCell::default(),
        }
    }

    fn binding(provider: &ProviderFloorRef, placed: &PlacedNamespace) -> Sha256Hex {
        let target = Sha256Hex::from(provider);
        Sha256Hex::from_bytes(format!("{target}:{}", placed.root()).as_bytes())
    }

    pub(crate) fn matches(&self, provider: &ProviderFloorRef, placed: &PlacedNamespace) -> bool {
        self.binding == Self::binding(provider, placed)
    }

    fn rollback() -> NookError {
        NookError::Database("Cloud history is incomplete or changed location.".into())
    }

    pub(crate) async fn require_unfiled(
        provider: &ProviderFloorRef,
        location: &EventLogLocation,
    ) -> Result<(), NookError> {
        let db = Receipt::open(TransactionMode::ReadOnly).await?;
        if Keys::new(provider, location).revision(&db).await?.is_some() {
            return Err(Self::rollback());
        }
        db.finish().await
    }

    // A warm unchanged check reads only a 64-character revision. The cache is
    // scoped to this manager instance. No global or persisted shortcut grants
    // permission to omit the provider read or signed graph validation.
    async fn read(&self, db: &Receipt) -> Result<Rc<Snapshot>, NookError> {
        let revision = self.keys.revision(db).await?;
        let cached = Rc::clone(&self.cached.borrow());
        if cached.revision == revision {
            return Ok(cached);
        }
        let Some(revision) = revision else {
            return Err(Self::rollback());
        };
        let row = db
            .rows
            .get(self.keys.history.clone().into())
            .await
            .map_err(|error| StoreOperation::History.failed(error))?
            .ok_or_else(Self::rollback)?;
        let bytes = row
            .dyn_ref::<Uint8Array>()
            .ok_or(HistoryError::HistoryType)?;
        let len = bytes.length() as usize;
        let prefix = self.binding.as_str().as_bytes();
        if len <= prefix.len()
            || len > prefix.len() + DIGEST_BYTES * MAX_EVENTS
            || !(len - prefix.len()).is_multiple_of(DIGEST_BYTES)
        {
            return Err(Self::rollback());
        }
        let body = bytes.to_vec();
        let data = body.strip_prefix(prefix).ok_or_else(Self::rollback)?;
        if Sha256Hex::from_bytes(&body) != revision {
            return Err(Self::rollback());
        }
        let mut ids = BTreeSet::new();
        for chunk in data.as_chunks::<DIGEST_BYTES>().0 {
            let id = EventId::from_sha256_hex(&hex::encode(chunk)).map_err(HistoryError::Event)?;
            if !ids.insert(id) {
                return Err(Self::rollback());
            }
        }
        if !cached.ids.is_subset(&ids) {
            return Err(Self::rollback());
        }
        Ok(Rc::new(Snapshot {
            revision: Some(revision),
            ids,
        }))
    }

    fn pack(
        &self,
        ids: BTreeSet<EventId>,
        rows: &mut Vec<ReceiptRow>,
    ) -> Result<Rc<Snapshot>, NookError> {
        if ids.len() > MAX_EVENTS {
            return Err(Self::rollback());
        }
        let mut bytes = self.binding.as_str().as_bytes().to_vec();
        bytes.reserve(ids.len() * DIGEST_BYTES);
        for id in &ids {
            let start = bytes.len();
            URL_SAFE_NO_PAD
                .decode_vec(id.encoded_digest(), &mut bytes)
                .map_err(|source| HistoryError::Digest(source.into()))?;
            if bytes.len() - start != DIGEST_BYTES {
                return Err(Self::rollback());
            }
        }
        let revision = Sha256Hex::from_bytes(&bytes);
        rows.extend([
            ReceiptRow::Body(
                self.keys.history.clone(),
                Uint8Array::from(bytes.as_slice()),
            ),
            ReceiptRow::Digest(
                self.keys.revision.clone(),
                JsString::from(revision.as_str()),
            ),
        ]);
        Ok(Rc::new(Snapshot {
            revision: Some(revision),
            ids,
        }))
    }

    async fn apply(&self, operation: Operation, ids: &BTreeSet<EventId>) -> Result<(), NookError> {
        if ids.len() > MAX_EVENTS {
            return Err(Self::rollback());
        }
        let mode = match operation {
            Operation::Check | Operation::RequirePrior => TransactionMode::ReadOnly,
            Operation::Admit | Operation::Publish => TransactionMode::ReadWrite,
        };
        let db = Receipt::open(mode).await?;
        let prior = self.read(&db).await?;
        if matches!(operation, Operation::RequirePrior) && prior.ids.is_empty() {
            return Err(Self::rollback());
        }
        if !prior.ids.is_subset(ids) {
            return Err(match operation {
                Operation::Publish => NookError::CloudInventoryConflict,
                Operation::Admit | Operation::Check | Operation::RequirePrior => Self::rollback(),
            });
        }
        let current = match operation {
            Operation::Admit | Operation::Publish if ids.len() != prior.ids.len() => {
                let mut rows = Vec::new();
                let next = self.pack(ids.clone(), &mut rows)?;
                // Advancing the bare floor invalidates any prior sealed body.
                rows.push(ReceiptRow::Body(
                    self.keys.resume.clone(),
                    Uint8Array::new_with_length(0),
                ));
                rows.push(ReceiptRow::Digest(
                    self.keys.stamp.clone(),
                    JsString::from(""),
                ));
                if let Err(error) = db.write(rows).await {
                    return Err(error.abort_transaction(db.transaction).await);
                }
                next
            }
            Operation::Check | Operation::RequirePrior | Operation::Admit | Operation::Publish => {
                prior
            }
        };
        db.finish().await?;
        self.cached.replace(current);
        Ok(())
    }

    pub(crate) async fn check(&self, ids: &BTreeSet<EventId>) -> Result<(), NookError> {
        self.apply(Operation::Check, ids).await
    }

    /// Reject interrupted epoch-pair repair without a previously observed
    /// prefix. The caller still validates the signed graph and publisher.
    pub(crate) async fn require_prior(&self, ids: &BTreeSet<EventId>) -> Result<(), NookError> {
        self.apply(Operation::RequirePrior, ids).await
    }

    pub(crate) async fn admit(&self, ids: &BTreeSet<EventId>) -> Result<(), NookError> {
        self.apply(Operation::Admit, ids).await
    }

    /// The caller supplies the entire admitted set plus confirmed additions.
    /// An intervening publication cannot be silently acknowledged.
    pub(crate) async fn published(&self, ids: &BTreeSet<EventId>) -> Result<(), NookError> {
        self.apply(Operation::Publish, ids).await
    }

    pub(crate) async fn before_removal(&self) -> Result<CloudRemoval, NookError> {
        let db = Receipt::open(TransactionMode::ReadOnly).await?;
        self.read(&db).await?;
        let guard = self.keys.guard(&db).await?;
        db.finish().await?;
        Ok(CloudRemoval {
            keys: self.keys.clone(),
            guard,
        })
    }
}

impl CloudRemoval {
    pub(crate) async fn retire(self) -> Result<(), NookError> {
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        if self.keys.guard(&db).await? != self.guard {
            return Err(CloudFloor::rollback());
        }
        // Poll all four requests together before yielding. Cancellation must
        // never let the browser auto-commit a subset of the deletion.
        let deleted = futures_util::try_join!(
            db.rows.delete(self.keys.resume.into()),
            db.rows.delete(self.keys.stamp.into()),
            db.rows.delete(self.keys.history.into()),
            db.rows.delete(self.keys.revision.into()),
        );
        if let Err(error) = deleted {
            return Err(StoreOperation::History
                .failed(error)
                .abort_transaction(db.transaction)
                .await);
        }
        db.finish().await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use nook_core::{KeyringId, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn cloud_floor_rechecks_restarts_and_rejects_competing_publication_or_removal()
    -> anyhow::Result<()> {
        let store = StoreId::generate()?;
        let placed = PlacedNamespace::vault(KeyringId::parse("idn_abcdefghijk")?, store.clone());
        let moved = PlacedNamespace::vault(KeyringId::parse("idn_zyxwvutsrqp")?, store);
        let target = &ProviderFloorRef::github("owner/nook");
        let first = CloudFloor::new(target, &placed);
        let observed = BTreeSet::from([EventId::from_sha256_hex(&"ac".repeat(32))?]);
        let mut updated = observed.clone();
        updated.insert(EventId::from_sha256_hex(&"de".repeat(32))?);
        first.check(&updated).await?;
        assert!(first.require_prior(&updated).await.is_err());
        CloudFloor::require_unfiled(target, placed.location()).await?;
        first.admit(&observed).await?;
        first.require_prior(&updated).await?;
        let initial = Rc::clone(&first.cached.borrow());
        first.check(&observed).await?;
        first.admit(&observed).await?;
        assert!(Rc::ptr_eq(&initial, &first.cached.borrow()));
        assert!(first.matches(target, &placed));
        assert!(!first.matches(target, &moved));
        let elsewhere = ProviderFloorRef::from(&DriveEventParent::shared_folder_id("elsewhere"));
        assert!(!first.matches(&elsewhere, &placed));
        CloudFloor::require_unfiled(&elsewhere, placed.location()).await?;
        assert!(
            CloudFloor::require_unfiled(target, placed.location())
                .await
                .is_err()
        );
        assert!(
            CloudFloor::new(target, &moved)
                .check(&updated)
                .await
                .is_err()
        );
        let other = CloudFloor::new(target, &placed);
        other.check(&observed).await?;
        let stale = other.before_removal().await?;
        first.published(&updated).await?;
        assert!(matches!(
            other.published(&observed).await,
            Err(NookError::CloudInventoryConflict)
        ));
        assert!(stale.retire().await.is_err());
        let restart = CloudFloor::new(target, &placed);
        assert!(restart.check(&observed).await.is_err());
        assert!(restart.require_prior(&observed).await.is_err());
        restart.require_prior(&updated).await?;
        assert!(restart.admit(&observed).await.is_err());
        restart.admit(&updated).await?;
        restart.before_removal().await?.retire().await?;
        CloudFloor::require_unfiled(target, placed.location()).await?;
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
    async fn cloud_floor_rejects_corrupt_or_partial_keyring_receipts() -> anyhow::Result<()> {
        let placed = PlacedNamespace::from(KeyringId::parse("idn_abcdefghijk")?);
        let target = ProviderFloorRef {
            target: format!("drive:{}", StoreId::generate()?),
        };
        let floor = CloudFloor::new(&target, &placed);
        let observed = BTreeSet::from([EventId::from_sha256_hex(&"ca".repeat(32))?]);
        floor.admit(&observed).await?;
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        let corrupt = Uint8Array::new_with_length(96);
        db.rows
            .put(&corrupt, Some(&floor.keys.history))
            .await
            .map_err(|error| StoreOperation::History.failed(error))?;
        db.finish().await?;
        let restart = CloudFloor::new(&target, &placed);
        assert!(restart.check(&observed).await.is_err());
        assert!(restart.require_prior(&observed).await.is_err());
        assert!(restart.before_removal().await.is_err());
        let db = Receipt::open(TransactionMode::ReadWrite).await?;
        db.rows
            .delete(floor.keys.revision.into())
            .await
            .map_err(|error| StoreOperation::History.failed(error))?;
        db.finish().await?;
        assert!(restart.admit(&observed).await.is_err());
        assert!(
            CloudFloor::require_unfiled(&target, placed.location())
                .await
                .is_err()
        );
        Ok(())
    }
}
