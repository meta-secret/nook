//! Public whole-blob synchronization workflows with in-memory provider snapshots.

use std::collections::BTreeMap;

use nook_core::{
    CommonContentHash, GuardedVaultWrite, MemoryVaultStore, PreparedVaultSync, ProviderId,
    ProviderSyncAction, RemoteVaultStore, RevisionGuardedWrite, RevisionTag, StoreRevision,
    VaultNameRef, VaultRecordSet, VaultStoreIdentityRef, VaultSyncAction, VaultSyncBlob,
    VaultSyncError, VaultSyncFanOut, VaultSyncPair, VaultSyncSnapshot, VaultVersion,
    VaultVersionWrite,
};

/// Independent label edits at two providers, and a different logical vault.
#[derive(Clone, Copy)]
enum Device {
    Alpha,
    Beta,
    Unrelated,
}

impl Device {
    fn projection(self, version: VaultVersion) -> anyhow::Result<VaultSyncBlob> {
        let name = match self {
            Self::Alpha => VaultNameRef::Named("Alpha"),
            Self::Beta | Self::Unrelated => VaultNameRef::Named("Beta"),
        };
        let store = match self {
            Self::Alpha | Self::Beta => VaultStoreIdentityRef::Assigned("store_AAAAAAAAAAA"),
            Self::Unrelated => VaultStoreIdentityRef::Assigned("store_BBBBBBBBBBB"),
        };
        let yaml = VaultRecordSet::serialize_yaml_with_name(
            &[],
            store,
            name,
            VaultVersionWrite::Version(version),
        )?;
        Ok(VaultSyncBlob::try_from(yaml)?)
    }

    fn snapshot(self, version: VaultVersion) -> anyhow::Result<MemoryVaultStore> {
        let revision = match self {
            Self::Alpha => RevisionTag::from("rev-2"),
            Self::Beta => RevisionTag::from("rev-9"),
            Self::Unrelated => RevisionTag::from("rev-8"),
        };
        Ok(MemoryVaultStore {
            blob: self.projection(version)?.into(),
            revision: StoreRevision::Version(revision),
        })
    }

    fn divergent_pair() -> anyhow::Result<VaultSyncPair> {
        Ok(VaultSyncPair {
            local: Self::Alpha.snapshot(2.into())?.into(),
            remote: Self::Beta.snapshot(2.into())?.into(),
        })
    }
}

#[test]
fn local_save_pushes_to_stale_and_empty_providers_in_order() -> anyhow::Result<()> {
    let local = Device::Alpha.snapshot(3.into())?;
    let stale = Device::Beta.snapshot(1.into())?;
    let empty = MemoryVaultStore {
        revision: StoreRevision::Version("rev-0".into()),
        ..MemoryVaultStore::default()
    };
    let alpha = ProviderId::from("provider-alpha");
    let beta = ProviderId::from("provider-beta");
    let completed = VaultSyncFanOut {
        local: local.clone().into(),
        remotes: BTreeMap::from([(beta.clone(), empty.into()), (alpha.clone(), stale.into())]),
    }
    .run()?;
    assert_eq!(
        completed.actions,
        [
            ProviderSyncAction {
                provider_id: alpha.clone(),
                action: VaultSyncAction::PushLocal
            },
            ProviderSyncAction {
                provider_id: beta.clone(),
                action: VaultSyncAction::PushLocal
            },
        ]
    );
    assert_eq!(completed.stores.local.store, local);
    let mut remotes = completed.stores.remotes;
    let alpha = remotes
        .remove(&alpha)
        .ok_or_else(|| anyhow::anyhow!("missing alpha"))?;
    let beta = remotes
        .remove(&beta)
        .ok_or_else(|| anyhow::anyhow!("missing beta"))?;
    assert_eq!(alpha.store.blob, local.blob);
    assert_eq!(beta.store.blob, local.blob);
    assert_eq!(
        alpha.store.revision,
        StoreRevision::Version("rev-10".into())
    );
    assert_eq!(beta.store.revision, StoreRevision::Version("rev-1".into()));
    assert_eq!(alpha.store.blob, Device::Alpha.projection(3.into())?.into());
    Ok(())
}

#[test]
fn adopting_a_newer_remote_copies_its_revision_and_converges() -> anyhow::Result<()> {
    let remote = Device::Beta.snapshot(4.into())?;
    let pair = VaultSyncPair {
        local: Device::Alpha.snapshot(1.into())?.into(),
        remote: remote.clone().into(),
    };
    let PreparedVaultSync::AdoptRemote(adopt) = pair.prepare(CommonContentHash::Unknown)? else {
        anyhow::bail!("expected adoption");
    };
    let next = adopt.commit();
    assert_eq!(next.local.store, remote);
    let VaultSyncSnapshot::Stored(adopted) = &next.local.store.blob else {
        anyhow::bail!("expected a stored projection");
    };
    assert_eq!(VaultVersion::from(adopted), VaultVersion::from(4));
    let PreparedVaultSync::Unchanged(unchanged) = next.prepare(CommonContentHash::Unknown)? else {
        anyhow::bail!("the copies should now match");
    };
    let original = unchanged.cancel();
    assert_eq!(original.local.store, remote);
    assert_eq!(original.remote.store, remote);
    Ok(())
}

#[test]
fn same_version_divergence_surfaces_conflict_without_mutating_stores() -> anyhow::Result<()> {
    let pair = Device::divergent_pair()?;
    let PreparedVaultSync::Conflict(conflict) = pair.prepare(CommonContentHash::Unknown)? else {
        anyhow::bail!("a tie between distinct edits must conflict");
    };
    assert_eq!(conflict.cancel(), Device::divergent_pair()?);
    Ok(())
}

#[test]
fn keeping_local_advances_the_conflicting_remote_then_fans_out() -> anyhow::Result<()> {
    let pair = Device::divergent_pair()?;
    let local = pair.local.clone();
    let PreparedVaultSync::Conflict(conflict) = pair.prepare(CommonContentHash::Unknown)? else {
        anyhow::bail!("expected conflict");
    };
    let resolved = conflict.keep_local().commit();
    assert_eq!(resolved.local, local);
    assert_eq!(resolved.remote.store.blob, local.store.blob);
    assert_eq!(
        resolved.remote.store.revision,
        StoreRevision::Version("rev-10".into())
    );

    let other = ProviderId::from("other");
    let completed = VaultSyncFanOut {
        local: resolved.local,
        remotes: BTreeMap::from([(other.clone(), Device::Beta.snapshot(1.into())?.into())]),
    }
    .run()?;
    assert_eq!(
        completed.actions,
        [ProviderSyncAction {
            provider_id: other.clone(),
            action: VaultSyncAction::PushLocal
        }]
    );
    assert_eq!(completed.stores.remotes.get(&other), Some(&resolved.remote));
    Ok(())
}

#[test]
fn keeping_remote_adopts_the_conflicting_blob_and_revision() -> anyhow::Result<()> {
    let pair = Device::divergent_pair()?;
    let remote = pair.remote.clone();
    let PreparedVaultSync::Conflict(conflict) = pair.prepare(CommonContentHash::Unknown)? else {
        anyhow::bail!("expected conflict");
    };
    let resolved = conflict.keep_remote().commit();
    assert_eq!(resolved.local.store, remote.store);
    assert_eq!(resolved.remote, remote);
    Ok(())
}

#[test]
fn matching_revision_writes_the_proposed_bytes_and_advances_once() -> anyhow::Result<()> {
    let remote = RemoteVaultStore::from(Device::Beta.snapshot(2.into())?);
    let proposed = Device::Alpha.projection(3.into())?;
    let request = RevisionGuardedWrite {
        content: proposed.clone(),
        expected_revision: remote.store.revision.clone(),
    };
    let GuardedVaultWrite::Written(written) =
        remote.write_if_revision_matches_or_same_content(request)?
    else {
        anyhow::bail!("the current revision must allow the write");
    };
    let updated = RemoteVaultStore::from(written);
    assert_eq!(updated.store.blob, proposed.into());
    assert_eq!(
        updated.store.revision,
        StoreRevision::Version("rev-10".into())
    );
    Ok(())
}

#[test]
fn stale_revision_cannot_overwrite_a_concurrent_edit() -> anyhow::Result<()> {
    let remote = RemoteVaultStore::from(Device::Beta.snapshot(3.into())?);
    let request = RevisionGuardedWrite {
        content: Device::Alpha.projection(3.into())?,
        expected_revision: StoreRevision::Version("rev-8".into()),
    };
    let Err(rejected) = remote
        .clone()
        .write_if_revision_matches_or_same_content(request)
    else {
        anyhow::bail!("stale write should reject");
    };
    assert!(matches!(
        rejected.cause,
        VaultSyncError::RemoteChangedDuringWrite
    ));
    assert_eq!(rejected.store, remote);
    Ok(())
}

#[test]
fn an_idempotent_retry_preserves_an_unversioned_projection() -> anyhow::Result<()> {
    let proposed = Device::Alpha.projection(2.into())?;
    let remote = RemoteVaultStore::from(MemoryVaultStore {
        blob: proposed.clone().into(),
        revision: StoreRevision::Unversioned,
    });
    let request = RevisionGuardedWrite {
        content: proposed,
        expected_revision: StoreRevision::Version("rev-1".into()),
    };
    let GuardedVaultWrite::AlreadyPresent(existing) = remote
        .clone()
        .write_if_revision_matches_or_same_content(request)?
    else {
        anyhow::bail!("an identical projection must not write");
    };
    assert_eq!(RemoteVaultStore::from(existing), remote);
    Ok(())
}

#[test]
fn a_matching_revision_cannot_overwrite_an_unrelated_store() -> anyhow::Result<()> {
    let remote = RemoteVaultStore::from(Device::Unrelated.snapshot(2.into())?);
    let proposal = RevisionGuardedWrite {
        content: Device::Alpha.projection(3.into())?,
        expected_revision: remote.store.revision.clone(),
    };
    let Err(rejected) = remote
        .clone()
        .write_if_revision_matches_or_same_content(proposal)
    else {
        anyhow::bail!("a different vault must be rejected");
    };
    assert!(matches!(
        rejected.cause,
        VaultSyncError::StoreIdMismatch { .. }
    ));
    assert_eq!(rejected.store, remote);
    Ok(())
}

#[test]
fn bootstrap_adopts_the_only_projection_and_preserves_empty_stores() -> anyhow::Result<()> {
    let empty = VaultSyncPair {
        local: MemoryVaultStore::default().into(),
        remote: MemoryVaultStore::default().into(),
    };
    let PreparedVaultSync::Unchanged(unchanged) = empty.prepare(CommonContentHash::Unknown)? else {
        anyhow::bail!("two empty stores should remain empty");
    };
    let remote = Device::Beta.snapshot(3.into())?;
    let pair = VaultSyncPair {
        local: unchanged.cancel().local,
        remote: remote.clone().into(),
    };
    let PreparedVaultSync::AdoptRemote(adopt) = pair.prepare(CommonContentHash::Unknown)? else {
        anyhow::bail!("empty local store must adopt the remote");
    };
    let adopted = adopt.commit();
    assert_eq!(adopted.local.store, remote);
    assert_eq!(adopted.remote.store, remote);
    Ok(())
}

#[test]
fn fan_out_propagates_a_newer_copy_without_overwriting_a_conflict() -> anyhow::Result<()> {
    let newest = Device::Beta.snapshot(5.into())?;
    let concurrent = Device::Alpha.snapshot(5.into())?;
    let ahead = ProviderId::from("ahead");
    let conflict = ProviderId::from("conflict");
    let same = ProviderId::from("same");
    let stale = ProviderId::from("stale");
    let completed = VaultSyncFanOut {
        local: Device::Alpha.snapshot(2.into())?.into(),
        remotes: BTreeMap::from([
            (stale.clone(), Device::Alpha.snapshot(1.into())?.into()),
            (same.clone(), newest.clone().into()),
            (conflict.clone(), concurrent.clone().into()),
            (ahead.clone(), newest.clone().into()),
        ]),
    }
    .run()?;
    assert_eq!(
        completed.actions,
        [
            ProviderSyncAction {
                provider_id: ahead.clone(),
                action: VaultSyncAction::AdoptRemote
            },
            ProviderSyncAction {
                provider_id: conflict.clone(),
                action: VaultSyncAction::Conflict
            },
            ProviderSyncAction {
                provider_id: same.clone(),
                action: VaultSyncAction::Unchanged
            },
            ProviderSyncAction {
                provider_id: stale.clone(),
                action: VaultSyncAction::PushLocal
            },
        ]
    );
    let mut remotes = completed.stores.remotes;
    assert_eq!(remotes.remove(&ahead), Some(newest.clone().into()));
    assert_eq!(remotes.remove(&same), Some(newest.clone().into()));
    assert_eq!(remotes.remove(&conflict), Some(concurrent.into()));
    let stale = remotes
        .remove(&stale)
        .ok_or_else(|| anyhow::anyhow!("missing stale provider"))?;
    let local = completed.stores.local.store;
    assert_eq!(local, newest);
    assert_eq!(stale.store.blob, local.blob);
    assert_eq!(local.blob, Device::Beta.projection(5.into())?.into());
    Ok(())
}

#[test]
fn later_failure_returns_prior_effects_the_rejected_store_and_unvisited_providers()
-> anyhow::Result<()> {
    let local = Device::Alpha.snapshot(3.into())?;
    let invalid = RemoteVaultStore::from(Device::Unrelated.snapshot(6.into())?);
    let pending = RemoteVaultStore::from(Device::Beta.snapshot(6.into())?);
    let first = ProviderId::from("a-first");
    let failing = ProviderId::from("b-invalid");
    let last = ProviderId::from("c-last");
    let fan_out = VaultSyncFanOut {
        local: local.clone().into(),
        remotes: BTreeMap::from([
            (last.clone(), pending.clone()),
            (failing.clone(), invalid.clone()),
            (first.clone(), RemoteVaultStore::default()),
        ]),
    };
    let Err(rejected) = fan_out.run() else {
        anyhow::bail!("invalid provider must stop fan-out");
    };
    assert!(matches!(
        rejected.cause,
        VaultSyncError::StoreIdMismatch { .. }
    ));
    assert_eq!(rejected.stores.local.store, local);
    let mut remotes = rejected.stores.remotes;
    let updated = remotes
        .remove(&first)
        .ok_or_else(|| anyhow::anyhow!("missing first provider"))?;
    assert_eq!(updated.store.blob, local.blob);
    assert_eq!(
        updated.store.revision,
        StoreRevision::Version("rev-1".into())
    );
    assert_eq!(remotes.remove(&failing), Some(invalid));
    assert_eq!(remotes.remove(&last), Some(pending));
    Ok(())
}
