//! Whole-blob synchronization for in-memory stores. A decision owns exactly
//! the pair it inspected. Only push and adoption can write that pair.
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use std::{collections::BTreeMap, num::ParseIntError};
use thiserror::Error;

use crate::vault_sync::ProjectionMatch;
use crate::{
    CommonContentHash, LocalVaultBlob, ProviderId, RemoteVaultBlob, VaultSyncAction, VaultSyncBlob,
    VaultSyncComparison, VaultSyncError, VaultSyncSnapshot,
};

/// Opaque provider token. Only this in-memory provider generates `rev-N` tags.
#[derive(Debug, Clone, PartialEq, Eq, derive_more::From)]
pub struct RevisionTag(String);

impl From<&str> for RevisionTag {
    fn from(tag: &str) -> Self {
        Self(tag.to_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StoreRevision {
    #[default]
    Unversioned,
    Version(RevisionTag),
}

/// Only generation interprets the counter. Guards compare the original tokens.
#[derive(PartialEq, Eq)]
enum MemoryRevision<'a> {
    Unversioned,
    Foreign(&'a RevisionTag),
    MalformedLocal(ParseIntError),
    Local(LocalRevision),
}

impl<'a> From<&'a StoreRevision> for MemoryRevision<'a> {
    fn from(revision: &'a StoreRevision) -> Self {
        match revision {
            StoreRevision::Unversioned => Self::Unversioned,
            StoreRevision::Version(tag) => tag.inspect_memory_counter(),
        }
    }
}

impl RevisionTag {
    fn inspect_memory_counter(&self) -> MemoryRevision<'_> {
        let Self(token) = self;
        let Some(suffix) = token.strip_prefix("rev-") else {
            return MemoryRevision::Foreign(self);
        };
        match suffix.parse::<u64>() {
            Ok(current) => MemoryRevision::Local(current.into()),
            Err(cause) => MemoryRevision::MalformedLocal(cause),
        }
    }
}

#[derive(PartialEq, Eq, derive_more::From)]
struct LocalRevision(u64);

enum RevisionAdvance {
    Advanced(RevisionTag),
    AtMaximum(RevisionTag),
}

impl LocalRevision {
    fn advance(self) -> RevisionAdvance {
        let Self(current) = self;
        match current.checked_add(1) {
            Some(next) => RevisionAdvance::Advanced(RevisionTag::from(format!("rev-{next}"))),
            None => RevisionAdvance::AtMaximum(RevisionTag::from(format!("rev-{current}"))),
        }
    }
}

impl StoreRevision {
    /// Missing, foreign and malformed counters start at one. A valid maximum
    /// remains at the maximum, including when its original tag was noncanonical.
    #[must_use]
    pub fn next(&self) -> RevisionTag {
        match MemoryRevision::from(self) {
            MemoryRevision::Unversioned
            | MemoryRevision::Foreign(_)
            | MemoryRevision::MalformedLocal(_) => RevisionTag::from("rev-1"),
            MemoryRevision::Local(current) => match current.advance() {
                RevisionAdvance::Advanced(tag) | RevisionAdvance::AtMaximum(tag) => tag,
            },
        }
    }
}

/// A snapshot, without permission to perform a synchronization action.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemoryVaultStore {
    pub blob: VaultSyncSnapshot,
    pub revision: StoreRevision,
}

impl From<VaultSyncSnapshot> for MemoryVaultStore {
    fn from(blob: VaultSyncSnapshot) -> Self {
        Self {
            blob,
            revision: StoreRevision::Unversioned,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, derive_more::From)]
pub struct LocalVaultStore {
    pub store: MemoryVaultStore,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, derive_more::From)]
pub struct RemoteVaultStore {
    pub store: MemoryVaultStore,
}

/// Absence is a storage observation, never content to write.
///
/// ```compile_fail,E0308
/// use nook_core::{RevisionGuardedWrite, StoreRevision, VaultSyncSnapshot};
/// let _ = RevisionGuardedWrite {
///     content: VaultSyncSnapshot::Empty,
///     expected_revision: StoreRevision::Unversioned,
/// };
/// ```
pub struct RevisionGuardedWrite {
    pub content: VaultSyncBlob,
    pub expected_revision: StoreRevision,
}

/// A successful write always has a provider revision. An idempotent write
/// preserves the original snapshot, including an absent provider revision.
#[derive(Debug)]
pub enum GuardedVaultWrite {
    Written(WrittenVaultStore),
    AlreadyPresent(ExistingVaultStore),
}

#[derive(Debug)]
pub struct WrittenVaultStore {
    blob: VaultSyncBlob,
    revision: RevisionTag,
}

#[derive(Debug)]
pub struct ExistingVaultStore(RemoteVaultStore);

impl From<ExistingVaultStore> for RemoteVaultStore {
    fn from(ExistingVaultStore(store): ExistingVaultStore) -> Self {
        store
    }
}

impl From<WrittenVaultStore> for RemoteVaultStore {
    fn from(written: WrittenVaultStore) -> Self {
        Self {
            store: MemoryVaultStore {
                blob: written.blob.into(),
                revision: StoreRevision::Version(written.revision),
            },
        }
    }
}

#[derive(Debug, Error)]
#[error("{cause}")]
pub struct RejectedVaultWrite {
    pub store: RemoteVaultStore,
    #[source]
    pub cause: VaultSyncError,
}

enum WriteAdmission {
    AlreadyPresent,
    RevisionMatches,
}

impl RemoteVaultStore {
    fn admit(&self, proposal: &RevisionGuardedWrite) -> Result<WriteAdmission, VaultSyncError> {
        if let VaultSyncSnapshot::Stored(current) = &self.store.blob
            && let ProjectionMatch::Identical = proposal.content.compare(current)?
        {
            return Ok(WriteAdmission::AlreadyPresent);
        }
        match &self.store.revision {
            current if current == &proposal.expected_revision => {
                Ok(WriteAdmission::RevisionMatches)
            }
            StoreRevision::Version(_) | StoreRevision::Unversioned => {
                Err(VaultSyncError::RemoteChangedDuringWrite)
            }
        }
    }

    /// Check content first so a stale, idempotent retry preserves the original bytes.
    pub fn write_if_revision_matches_or_same_content(
        self,
        proposal: RevisionGuardedWrite,
    ) -> Result<GuardedVaultWrite, RejectedVaultWrite> {
        match self.admit(&proposal) {
            Ok(WriteAdmission::AlreadyPresent) => {
                Ok(GuardedVaultWrite::AlreadyPresent(ExistingVaultStore(self)))
            }
            Ok(WriteAdmission::RevisionMatches) => {
                Ok(GuardedVaultWrite::Written(self.replace(proposal.content)))
            }
            Err(cause) => Err(RejectedVaultWrite { store: self, cause }),
        }
    }

    fn replace(self, blob: VaultSyncBlob) -> WrittenVaultStore {
        WrittenVaultStore {
            blob,
            revision: self.store.revision.next(),
        }
    }
}

/// Unbound inputs. The two store roles cannot be swapped accidentally.
///
/// ```compile_fail,E0308
/// use nook_core::{LocalVaultStore, RemoteVaultStore, VaultSyncPair};
/// let swapped = VaultSyncPair { local: RemoteVaultStore::default(), remote: LocalVaultStore::default() };
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct VaultSyncPair {
    pub local: LocalVaultStore,
    pub remote: RemoteVaultStore,
}

#[derive(Debug, Error)]
#[error("{cause}")]
pub struct RejectedVaultSync {
    pub stores: VaultSyncPair,
    #[source]
    pub cause: VaultSyncError,
}

/// Equality returns the original pair. A conflict needs an explicit choice.
/// Neither branch exposes a commit operation.
///
/// ```compile_fail,E0599
/// use nook_core::PreparedVaultSync;
/// let invalid = |result: PreparedVaultSync| {
///     if let PreparedVaultSync::Unchanged(pair) = result { pair.commit(); }
/// };
/// ```
/// ```compile_fail,E0599
/// use nook_core::PreparedVaultSync;
/// let invalid = |result: PreparedVaultSync| {
///     if let PreparedVaultSync::Conflict(conflict) = result { conflict.commit(); }
/// };
/// ```
#[derive(Debug)]
pub enum PreparedVaultSync {
    Unchanged(VaultSync<Unchanged>),
    Conflict(VaultSync<SyncConflict>),
    PushLocal(VaultSync<PushLocal>),
    AdoptRemote(VaultSync<AdoptRemote>),
}

#[derive(Debug)]
pub struct Unchanged {
    pair: VaultSyncPair,
}

#[derive(Debug)]
pub struct SyncConflict {
    comparison: VaultSyncComparison,
}

#[derive(Debug)]
pub struct PushLocal {
    source: LocalVaultBlob,
    destination: RemoteVaultStore,
}

#[derive(Debug)]
pub struct AdoptRemote {
    source: RemoteVaultBlob,
    destination: LocalVaultStore,
}

/// A single-use transition bound to the inspected stores. Callers cannot
/// manufacture it, change its target, or apply the same transition twice.
///
/// ```compile_fail,E0451
/// use nook_core::{LocalVaultBlob, PushLocal, RemoteVaultStore, VaultSync};
/// let forge = |source: LocalVaultBlob, destination: RemoteVaultStore| VaultSync {
///     step: PushLocal { source, destination },
/// };
/// ```
/// ```compile_fail,E0382
/// use nook_core::{SyncConflict, VaultSync};
/// let choose_both = |conflict: VaultSync<SyncConflict>| {
///     let push = conflict.keep_local();
///     let adopt = conflict.keep_remote();
/// };
/// ```
/// ```compile_fail,E0382
/// use nook_core::{AdoptRemote, VaultSync};
/// let twice = |adopt: VaultSync<AdoptRemote>| {
///     let first = adopt.commit();
///     let second = adopt.commit();
/// };
/// ```
#[derive(Debug)]
pub struct VaultSync<Step> {
    step: Step,
}

impl From<LocalVaultBlob> for LocalVaultStore {
    fn from(source: LocalVaultBlob) -> Self {
        MemoryVaultStore {
            blob: source.content.into(),
            revision: source.revision,
        }
        .into()
    }
}

impl From<RemoteVaultBlob> for RemoteVaultStore {
    fn from(source: RemoteVaultBlob) -> Self {
        MemoryVaultStore {
            blob: source.content.into(),
            revision: source.revision,
        }
        .into()
    }
}

impl From<VaultSyncComparison> for VaultSyncPair {
    fn from(comparison: VaultSyncComparison) -> Self {
        Self {
            local: comparison.local.into(),
            remote: comparison.remote.into(),
        }
    }
}

impl VaultSyncPair {
    /// Establish populated sources before offering any writable step.
    pub fn prepare(
        self,
        common: CommonContentHash,
    ) -> Result<PreparedVaultSync, Box<RejectedVaultSync>> {
        let VaultSyncSnapshot::Stored(content) = self.local.store.blob else {
            return Ok(match self.remote.store.blob {
                VaultSyncSnapshot::Empty => PreparedVaultSync::Unchanged(VaultSync {
                    step: Unchanged { pair: self },
                }),
                VaultSyncSnapshot::Stored(content) => PreparedVaultSync::AdoptRemote(VaultSync {
                    step: AdoptRemote {
                        source: RemoteVaultBlob {
                            content,
                            revision: self.remote.store.revision,
                        },
                        destination: self.local,
                    },
                }),
            });
        };
        let local = LocalVaultBlob {
            content,
            revision: self.local.store.revision,
        };
        let VaultSyncSnapshot::Stored(content) = self.remote.store.blob else {
            return Ok(PreparedVaultSync::PushLocal(VaultSync {
                step: PushLocal {
                    source: local,
                    destination: self.remote,
                },
            }));
        };
        let remote = RemoteVaultBlob {
            content,
            revision: self.remote.store.revision,
        };
        VaultSyncComparison { local, remote }.prepare(common)
    }
}

impl VaultSyncComparison {
    fn prepare(
        self,
        common: CommonContentHash,
    ) -> Result<PreparedVaultSync, Box<RejectedVaultSync>> {
        match self.decide(common) {
            Ok(VaultSyncAction::Unchanged) => Ok(PreparedVaultSync::Unchanged(VaultSync {
                step: Unchanged { pair: self.into() },
            })),
            Ok(VaultSyncAction::Conflict) => Ok(PreparedVaultSync::Conflict(VaultSync {
                step: SyncConflict { comparison: self },
            })),
            Ok(VaultSyncAction::PushLocal) => Ok(PreparedVaultSync::PushLocal(self.prepare_push())),
            Ok(VaultSyncAction::AdoptRemote) => {
                Ok(PreparedVaultSync::AdoptRemote(self.prepare_adoption()))
            }
            Err(cause) => Err(Box::new(RejectedVaultSync {
                stores: self.into(),
                cause,
            })),
        }
    }

    fn prepare_push(self) -> VaultSync<PushLocal> {
        VaultSync {
            step: PushLocal {
                source: self.local,
                destination: self.remote.into(),
            },
        }
    }

    fn prepare_adoption(self) -> VaultSync<AdoptRemote> {
        VaultSync {
            step: AdoptRemote {
                source: self.remote,
                destination: self.local.into(),
            },
        }
    }
}

impl VaultSync<Unchanged> {
    /// Release both stores without changing either.
    #[must_use]
    pub fn cancel(self) -> VaultSyncPair {
        self.step.pair
    }
}

impl VaultSync<SyncConflict> {
    /// Leave the conflict unresolved and release both stores.
    #[must_use]
    pub fn cancel(self) -> VaultSyncPair {
        self.step.comparison.into()
    }

    #[must_use]
    pub fn keep_local(self) -> VaultSync<PushLocal> {
        self.step.comparison.prepare_push()
    }

    #[must_use]
    pub fn keep_remote(self) -> VaultSync<AdoptRemote> {
        self.step.comparison.prepare_adoption()
    }
}

impl VaultSync<PushLocal> {
    /// Release both stores without writing to the remote.
    #[must_use]
    pub fn cancel(self) -> VaultSyncPair {
        VaultSyncPair {
            local: self.step.source.into(),
            remote: self.step.destination,
        }
    }

    /// Copy the local bytes and advance only the remote provider revision.
    #[must_use]
    pub fn commit(self) -> VaultSyncPair {
        let PushLocal {
            source,
            destination,
        } = self.step;
        let written = destination.replace(source.content.clone());
        VaultSyncPair {
            local: source.into(),
            remote: written.into(),
        }
    }
}

impl VaultSync<AdoptRemote> {
    /// Release both stores without replacing the local copy.
    #[must_use]
    pub fn cancel(self) -> VaultSyncPair {
        VaultSyncPair {
            local: self.step.destination,
            remote: self.step.source.into(),
        }
    }

    /// Adopt the remote bytes and their exact provider revision together.
    #[must_use]
    pub fn commit(self) -> VaultSyncPair {
        let remote = RemoteVaultStore::from(self.step.source);
        VaultSyncPair {
            local: remote.store.clone().into(),
            remote,
        }
    }
}

/// Provider order is also the order in which successful effects become visible.
#[derive(Debug)]
pub struct VaultSyncFanOut {
    pub local: LocalVaultStore,
    pub remotes: BTreeMap<ProviderId, RemoteVaultStore>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ProviderSyncAction {
    pub provider_id: ProviderId,
    pub action: VaultSyncAction,
}

#[derive(Debug)]
pub struct CompletedVaultFanOut {
    pub stores: VaultSyncFanOut,
    pub actions: Vec<ProviderSyncAction>,
}

#[derive(Debug, Error)]
#[error("{cause}")]
pub struct RejectedVaultFanOut {
    pub stores: VaultSyncFanOut,
    #[source]
    pub cause: VaultSyncError,
}

impl From<&PreparedVaultSync> for VaultSyncAction {
    fn from(prepared: &PreparedVaultSync) -> Self {
        match prepared {
            PreparedVaultSync::Unchanged(_) => Self::Unchanged,
            PreparedVaultSync::Conflict(_) => Self::Conflict,
            PreparedVaultSync::PushLocal(_) => Self::PushLocal,
            PreparedVaultSync::AdoptRemote(_) => Self::AdoptRemote,
        }
    }
}

impl VaultSyncFanOut {
    /// Visit providers in key order. Stop on the first error, retaining earlier
    /// effects, the rejected pair, and every provider yet to be visited.
    pub fn run(self) -> Result<CompletedVaultFanOut, Box<RejectedVaultFanOut>> {
        let Self {
            mut local,
            mut remotes,
        } = self;
        let mut completed = BTreeMap::new();
        let mut actions = Vec::with_capacity(remotes.len());
        while let Some((provider_id, remote)) = remotes.pop_first() {
            let pair = VaultSyncPair { local, remote };
            let prepared = match pair.prepare(CommonContentHash::Unknown) {
                Ok(prepared) => prepared,
                Err(rejected) => {
                    let RejectedVaultSync { stores, cause } = *rejected;
                    completed.insert(provider_id, stores.remote);
                    completed.append(&mut remotes);
                    return Err(Box::new(RejectedVaultFanOut {
                        stores: Self {
                            local: stores.local,
                            remotes: completed,
                        },
                        cause,
                    }));
                }
            };
            let action = VaultSyncAction::from(&prepared);
            let next = match prepared {
                PreparedVaultSync::Unchanged(unchanged) => unchanged.cancel(),
                PreparedVaultSync::Conflict(conflict) => conflict.cancel(),
                PreparedVaultSync::PushLocal(push) => push.commit(),
                PreparedVaultSync::AdoptRemote(adopt) => adopt.commit(),
            };
            local = next.local;
            completed.insert(provider_id.clone(), next.remote);
            actions.push(ProviderSyncAction {
                provider_id,
                action,
            });
        }
        Ok(CompletedVaultFanOut {
            stores: Self {
                local,
                remotes: completed,
            },
            actions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{StoreId, test_support::SampleVault};
    use std::num::IntErrorKind;

    #[test]
    fn cancellation_preserves_bytes_and_revisions_in_both_directions() -> anyhow::Result<()> {
        let older = MemoryVaultStore {
            blob: SampleVault::Remote.snapshot(1.into())?,
            revision: StoreRevision::Version("rev-2".into()),
        };
        let newer = MemoryVaultStore {
            blob: SampleVault::Local.snapshot(3.into())?,
            revision: StoreRevision::Version("rev-8".into()),
        };
        let push = VaultSyncPair {
            local: newer.clone().into(),
            remote: older.clone().into(),
        };
        let adopt = VaultSyncPair {
            local: older.clone().into(),
            remote: newer.clone().into(),
        };
        let PreparedVaultSync::PushLocal(push) = push.prepare(CommonContentHash::Unknown)? else {
            anyhow::bail!("local should be newer");
        };
        let PreparedVaultSync::AdoptRemote(adopt) = adopt.prepare(CommonContentHash::Unknown)?
        else {
            anyhow::bail!("remote should be newer");
        };
        let pushed = push.cancel();
        let adopted = adopt.cancel();
        assert_eq!(pushed.local.store, newer);
        assert_eq!(pushed.remote.store, older);
        assert_eq!(adopted.local.store, older);
        assert_eq!(adopted.remote.store, newer);
        Ok(())
    }

    #[test]
    fn divergence_from_common_ancestor_blocks_a_scalar_winner() -> anyhow::Result<()> {
        let base = SampleVault::Local.snapshot(2.into())?;
        let local = MemoryVaultStore {
            blob: SampleVault::Local.snapshot(4.into())?,
            revision: StoreRevision::Version("rev-3".into()),
        };
        let remote = MemoryVaultStore {
            blob: SampleVault::Remote.snapshot(3.into())?,
            revision: StoreRevision::Version("rev-5".into()),
        };
        for common in [
            CommonContentHash::from(base.content_hash()),
            CommonContentHash::from("  invalid  "),
        ] {
            let pair = VaultSyncPair {
                local: local.clone().into(),
                remote: remote.clone().into(),
            };
            let PreparedVaultSync::Conflict(conflict) = pair.prepare(common)? else {
                anyhow::bail!("neither branch matches the checkpoint");
            };
            let original = conflict.cancel();
            assert_eq!(original.local.store, local);
            assert_eq!(original.remote.store, remote);
        }
        Ok(())
    }

    #[test]
    fn mismatched_identities_reject_before_ancestry_and_return_both_stores() -> anyhow::Result<()> {
        let local = MemoryVaultStore {
            blob: SampleVault::Local.snapshot(3.into())?,
            revision: StoreRevision::Version("rev-1".into()),
        };
        let remote = MemoryVaultStore {
            blob: SampleVault::OtherStore.snapshot(4.into())?,
            revision: StoreRevision::Version("rev-2".into()),
        };
        let common = CommonContentHash::from(local.blob.content_hash());
        let pair = VaultSyncPair {
            local: local.clone().into(),
            remote: remote.clone().into(),
        };
        let Err(rejected) = pair.prepare(common) else {
            anyhow::bail!("different identities must reject");
        };
        let VaultSyncError::StoreIdMismatch {
            local_store,
            remote_store,
        } = rejected.cause
        else {
            anyhow::bail!("wrong rejection kind");
        };
        assert_eq!(local_store, StoreId::parse("store_AAAAAAAAAAA")?);
        assert_eq!(remote_store, StoreId::parse("store_BBBBBBBBBBB")?);
        assert_eq!(rejected.stores.local.store, local);
        assert_eq!(rejected.stores.remote.store, remote);
        Ok(())
    }

    #[test]
    fn revision_advancement_starts_at_one_and_saturates() -> anyhow::Result<()> {
        let max = RevisionTag::from("rev-18446744073709551615");
        assert_eq!(StoreRevision::Version(max.clone()).next(), max);
        let padded = StoreRevision::Version("rev-018446744073709551615".into());
        let MemoryRevision::Local(current) = MemoryRevision::from(&padded) else {
            anyhow::bail!("leading zeroes still identify a local counter");
        };
        let RevisionAdvance::AtMaximum(saturated) = current.advance() else {
            anyhow::bail!("the maximum must saturate");
        };
        assert_eq!(saturated, max);
        assert_eq!(padded.next(), max);
        assert!(matches!(
            MemoryRevision::from(&StoreRevision::Unversioned),
            MemoryRevision::Unversioned
        ));
        assert_eq!(
            StoreRevision::Unversioned.next(),
            RevisionTag::from("rev-1")
        );
        Ok(())
    }

    #[test]
    fn foreign_and_malformed_revisions_restart_for_distinct_reasons() -> anyhow::Result<()> {
        let foreign = StoreRevision::Version("provider-token".into());
        let MemoryRevision::Foreign(tag) = MemoryRevision::from(&foreign) else {
            anyhow::bail!("a different provider owns this tag");
        };
        assert_eq!(tag, &RevisionTag::from("provider-token"));
        assert_eq!(foreign.next(), RevisionTag::from("rev-1"));

        let empty = StoreRevision::Version("rev-".into());
        let MemoryRevision::MalformedLocal(cause) = MemoryRevision::from(&empty) else {
            anyhow::bail!("a missing counter is a malformed local token");
        };
        assert_eq!(cause.kind(), &IntErrorKind::Empty);
        assert_eq!(empty.next(), RevisionTag::from("rev-1"));

        let malformed = StoreRevision::Version("rev-not-numeric".into());
        let MemoryRevision::MalformedLocal(cause) = MemoryRevision::from(&malformed) else {
            anyhow::bail!("an invalid suffix must retain its parsing error");
        };
        assert_eq!(cause.kind(), &IntErrorKind::InvalidDigit);
        assert_eq!(malformed.next(), RevisionTag::from("rev-1"));

        let overflow = StoreRevision::Version("rev-18446744073709551616".into());
        let MemoryRevision::MalformedLocal(cause) = MemoryRevision::from(&overflow) else {
            anyhow::bail!("an overflowing suffix is not a valid maximum revision");
        };
        assert_eq!(cause.kind(), &IntErrorKind::PosOverflow);
        assert_eq!(overflow.next(), RevisionTag::from("rev-1"));
        Ok(())
    }

    #[test]
    fn revision_guard_compares_opaque_tokens_before_advancing_the_counter() -> anyhow::Result<()> {
        let VaultSyncSnapshot::Stored(content) = SampleVault::Local.snapshot(1.into())? else {
            anyhow::bail!("expected a populated projection");
        };
        let remote = RemoteVaultStore::from(MemoryVaultStore {
            blob: VaultSyncSnapshot::Empty,
            revision: StoreRevision::Version("rev-01".into()),
        });
        let stale = RevisionGuardedWrite {
            content: content.clone(),
            expected_revision: StoreRevision::Version("rev-1".into()),
        };
        let Err(rejected) = remote.write_if_revision_matches_or_same_content(stale) else {
            anyhow::bail!("equivalent counters are not interchangeable tokens");
        };
        assert!(matches!(
            rejected.cause,
            VaultSyncError::RemoteChangedDuringWrite
        ));
        let current = RevisionGuardedWrite {
            content,
            expected_revision: StoreRevision::Version("rev-01".into()),
        };
        let GuardedVaultWrite::Written(written) = rejected
            .store
            .write_if_revision_matches_or_same_content(current)?
        else {
            anyhow::bail!("the exact token must admit a write");
        };
        assert_eq!(written.revision, RevisionTag::from("rev-2"));
        Ok(())
    }
}
