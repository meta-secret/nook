//! Keep a provisional applicant independent of any new keyring the user
//! creates. Record only verified outcomes, never infer denial from absence.

use super::{KeyringDbWriteKeyringDirectory, MembershipTransaction};
use crate::{NookDatabase, NookError};
use nook_auth2::{Keyring, LocalKeyringState};
use nook_core::{
    AppId, ApplicantReservation, EventId, KeyringVaultEventId, ListedKeyringLog, ListingKeyring,
    ListingLocalKeyring, LocalKeyringLog,
};

pub(crate) enum JoinReservation<'a> {
    Hold(&'a EventId),
    ReleaseDenied(&'a EventId),
}

impl<'a> From<ApplicantReservation<'a>> for JoinReservation<'a> {
    fn from(update: ApplicantReservation<'a>) -> Self {
        match update {
            ApplicantReservation::Hold(id) => Self::Hold(id),
            ApplicantReservation::ReleaseDenied(id) => Self::ReleaseDenied(id),
        }
    }
}

impl<'a> JoinReservation<'a> {
    pub(crate) async fn reconcile(
        keyring: &ListingKeyring,
        logs: &'a [ListedKeyringLog],
    ) -> Result<(), NookError> {
        let ListingKeyring::InUse(key) = keyring else {
            return Ok(());
        };
        if key.local != ListingLocalKeyring::Fresh {
            return Ok(());
        }
        let updates: Vec<_> = logs
            .iter()
            .flat_map(|row| row.reservations_for(key))
            .map(Self::from)
            .collect();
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
        let changed = || {
            NookError::Database(
                "The selected applicant changed while checking this request.".to_owned(),
            )
        };
        let LocalKeyringState::Provisional(slot) = current.local_state(LocalKeyringLog::Empty)
        else {
            return Err(changed());
        };
        let mut applicant = slot.applicant(app_id).map_err(|_| changed())?;
        if !NookDatabase::read_keyring_index(&tx.events, &current.keyring_id)
            .await?
            .is_empty()
        {
            return Err(changed());
        }
        for update in updates {
            applicant = match update {
                Self::Hold(id) => applicant.reserve_join(KeyringVaultEventId::try_from(*id)?),
                Self::ReleaseDenied(id) => {
                    applicant.release_denied_join(&KeyringVaultEventId::try_from(*id)?)
                }
            };
        }
        let record = Keyring::from(applicant);
        if record == *current {
            return tx.finish(Ok(Vec::new())).await;
        }
        let directory = directory
            .replace_selected(record)
            .map_err(|e| NookDatabase::map_domain_error(e.into_cause()))?;
        let write = NookDatabase::write_keyring_directory(KeyringDbWriteKeyringDirectory {
            store: &tx.vault,
            directory: &directory,
        })
        .await
        .map(|()| Vec::new());
        tx.finish(write).await
    }
}
