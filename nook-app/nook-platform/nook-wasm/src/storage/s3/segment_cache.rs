//! An immutable segment cache and separate denial-only publisher floors.
//! Neither replaces a fresh authorized manifest read or event verification.
//! Both use the existing `provider_receipts` store, cleared by browser data wipe.

use js_sys::{Array, JsString, Uint8Array};
use nook_core::{
    S3Connection, S3HeadNamespace, S3HeadPayload, S3HttpRequest, S3Request, S3RequestFailure,
    S3Segment, S3SegmentEntry, S3SegmentSize, Sha256Hex, StoreId,
};
use rexie::{Store, Transaction, TransactionMode};
use std::collections::BTreeSet;
use wasm_bindgen::JsCast;

use super::S3EventStore;
use super::transport::{Classified, SignedFor};
use crate::storage::provider_request::{
    ProviderOperationError,
    store::{ProviderStoreError, StoreOperation},
};
use crate::{NookDatabase, NookError};

const RECEIPTS: &str = "provider_receipts";
const MAX_PUBLISHERS: u32 = 4096;

struct Receipts {
    transaction: Transaction,
    rows: Store,
}

impl Receipts {
    async fn open(mode: TransactionMode) -> Result<Self, NookError> {
        let database = NookDatabase::open_nook_database().await?;
        let transaction = database
            .transaction(&[RECEIPTS], mode)
            .map_err(|error| StoreOperation::S3.failed(error))?;
        let rows = transaction
            .store(RECEIPTS)
            .map_err(|error| StoreOperation::S3.failed(error))?;
        Ok(Self { transaction, rows })
    }

    async fn evict(self, key: JsString, invalid: ProviderStoreError) -> NookError {
        let result = match self.rows.delete(key.into()).await {
            Ok(()) => self.finish().await,
            Err(error) => Err(StoreOperation::S3.failed(error)),
        };
        match result {
            Ok(()) => invalid.into(),
            Err(cleanup) => ProviderOperationError::Eviction {
                invalid,
                cleanup: Box::new(cleanup),
            }
            .into(),
        }
    }

    async fn finish(self) -> Result<(), NookError> {
        if !self
            .transaction
            .done()
            .await
            .map_err(|error| StoreOperation::S3.failed(error))?
            .is_committed()
        {
            return Err(NookError::IndexedDb(
                "S3 receipt transaction aborted".into(),
            ));
        }
        Ok(())
    }
}

pub(crate) struct SegmentCache;

enum Cached {
    Missing,
    Verified(Box<S3SegmentEntry>),
}

impl SegmentCache {
    fn key(segment: &S3Segment) -> JsString {
        format!("s3_segment_v1:{}", segment.cache_key()).into()
    }

    fn decode(segment: &S3Segment, bytes: &Uint8Array) -> Result<S3SegmentEntry, S3RequestFailure> {
        S3SegmentSize::from(bytes.length()).check()?;
        segment.decode_cached(&bytes.to_vec().into())
    }

    async fn load(segment: &S3Segment) -> Result<Cached, NookError> {
        // Evict the very row that failed verification, never a replacement
        // written by another tab between the read and the eviction.
        let db = Receipts::open(TransactionMode::ReadWrite).await?;
        let key = Self::key(segment);
        let result = match db
            .rows
            .get(key.clone().into())
            .await
            .map_err(|error| StoreOperation::S3.failed(error))?
        {
            None => Cached::Missing,
            Some(value) => {
                let verified = value
                    .dyn_ref::<Uint8Array>()
                    .ok_or(ProviderStoreError::SegmentType)
                    .and_then(|bytes| {
                        Self::decode(segment, bytes).map_err(ProviderStoreError::Segment)
                    });
                match verified {
                    Ok(entry) => Cached::Verified(Box::new(entry)),
                    Err(invalid) => return Err(db.evict(key, invalid).await),
                }
            }
        };
        db.finish().await?;
        Ok(result)
    }

    async fn save(segment: &S3Segment, bytes: &[u8]) -> Result<(), NookError> {
        let db = Receipts::open(TransactionMode::ReadWrite).await?;
        db.rows
            .put(&Uint8Array::from(bytes), Some(&Self::key(segment)))
            .await
            .map_err(|error| StoreOperation::S3.failed(error))?;
        db.finish().await
    }

    /// Only a verified, canonical digest-only document can enter the cache.
    pub(super) async fn remember(
        segment: &S3Segment,
        request: &S3HttpRequest,
    ) -> Result<(), NookError> {
        let bytes = request.body();
        segment.decode_cached(bytes).at(S3Request::SegmentWrite)?;
        Self::save(segment, bytes).await
    }

    pub(super) async fn read(
        store: &S3EventStore<'_>,
        segment: &S3Segment,
    ) -> Result<S3SegmentEntry, NookError> {
        match Self::load(segment).await? {
            Cached::Verified(entry) => Ok(*entry),
            Cached::Missing => {
                let request = segment
                    .read(store.storage.signer())
                    .signed_for(S3Request::SegmentRead)?;
                let response = request.receive_head(S3HeadPayload::Segment).await?;
                let bytes = response.body.clone();
                let entry = segment.decode(response).at(S3Request::SegmentRead)?;
                Self::save(segment, &bytes).await?;
                Ok(entry)
            }
        }
    }
}

/// The key covers the connected provider and logical log, not the keyring
/// filing a vault. Each *value* includes the exact placement and publisher,
/// so moving a vault or dropping one writer cannot bypass a remembered tip.
#[derive(PartialEq, Eq, Default)]
pub(super) struct RemovalSnapshot(BTreeSet<Sha256Hex>);

impl RemovalSnapshot {
    fn validate<'a>(
        &self,
        current: &BTreeSet<Sha256Hex>,
        lineage: impl Iterator<Item = &'a S3Segment>,
    ) -> Result<(), NookError> {
        let mut missing: BTreeSet<_> = self.0.difference(current).cloned().collect();
        if !missing.is_empty() {
            for segment in lineage {
                missing.remove(&Sha256Hex::try_from(segment.cache_key())?);
                if missing.is_empty() {
                    break;
                }
            }
        }
        if !missing.is_empty() || (current.is_empty() && !self.0.is_empty()) {
            return Err(NookError::S3Request {
                request: S3Request::HeadRead,
                failure: S3RequestFailure::ManifestRollback,
            });
        }

        Ok(())
    }

    fn key(scope: &str) -> JsString {
        format!("s3_floor_v1:{scope}").into()
    }
}
impl TryFrom<&Array> for RemovalSnapshot {
    type Error = NookError;

    fn try_from(array: &Array) -> Result<Self, Self::Error> {
        if array.length() == 0 || array.length() > MAX_PUBLISHERS {
            return Err(NookError::S3Request {
                request: S3Request::HeadRead,
                failure: S3RequestFailure::ManifestRollback,
            });
        }
        let mut pins = BTreeSet::new();
        for item in array.iter() {
            let text = item.dyn_ref::<JsString>().ok_or(NookError::S3Request {
                request: S3Request::HeadRead,
                failure: S3RequestFailure::ManifestRollback,
            })?;
            if text.length() != 64 {
                return Err(NookError::S3Request {
                    request: S3Request::HeadRead,
                    failure: S3RequestFailure::ManifestRollback,
                });
            }
            let key = Sha256Hex::try_from(String::from(text))
                .map_err(ProviderOperationError::PublisherPin)?;
            if !pins.insert(key) {
                return Err(NookError::S3Request {
                    request: S3Request::HeadRead,
                    failure: S3RequestFailure::ManifestRollback,
                });
            }
        }
        Ok(Self(pins))
    }
}
impl RemovalSnapshot {
    async fn read(db: &Receipts, scope: &str) -> Result<Self, NookError> {
        match db
            .rows
            .get(Self::key(scope).into())
            .await
            .map_err(|error| StoreOperation::S3.failed(error))?
        {
            None => Ok(Self::default()),
            Some(value) => {
                Self::try_from(
                    value
                        .dyn_ref::<Array>()
                        .ok_or_else(|| NookError::S3Request {
                            request: S3Request::HeadRead,
                            failure: S3RequestFailure::ManifestRollback,
                        })?,
                )
            }
        }
    }

    async fn snapshot(scope: &str) -> Result<Self, NookError> {
        let db = Receipts::open(TransactionMode::ReadOnly).await?;
        let snapshot = Self::read(&db, scope).await?;
        db.finish().await?;
        Ok(snapshot)
    }
}

impl SegmentCache {
    /// Called even when the provider no longer lists the vault's folder.
    pub(crate) async fn require_unfiled(
        connection: &S3Connection,
        store: &StoreId,
    ) -> Result<(), NookError> {
        let key = S3HeadNamespace::vault_cache_key(connection, store);
        if RemovalSnapshot::snapshot(&key).await?.0.is_empty() {
            Ok(())
        } else {
            Err(NookError::S3Request {
                request: S3Request::HeadRead,
                failure: S3RequestFailure::ManifestRollback,
            })
        }
    }

    /// Discovery can reject a rollback before event admission. Only admitted
    /// histories advance the floor, and they repeat the comparison atomically.
    pub(super) async fn check<'a>(
        store: &S3EventStore<'_>,
        tips: impl Iterator<Item = &'a S3Segment>,
        lineage: impl Iterator<Item = &'a S3Segment>,
    ) -> Result<(), NookError> {
        let prior = RemovalSnapshot::snapshot(&S3HeadNamespace::from(store).cache_key()).await?;
        let current = tips
            .map(S3Segment::cache_key)
            .map(Sha256Hex::try_from)
            .collect::<Result<BTreeSet<_>, _>>()?;
        prior.validate(&current, lineage)
    }

    /// Every previous publisher tip must be present in this freshly established
    /// ancestry. A stale tab cannot overwrite a newer floor: check and update
    /// run in the same `IndexedDB` transaction, with no network work inside.
    pub(super) async fn pin<'a>(
        store: &S3EventStore<'_>,
        tips: impl Iterator<Item = &'a S3Segment>,
        lineage: impl Iterator<Item = &'a S3Segment>,
    ) -> Result<(), NookError> {
        let scope = S3HeadNamespace::from(store).cache_key();
        let current = tips
            .map(S3Segment::cache_key)
            .map(Sha256Hex::try_from)
            .collect::<Result<BTreeSet<_>, _>>()?;
        let db = Receipts::open(TransactionMode::ReadWrite).await?;
        if current.len() > MAX_PUBLISHERS as usize {
            return Err(NookError::S3Request {
                request: S3Request::HeadRead,
                failure: S3RequestFailure::ManifestRollback,
            });
        }
        let prior = RemovalSnapshot::read(&db, &scope).await?;
        if prior.0 == current {
            return db.finish().await;
        }
        prior.validate(&current, lineage)?;
        let pins = serde_wasm_bindgen::to_value(&current)
            .map_err(|error| StoreOperation::S3.failed(error))?;
        db.rows
            .put(&pins, Some(&RemovalSnapshot::key(&scope)))
            .await
            .map_err(|error| StoreOperation::S3.failed(error))?;
        db.finish().await
    }

    pub(super) async fn before_removal(
        store: &S3EventStore<'_>,
    ) -> Result<RemovalSnapshot, NookError> {
        RemovalSnapshot::snapshot(&S3HeadNamespace::from(store).cache_key()).await
    }

    /// Only a completed administrative deletion can remove a floor. Keep
    /// evidence advanced by a concurrent tab during that deletion.
    pub(super) async fn retire(
        store: &S3EventStore<'_>,
        snapshot: RemovalSnapshot,
    ) -> Result<(), NookError> {
        let scope = S3HeadNamespace::from(store).cache_key();
        let db = Receipts::open(TransactionMode::ReadWrite).await?;
        if RemovalSnapshot::read(&db, &scope).await? != snapshot {
            return Err(NookError::S3Request {
                request: S3Request::HeadRead,
                failure: S3RequestFailure::ManifestRollback,
            });
        }
        db.rows
            .delete(RemovalSnapshot::key(&scope).into())
            .await
            .map_err(|error| StoreOperation::S3.failed(error))?;
        db.finish().await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::storage::s3::S3Storage;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{
        AppId, EventId, KeyringId, PlacedNamespace, S3ManifestPage, S3ManifestPages, S3Response,
        S3SegmentWrite,
    };
    use reqwest::StatusCode;
    use std::error::Error;
    use std::{iter, str};
    use wasm_bindgen_test::wasm_bindgen_test;

    struct Fixture {
        connection: S3Connection,
        store_id: StoreId,
        placed: PlacedNamespace,
        event: EventId,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            let store_id = StoreId::generate()?;
            Ok(Self {
                connection: WasmFixture::s3_connection()?,
                placed: PlacedNamespace::vault(
                    KeyringId::parse("idn_abcdefghijk")?,
                    store_id.clone(),
                ),
                store_id,
                event: EventId::parse("sha256u:ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0")?,
            })
        }
    }

    impl<'a> From<&'a Fixture> for S3EventStore<'a> {
        fn from(fixture: &'a Fixture) -> Self {
            Self {
                storage: S3Storage {
                    connection: &fixture.connection,
                },
                placed: &fixture.placed,
            }
        }
    }
    impl Fixture {
        fn first(&self, device: &str) -> anyhow::Result<S3SegmentWrite> {
            let namespace = S3HeadNamespace::from(&S3EventStore::from(self));
            let answer = S3Response {
                status: StatusCode::OK,
                body: "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>"
                    .into(),
            };
            let S3ManifestPage::Complete(inventory) =
                S3ManifestPages::from(namespace).accept(answer)?
            else {
                anyhow::bail!("empty manifest page was not complete")
            };
            let publisher = namespace.publisher(&inventory, &AppId::parse(device)?)?;
            Ok(publisher.first(&self.event)?)
        }

        async fn tamper(key: &JsString, value: &Uint8Array) -> Result<(), NookError> {
            let db = Receipts::open(TransactionMode::ReadWrite).await?;
            db.rows
                .put(value, Some(key))
                .await
                .map_err(|error| StoreOperation::S3.failed(error))?;
            db.finish().await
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
    async fn restart_revalidates_cached_segments_and_evicts_only_corrupt_bytes()
    -> anyhow::Result<()> {
        let f = Fixture::new()?;
        let write = f.first("0123456789abcdef")?;
        let request = write.create(S3EventStore::from(&f).storage.signer())?;
        let segment = S3Segment::from(write);
        let remote = FetchRoute::ok("GET", "/segments/", str::from_utf8(request.body())?);
        let stub = FetchStub::install(vec![remote])?;
        for _ in 0..2 {
            let entry = SegmentCache::read(&S3EventStore::from(&f), &segment).await?;
            assert_eq!(entry.event, f.event);
        }
        assert_eq!(stub.calls().len(), 1);
        SegmentCache::pin(&S3EventStore::from(&f), iter::once(&segment), iter::empty()).await?;
        let another = f
            .first("123456789abcdef0")?
            .create(S3EventStore::from(&f).storage.signer())?
            .into_body();
        for value in [
            Uint8Array::new_with_length(65_536),
            Uint8Array::from(another.as_ref()),
        ] {
            Fixture::tamper(&SegmentCache::key(&segment), &value).await?;
            let Err(error) = SegmentCache::read(&S3EventStore::from(&f), &segment).await else {
                anyhow::bail!("corrupt S3 cache entry was admitted")
            };
            assert_eq!(
                nook_core::NookFailure::from(&error),
                nook_core::NookFailure::LocalStore(nook_core::LocalStoreFailure::Transaction)
            );

            assert!(
                error
                    .source()
                    .and_then(Error::source)
                    .and_then(Error::source)
                    .is_some_and(|cause| cause.is::<S3RequestFailure>())
            );
            assert!(matches!(
                SegmentCache::load(&segment).await?,
                Cached::Missing
            ));
            assert!(
                SegmentCache::require_unfiled(&f.connection, &f.store_id)
                    .await
                    .is_err()
            );
        }
        assert_eq!(stub.calls().len(), 1);
        SegmentCache::remember(&segment, &request).await?;
        assert!(matches!(
            SegmentCache::load(&segment).await?,
            Cached::Verified(_)
        ));
        NookDatabase::clear_vault_db().await?;
        assert!(matches!(
            SegmentCache::load(&segment).await?,
            Cached::Missing
        ));
        SegmentCache::require_unfiled(&f.connection, &f.store_id).await?;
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
    async fn another_tab_cannot_erase_newer_floors_or_hide_a_publisher() -> anyhow::Result<()> {
        let mut f = Fixture::new()?;
        let a = S3Segment::from(f.first("0123456789abcdef")?);
        let b = S3Segment::from(f.first("123456789abcdef0")?);
        SegmentCache::pin(&S3EventStore::from(&f), iter::once(&a), iter::empty()).await?;
        let stale = SegmentCache::before_removal(&S3EventStore::from(&f)).await?;
        SegmentCache::check(&S3EventStore::from(&f), [&a, &b].into_iter(), iter::empty()).await?;
        SegmentCache::check(&S3EventStore::from(&f), iter::once(&a), iter::empty()).await?;
        assert!(
            SegmentCache::check(&S3EventStore::from(&f), iter::once(&b), iter::empty())
                .await
                .is_err()
        );
        SegmentCache::pin(&S3EventStore::from(&f), [&a, &b].into_iter(), iter::empty()).await?;
        assert!(
            SegmentCache::retire(&S3EventStore::from(&f), stale)
                .await
                .is_err()
        );
        assert!(
            SegmentCache::pin(&S3EventStore::from(&f), iter::once(&a), iter::once(&a))
                .await
                .is_err()
        );
        assert!(
            SegmentCache::pin(&S3EventStore::from(&f), iter::empty(), iter::empty())
                .await
                .is_err()
        );
        let mut other = WasmFixture::s3_draft();
        other.key_prefix = "other".into();
        let other = S3Connection::try_from(other)?;
        SegmentCache::require_unfiled(&other, &f.store_id).await?;
        let orig = f.placed.clone();
        f.placed = PlacedNamespace::vault(KeyringId::parse("idn_zyxwvutsrqp")?, f.store_id.clone());
        let moved = S3Segment::from(f.first("0123456789abcdef")?);
        assert!(
            SegmentCache::pin(
                &S3EventStore::from(&f),
                iter::once(&moved),
                iter::once(&moved)
            )
            .await
            .is_err()
        );
        f.placed = orig;
        let current = SegmentCache::before_removal(&S3EventStore::from(&f)).await?;
        SegmentCache::retire(&S3EventStore::from(&f), current).await?;
        SegmentCache::require_unfiled(&f.connection, &f.store_id).await?;
        Ok(())
    }
}
