//! Public whole-blob synchronization workflows with in-memory provider snapshots.

use std::collections::BTreeMap;

use nook_core::{
    AdoptRemote, AgeArmoredCiphertext, CommonContentHash, GuardedVaultWrite, MemoryVaultStore,
    PreparedVaultSync, ProviderId, ProviderSyncAction, PushLocal, RecordTypeDeclarationV1,
    RemoteVaultStore, RevisionGuardedWrite, RevisionTag, SecretId, SecretType, StoreRevision,
    StoredRecordPayload, StoredSecretRecord, VaultFormatDocument, VaultFormatError, VaultRecordSet,
    VaultStoreIdentity, VaultStoreIdentityRef, VaultSyncAction, VaultSyncError, VaultSyncFanOut,
    VaultSyncPair, VaultVersion, VaultVersionWrite,
};

/// Independent edits to the same record with distinct provider revisions.
#[derive(Clone, Copy)]
enum Device {
    Alpha,
    Beta,
}

impl Device {
    const STORE: VaultStoreIdentityRef<'static> =
        VaultStoreIdentityRef::Assigned("store_AAAAAAAAAAA");

    fn snapshot(self, version: VaultVersion) -> anyhow::Result<MemoryVaultStore> {
        let ciphertext = AgeArmoredCiphertext::parse(match self {
            Self::Alpha => {
                "-----BEGIN AGE ENCRYPTED FILE-----\nalpha\n-----END AGE ENCRYPTED FILE-----"
            }
            Self::Beta => {
                "-----BEGIN AGE ENCRYPTED FILE-----\nbeta\n-----END AGE ENCRYPTED FILE-----"
            }
        })?;
        let record = StoredSecretRecord {
            key: SecretId::from_vault_record("secret_SMypl8K0w9Y"),
            secret_type: RecordTypeDeclarationV1::Secret(SecretType::Login),
            value: StoredRecordPayload::from_age_armored(ciphertext),
        };
        let blob = VaultRecordSet::serialize_yaml_with_store(
            &[record],
            Self::STORE,
            VaultVersionWrite::Version(version),
        )?;
        let revision = match self {
            Self::Alpha => RevisionTag::from("rev-2"),
            Self::Beta => RevisionTag::from("rev-9"),
        };
        Ok(MemoryVaultStore {
            blob: blob.into(),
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
    assert_eq!(
        VaultFormatDocument::from(&alpha.store.blob).version()?,
        VaultVersion::from(3)
    );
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
    assert_eq!(
        VaultFormatDocument::from(&next.local.store.blob).version()?,
        VaultVersion::from(4)
    );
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
fn either_conflict_choice_can_be_cancelled_before_writing() -> anyhow::Result<()> {
    let original = Device::divergent_pair()?;
    let PreparedVaultSync::Conflict(conflict) =
        Device::divergent_pair()?.prepare(CommonContentHash::Unknown)?
    else {
        anyhow::bail!("expected conflict");
    };
    let push: PushLocal = conflict.keep_local();
    let pair = push.cancel();
    assert_eq!(pair, original);

    let PreparedVaultSync::Conflict(conflict) = pair.prepare(CommonContentHash::Unknown)? else {
        anyhow::bail!("cancelling the push should leave the conflict unresolved");
    };
    let adopt: AdoptRemote = conflict.keep_remote();
    assert_eq!(adopt.cancel(), original);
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
    let proposed = Device::Alpha.snapshot(3.into())?.blob;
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
    assert_eq!(updated.store.blob, proposed);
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
        content: Device::Alpha.snapshot(3.into())?.blob,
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
fn trimmed_retry_precedes_stale_rejection_and_preserves_original_bytes() -> anyhow::Result<()> {
    let remote = RemoteVaultStore::from(MemoryVaultStore {
        blob: " \tstored ciphertext\n".to_owned().into(),
        revision: StoreRevision::Version("rev-2".into()),
    });
    let request = RevisionGuardedWrite {
        content: "stored ciphertext  ".to_owned().into(),
        expected_revision: StoreRevision::Version("rev-1".into()),
    };
    let GuardedVaultWrite::AlreadyPresent(existing) = remote
        .clone()
        .write_if_revision_matches_or_same_content(request)?
    else {
        anyhow::bail!("a trimmed match must not write");
    };
    assert_eq!(RemoteVaultStore::from(existing), remote);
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
    assert_eq!(
        VaultFormatDocument::from(&stale.store.blob).version()?,
        VaultVersion::from(5)
    );
    let document = VaultFormatDocument::from(&local.blob);
    assert_eq!(document.version()?, VaultVersion::from(5));
    assert_eq!(
        document.store_id()?,
        VaultStoreIdentity::Assigned("store_AAAAAAAAAAA".to_owned())
    );
    Ok(())
}

#[test]
fn later_failure_returns_prior_effects_the_rejected_store_and_unvisited_providers()
-> anyhow::Result<()> {
    let local = Device::Alpha.snapshot(3.into())?;
    let invalid = RemoteVaultStore::from(MemoryVaultStore {
        blob: "not-a-vault".to_owned().into(),
        revision: StoreRevision::Version("rev-8".into()),
    });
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
        VaultSyncError::VaultFormat(VaultFormatError::UnrecognizedFormat { .. })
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
