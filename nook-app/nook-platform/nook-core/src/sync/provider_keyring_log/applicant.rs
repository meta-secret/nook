//! Signed application decisions remain attached to the applicant and observed IDs.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{
    ListingAppKey, ListingKeyring, ListingLocalKeyring, ProviderKeyringJoin, VerifiedKeyring,
};
use crate::errors::VaultResult;
use crate::{EventId, KeyringJoinProgress};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SignedRequests {
    applicant: ListingAppKey,
    ids: Vec<EventId>,
}

/// Pending applications refer only to live requests. Final decisions carry
/// the signed requests this replica can actually attest to, possibly none
/// for an already approved passkey. All other states lack applicant evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ApplicantEvidence {
    Unchecked,
    HeldHere,
    Excluded,
    InUse,
    Pending(SignedRequests),
    Denied(SignedRequests),
    Approved(SignedRequests),
}

impl From<&ApplicantEvidence> for ProviderKeyringJoin {
    fn from(evidence: &ApplicantEvidence) -> Self {
        match evidence {
            ApplicantEvidence::Unchecked | ApplicantEvidence::HeldHere => Self::NotAsked,
            ApplicantEvidence::Excluded => Self::DeviceKeyNotMember,
            ApplicantEvidence::InUse => Self::KeyInUse,
            ApplicantEvidence::Pending(_) => Self::Requested,
            ApplicantEvidence::Denied(_) => Self::Denied,
            ApplicantEvidence::Approved(_) => Self::Approved,
        }
    }
}

/// One reservation update for an applicant in the observed local keyring.
#[derive(Debug, PartialEq, Eq)]
pub enum ApplicantReservation<'a> {
    Hold(&'a EventId),
    ReleaseDenied(&'a EventId),
}

impl ApplicantEvidence {
    pub(super) fn reservations<'a>(
        &'a self,
        key: &ListingAppKey,
    ) -> impl Iterator<Item = ApplicantReservation<'a>> {
        let hold = match self {
            Self::Pending(requests) | Self::Approved(requests) if &requests.applicant == key => {
                requests.ids.as_slice()
            }
            _ => &[],
        };
        let denied = match self {
            Self::Denied(requests) if &requests.applicant == key => requests.ids.as_slice(),
            _ => &[],
        };
        hold.iter()
            .map(ApplicantReservation::Hold)
            .chain(denied.iter().map(ApplicantReservation::ReleaseDenied))
    }
}

impl ListingKeyring {
    pub(super) fn applicant(
        &self,
        verified: &VerifiedKeyring<'_>,
    ) -> VaultResult<ApplicantEvidence> {
        let Self::InUse(key) = self else {
            return Ok(ApplicantEvidence::Unchecked);
        };
        let state = verified.state();
        let requests = |ids| SignedRequests {
            applicant: key.clone(),
            ids,
        };
        Ok(match KeyringJoinProgress::of(state, &key.app_id) {
            KeyringJoinProgress::Approved if key.keyring_id == state.keyring_id => {
                ApplicantEvidence::HeldHere
            }
            KeyringJoinProgress::Approved => match key.local {
                ListingLocalKeyring::Fresh => {
                    ApplicantEvidence::Approved(requests(verified.applicant_events(&key.app_id)?))
                }
                ListingLocalKeyring::InUse => ApplicantEvidence::InUse,
            },
            KeyringJoinProgress::Pending => ApplicantEvidence::Pending(requests(
                state
                    .pending_joins
                    .iter()
                    .filter(|request| request.member.app_id == key.app_id)
                    .map(|request| request.request_event.clone())
                    .collect(),
            )),
            KeyringJoinProgress::Denied => {
                ApplicantEvidence::Denied(requests(verified.applicant_events(&key.app_id)?))
            }
            KeyringJoinProgress::Revoked | KeyringJoinProgress::NotRequested => {
                ApplicantEvidence::Excluded
            }
        })
    }
}
