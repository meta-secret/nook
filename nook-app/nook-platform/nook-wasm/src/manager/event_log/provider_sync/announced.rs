//! Publisher heads prioritize reads. They never establish completeness, advance
//! a cursor, authorize a write, or admit bytes to the vault.
use super::{
    BTreeSet, CheckedRemoteEvent, EventId, EventStorageBytes, NookError, NookVaultManager,
    RemoteEventRead, StoreId,
};
use nook_core::EventError;

pub(super) struct AnnouncedEvents<'a> {
    pub(super) heads: BTreeSet<EventId>,
    pub(super) local_ids: &'a BTreeSet<EventId>,
    pub(super) remote_ids: &'a BTreeSet<EventId>,
}

impl NookVaultManager {
    pub(super) async fn fetch_announced_events(
        &self,
        request: AnnouncedEvents<'_>,
    ) -> Result<Vec<(EventId, EventStorageBytes)>, NookError> {
        let store = StoreId::parse(&self.vault.store_id)?;
        request
            .stage(&store, async |id| {
                self.read_current_provider_event(id).await
            })
            .await
    }
}

impl AnnouncedEvents<'_> {
    /// Every unvisited ID remains in the ordinary inventory difference. In
    /// particular, a locally pending event does not hide its missing parents.
    async fn stage(
        self,
        store: &StoreId,
        read: impl AsyncFn(&EventId) -> Result<RemoteEventRead, NookError>,
    ) -> Result<Vec<(EventId, EventStorageBytes)>, NookError> {
        const MAX_EVENTS: usize = 256;
        const MAX_BYTES: usize = 16 * 1024 * 1024;
        let mut queued: BTreeSet<_> = self.heads.into_iter().take(MAX_EVENTS).collect();
        let mut visited = BTreeSet::new();
        let mut staged = Vec::new();
        let mut remaining = MAX_BYTES;
        while let Some(id) = queued.pop_first() {
            if self.local_ids.contains(&id)
                || !self.remote_ids.contains(&id)
                || !visited.insert(id.clone())
            {
                continue;
            }
            let RemoteEventRead::Retrieved(bytes) = read(&id).await? else {
                return Err(EventError::MissingEvent {
                    event_id: id.into_inner(),
                }
                .into());
            };
            // An oversized item remains in the authoritative inventory. Never
            // retain it or use its parent links for this speculative batch.
            let Some(left) = remaining.checked_sub(bytes.as_ref().len()) else {
                break;
            };
            let checked = CheckedRemoteEvent::parse(&id, &bytes)?;
            if checked.store_id() != store {
                return Err(NookError::VaultFolderHoldsAnotherVault);
            }
            remaining = left;
            staged.push((id, bytes));
            if remaining == 0 || staged.len() == MAX_EVENTS {
                break;
            }
            for parent in checked.parents() {
                if queued.len() >= MAX_EVENTS {
                    break;
                }
                if !visited.contains(parent) {
                    queued.insert(parent.clone());
                }
            }
        }
        Ok(staged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;
    use nook_core::{SigningIdentity, VaultEvent};
    use std::collections::BTreeMap;

    #[test]
    fn announced_branches_share_one_parent_and_ignore_stale_and_local_tips() -> anyhow::Result<()> {
        let (root, root_bytes, event) = super::super::tests::event_fixture()?;
        let store = event.body.store_id.clone();
        let mut records = BTreeMap::new();
        let mut heads = BTreeSet::new();
        for _ in 0..2 {
            let signer = SigningIdentity::generate()?.0;
            let mut body = event.body.clone();
            body.parents = vec![root.clone()];
            body.actor_id = signer.actor_id()?;
            body.actor_signing_public_key = signer.public_key();
            let child = VaultEvent::sign(body, signer.signing_key())?;
            heads.insert(child.id()?);
            records.insert(
                child.id()?,
                VaultEvent::serialize_event_storage_yaml(&child)?,
            );
        }
        let stale = super::super::tests::event_fixture()?.0;
        heads.insert(stale);
        let known = super::super::tests::event_fixture()?.0;
        heads.insert(known.clone());
        records.insert(root, root_bytes);
        let remote_ids = records.keys().cloned().chain([known.clone()]).collect();
        let local_ids = BTreeSet::from([known]);
        let staged = AnnouncedEvents {
            heads,
            local_ids: &local_ids,
            remote_ids: &remote_ids,
        }
        .stage(&store, async |id| {
            Ok(match records.get(id) {
                Some(bytes) => RemoteEventRead::Retrieved(bytes.clone()),
                None => RemoteEventRead::Unavailable,
            })
        })
        .now_or_never()
        .ok_or_else(|| anyhow::anyhow!("unexpected pending read"))??;
        assert_eq!(staged.len(), 3);
        assert_eq!(staged.into_iter().collect::<BTreeMap<_, _>>(), records);
        Ok(())
    }

    #[test]
    fn oversized_announcement_stays_in_the_ordinary_pull() -> anyhow::Result<()> {
        let (id, _, event) = super::super::tests::event_fixture()?;
        let remote_ids = BTreeSet::from([id]);
        let local_ids = BTreeSet::new();
        let staged = AnnouncedEvents {
            heads: remote_ids.clone(),
            local_ids: &local_ids,
            remote_ids: &remote_ids,
        }
        .stage(&event.body.store_id, async |_| {
            Ok(RemoteEventRead::Retrieved(
                vec![0; 16 * 1024 * 1024 + 1].into(),
            ))
        })
        .now_or_never()
        .ok_or_else(|| anyhow::anyhow!("unexpected pending read"))??;
        assert!(staged.is_empty());
        assert_eq!(remote_ids.difference(&local_ids).count(), 1);
        Ok(())
    }

    #[test]
    fn announced_unavailable_forged_and_cross_vault_events_fail_before_union() -> anyhow::Result<()>
    {
        let (id, bytes, event) = super::super::tests::event_fixture()?;
        let remote_ids = BTreeSet::from([id]);
        let local_ids = BTreeSet::new();
        let request = || AnnouncedEvents {
            heads: remote_ids.clone(),
            remote_ids: &remote_ids,
            local_ids: &local_ids,
        };
        let store = event.body.store_id;
        let missing = request()
            .stage(&store, async |_| Ok(RemoteEventRead::Unavailable))
            .now_or_never();
        assert!(matches!(missing, Some(Err(_))));
        let forged = request()
            .stage(&store, async |_| {
                Ok(RemoteEventRead::Retrieved(Vec::new().into()))
            })
            .now_or_never();
        assert!(matches!(forged, Some(Err(_))));
        let other = StoreId::parse("store_otherstore1")?;
        let foreign = request()
            .stage(&other, async |_| {
                Ok(RemoteEventRead::Retrieved(bytes.clone()))
            })
            .now_or_never();
        assert!(matches!(
            foreign,
            Some(Err(NookError::VaultFolderHoldsAnotherVault))
        ));
        Ok(())
    }
}
