//! Whole-blob synchronization for in-memory stores. A decision owns exactly
//! the pair it inspected. Only push and adoption can write that pair.
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use std::collections::BTreeMap;
use thiserror::Error;

use crate::{
    CommonContentHash, LocalVaultBlob, ProviderId, RemoteVaultBlob, TrimmedVaultBlob,
    VaultSyncAction, VaultSyncBlob, VaultSyncComparison, VaultSyncError,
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

impl StoreRevision {
    /// An unversioned store or a foreign tag starts the in-memory sequence.
    #[must_use]
    pub fn next(&self) -> RevisionTag {
        let current = match self {
            Self::Unversioned => 0,
            Self::Version(RevisionTag(tag)) => tag
                .strip_prefix("rev-")
                .and_then(|number| number.parse::<u64>().ok())
                .unwrap_or(0),
        };
        let next = current.saturating_add(1);
        RevisionTag(format!("rev-{next}"))
    }
}

/// A snapshot, without permission to perform a synchronization action.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemoryVaultStore {
    pub blob: VaultSyncBlob,
    pub revision: StoreRevision,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, derive_more::From)]
pub struct LocalVaultStore {
    pub store: MemoryVaultStore,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, derive_more::From)]
pub struct RemoteVaultStore {
    pub store: MemoryVaultStore,
}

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
                blob: written.blob,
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
    Stale,
}

impl RemoteVaultStore {
    fn admit(&self, proposal: &RevisionGuardedWrite) -> WriteAdmission {
        match TrimmedVaultBlob::from(&self.store.blob) {
            current if current == TrimmedVaultBlob::from(&proposal.content) => {
                WriteAdmission::AlreadyPresent
            }
            _ if self.store.revision == proposal.expected_revision => {
                WriteAdmission::RevisionMatches
            }
            _ => WriteAdmission::Stale,
        }
    }

    /// Check content first so a stale, idempotent retry preserves the original bytes.
    pub fn write_if_revision_matches_or_same_content(
        self,
        proposal: RevisionGuardedWrite,
    ) -> Result<GuardedVaultWrite, RejectedVaultWrite> {
        match self.admit(&proposal) {
            WriteAdmission::AlreadyPresent => {
                Ok(GuardedVaultWrite::AlreadyPresent(ExistingVaultStore(self)))
            }
            WriteAdmission::RevisionMatches => {
                Ok(GuardedVaultWrite::Written(self.replace(proposal.content)))
            }
            WriteAdmission::Stale => Err(RejectedVaultWrite {
                store: self,
                cause: VaultSyncError::RemoteChangedDuringWrite,
            }),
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
    pair: VaultSyncPair,
}

#[derive(Debug)]
pub struct PushLocal {
    source: LocalVaultStore,
    destination: RemoteVaultStore,
}

#[derive(Debug)]
pub struct AdoptRemote {
    source: RemoteVaultStore,
    destination: LocalVaultStore,
}

/// A single-use transition bound to the inspected stores. Callers cannot
/// manufacture it, change its target, or apply the same transition twice.
///
/// ```compile_fail,E0451
/// use nook_core::{PushLocal, VaultSync, VaultSyncPair};
/// let forge = |pair: VaultSyncPair| VaultSync {
///     step: PushLocal { source: pair.local, destination: pair.remote },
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

impl<'a> From<&'a VaultSyncPair> for VaultSyncComparison<'a> {
    fn from(pair: &'a VaultSyncPair) -> Self {
        Self {
            local: LocalVaultBlob(TrimmedVaultBlob::from(&pair.local.store.blob)),
            remote: RemoteVaultBlob(TrimmedVaultBlob::from(&pair.remote.store.blob)),
        }
    }
}

impl VaultSyncPair {
    /// Preserve both stores when either document or the relationship is invalid.
    pub fn prepare(
        self,
        common: CommonContentHash,
    ) -> Result<PreparedVaultSync, Box<RejectedVaultSync>> {
        match VaultSyncComparison::from(&self).decide(common) {
            Ok(VaultSyncAction::Unchanged) => Ok(PreparedVaultSync::Unchanged(VaultSync {
                step: Unchanged { pair: self },
            })),
            Ok(VaultSyncAction::Conflict) => Ok(PreparedVaultSync::Conflict(VaultSync {
                step: SyncConflict { pair: self },
            })),
            Ok(VaultSyncAction::PushLocal) => Ok(PreparedVaultSync::PushLocal(self.prepare_push())),
            Ok(VaultSyncAction::AdoptRemote) => {
                Ok(PreparedVaultSync::AdoptRemote(self.prepare_adoption()))
            }
            Err(cause) => Err(Box::new(RejectedVaultSync {
                stores: self,
                cause,
            })),
        }
    }

    fn prepare_push(self) -> VaultSync<PushLocal> {
        VaultSync {
            step: PushLocal {
                source: self.local,
                destination: self.remote,
            },
        }
    }

    fn prepare_adoption(self) -> VaultSync<AdoptRemote> {
        VaultSync {
            step: AdoptRemote {
                source: self.remote,
                destination: self.local,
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
        self.step.pair
    }

    #[must_use]
    pub fn keep_local(self) -> VaultSync<PushLocal> {
        self.step.pair.prepare_push()
    }

    #[must_use]
    pub fn keep_remote(self) -> VaultSync<AdoptRemote> {
        self.step.pair.prepare_adoption()
    }
}

impl VaultSync<PushLocal> {
    /// Release both stores without writing to the remote.
    #[must_use]
    pub fn cancel(self) -> VaultSyncPair {
        VaultSyncPair {
            local: self.step.source,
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
        let written = destination.replace(source.store.blob.clone());
        VaultSyncPair {
            local: source,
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
            remote: self.step.source,
        }
    }

    /// Adopt the remote bytes and their exact provider revision together.
    #[must_use]
    pub fn commit(self) -> VaultSyncPair {
        let remote = self.step.source;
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
    use crate::{StoreId, test_support};

    #[test]
    fn cancellation_preserves_bytes_and_revisions_in_both_directions() -> anyhow::Result<()> {
        let older = MemoryVaultStore {
            blob: test_support::sample_vault_yaml(1, "store_AAAAAAAAAAA", "older")?.into(),
            revision: StoreRevision::Version("rev-2".into()),
        };
        let newer = MemoryVaultStore {
            blob: test_support::sample_vault_yaml(3, "store_AAAAAAAAAAA", "newer")?.into(),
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
        let base = VaultSyncBlob::from(test_support::sample_vault_yaml(
            2,
            "store_AAAAAAAAAAA",
            "base",
        )?);
        let local = MemoryVaultStore {
            blob: test_support::sample_vault_yaml(4, "store_AAAAAAAAAAA", "local")?.into(),
            revision: StoreRevision::Version("rev-3".into()),
        };
        let remote = MemoryVaultStore {
            blob: test_support::sample_vault_yaml(3, "store_AAAAAAAAAAA", "remote")?.into(),
            revision: StoreRevision::Version("rev-5".into()),
        };
        for common in [
            CommonContentHash::from(TrimmedVaultBlob::from(&base).content_hash()),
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
            blob: test_support::sample_vault_yaml(3, "store_AAAAAAAAAAA", "local")?.into(),
            revision: StoreRevision::Version("rev-1".into()),
        };
        let remote = MemoryVaultStore {
            blob: test_support::sample_vault_yaml(4, "store_BBBBBBBBBBB", "remote")?.into(),
            revision: StoreRevision::Version("rev-2".into()),
        };
        let common = CommonContentHash::from(TrimmedVaultBlob::from(&local.blob).content_hash());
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
    fn revision_advancement_starts_at_one_and_saturates() {
        let max = RevisionTag::from("rev-18446744073709551615");
        assert_eq!(StoreRevision::Version(max.clone()).next(), max);
        assert_eq!(
            StoreRevision::Unversioned.next(),
            RevisionTag::from("rev-1")
        );
    }
}
