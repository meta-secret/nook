//! Keep a provisional applicant independent of any new keyring the user
//! creates. Record only verified outcomes, never infer denial from absence.

use super::{IdentityDbWriteIdentityDirectory, MembershipTransaction};
use crate::{NookDatabase, NookError};
use nook_core::{
    AppId, IdentityId, ListedIdentityLog, ListingIdentity, ListingLocalIdentity, LocalIdentityLog,
    ProviderIdentityJoin, ProviderIdentityLog,
};

pub(crate) enum JoinReservation<'a> {
    Hold(&'a IdentityId),
    ReleaseDenied(&'a IdentityId),
}

impl<'a> JoinReservation<'a> {
    fn observed(row: &'a ListedIdentityLog) -> Option<Self> {
        if row.approved_request {
            return Some(Self::Hold(&row.identity_id));
        }
        match row.log {
            ProviderIdentityLog::Read {
                join: ProviderIdentityJoin::Requested,
                ..
            } => Some(Self::Hold(&row.identity_id)),
            ProviderIdentityLog::Read {
                join: ProviderIdentityJoin::Denied,
                ..
            } => Some(Self::ReleaseDenied(&row.identity_id)),
            _ => None,
        }
    }

    pub(crate) async fn reconcile(
        identity: &ListingIdentity,
        logs: &'a [ListedIdentityLog],
    ) -> Result<(), NookError> {
        let ListingIdentity::InUse(key) = identity else {
            return Ok(());
        };
        if key.local != ListingLocalIdentity::Fresh {
            return Ok(());
        }
        let updates: Vec<_> = logs.iter().filter_map(Self::observed).collect();
        if !updates.is_empty() {
            Self::publish(&key.app_id, &updates).await?;
        }
        Ok(())
    }

    pub(crate) async fn publish(app_id: &AppId, updates: &[Self]) -> Result<(), NookError> {
        let db = NookDatabase::open_nook_database().await?;
        let tx = MembershipTransaction::new(&db)?;
        let directory = NookDatabase::load_directory_for_write(&tx.vault).await?;
        let current = directory
            .selected()
            .map_err(NookDatabase::map_domain_error)?;
        if !current.has_app_id(app_id)
            || !current.is_fresh_local_identity(LocalIdentityLog::Empty)
            || !NookDatabase::read_identity_index(&tx.events, &current.identity_id)
                .await?
                .is_empty()
        {
            return Err(NookError::Database(
                "The selected applicant changed while checking this request.".to_owned(),
            ));
        }
        let mut record = current.clone();
        for update in updates {
            match update {
                Self::Hold(target) => record.reserve_join(target),
                Self::ReleaseDenied(target) => record.release_denied_join(target),
            }
        }
        if record == *current {
            return tx.finish(Ok(Vec::new())).await;
        }
        let directory = directory
            .replace_selected(record)
            .map_err(|e| NookDatabase::map_domain_error(e.into_cause()))?;
        let write = NookDatabase::write_identity_directory(IdentityDbWriteIdentityDirectory {
            store: &tx.vault,
            directory: &directory,
        })
        .await
        .map(|()| Vec::new());
        tx.finish(write).await
    }
}
