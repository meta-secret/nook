//! The initiator owns a live roster only until issuance. A later durable
//! completion check or share delivery cannot retain a reusable collector.

use crate::{NookError, NookSentinelGenesisStatus};
use nook_core::{
    SentinelGenesisPhase, SentinelGenesisRequest, SentinelGenesisSession, SentinelUnlockSession,
};

#[derive(Default)]
pub(in crate::manager) enum GenesisCeremony {
    #[default]
    Inactive,
    Roster(Box<SentinelGenesisSession>),
    AwaitingCompletionCheck,
    DeliveringShares,
    Complete,
}

impl From<SentinelGenesisSession> for GenesisCeremony {
    fn from(session: SentinelGenesisSession) -> Self {
        Self::Roster(Box::new(session))
    }
}

impl From<&GenesisCeremony> for SentinelGenesisPhase {
    fn from(ceremony: &GenesisCeremony) -> Self {
        match ceremony {
            GenesisCeremony::Inactive => Self::Inactive,
            GenesisCeremony::Roster(session) => Self::from(session.as_ref()),
            GenesisCeremony::AwaitingCompletionCheck => Self::AwaitingCompletionCheck,
            GenesisCeremony::DeliveringShares => Self::DeliveringShares,
            GenesisCeremony::Complete => Self::Complete,
        }
    }
}

impl From<&GenesisCeremony> for NookSentinelGenesisStatus {
    fn from(ceremony: &GenesisCeremony) -> Self {
        match ceremony {
            GenesisCeremony::Roster(session) => Self::from(session.as_ref()),
            GenesisCeremony::Inactive
            | GenesisCeremony::AwaitingCompletionCheck
            | GenesisCeremony::DeliveringShares
            | GenesisCeremony::Complete => Self::from(SentinelGenesisPhase::from(ceremony)),
        }
    }
}

impl GenesisCeremony {
    pub(super) fn roster(&self) -> Result<&SentinelGenesisSession, NookError> {
        match self {
            Self::Roster(session) => Ok(session),
            Self::Inactive
            | Self::AwaitingCompletionCheck
            | Self::DeliveringShares
            | Self::Complete => Err(NookError::invariant(
                "No Sentinel genesis ceremony is active.",
            )),
        }
    }
}

#[derive(Default)]
pub(in crate::manager) enum ShareInvitation {
    #[default]
    Absent,
    AwaitingDelivery(Box<SentinelGenesisRequest>),
}

impl From<SentinelGenesisRequest> for ShareInvitation {
    fn from(request: SentinelGenesisRequest) -> Self {
        Self::AwaitingDelivery(Box::new(request))
    }
}

impl ShareInvitation {
    pub(super) fn request(&self) -> Result<&SentinelGenesisRequest, NookError> {
        match self {
            Self::AwaitingDelivery(request) => Ok(request),
            Self::Absent => Err(NookError::invariant(
                "Paste the initiator request in the share section before accepting delivery.",
            )),
        }
    }
}

#[derive(Default)]
pub(in crate::manager) enum UnlockCeremony {
    #[default]
    Inactive,
    Collecting(Box<SentinelUnlockSession>),
}

impl From<SentinelUnlockSession> for UnlockCeremony {
    fn from(session: SentinelUnlockSession) -> Self {
        Self::Collecting(Box::new(session))
    }
}

impl UnlockCeremony {
    pub(super) fn session(&self) -> Result<&SentinelUnlockSession, NookError> {
        match self {
            Self::Collecting(session) => Ok(session),
            Self::Inactive => Err(NookError::invariant(
                "No Sentinel unlock ceremony is active.",
            )),
        }
    }
}

impl TryFrom<UnlockCeremony> for SentinelUnlockSession {
    type Error = NookError;

    fn try_from(ceremony: UnlockCeremony) -> Result<Self, Self::Error> {
        match ceremony {
            UnlockCeremony::Collecting(session) => Ok(*session),
            UnlockCeremony::Inactive => Err(NookError::invariant(
                "No Sentinel unlock ceremony is active.",
            )),
        }
    }
}
