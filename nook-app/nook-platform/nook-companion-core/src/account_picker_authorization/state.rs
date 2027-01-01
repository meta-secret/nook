// Self-contained phase data, also compiled by the lifecycle's contract examples.

use std::num::NonZeroU32;

use serde::Serialize;
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

pub(super) struct ActiveAuthorization {
    epoch: String,
}

pub(super) struct CleaningAuthorization {
    epoch: String,
    attempts: CleanupAttempts,
    requirement: FullCleanupRequirement,
}

enum FullCleanupRequirement {
    NotRequired,
    Required,
}

enum CleanupDecision {
    Activate,
    Pending(FullCleanupRequirement),
}

/// Evidence reported by the cleanup operation, rechecked against current state.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupEvidence {
    Partial,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum CleanupTransitionError {
    #[error("cleanup epoch does not match the current epoch")]
    StaleEpoch,
    #[error("account picker is not being cleaned")]
    NotCleaning,
}

pub(super) enum CleanupCompletion {
    Pending(CleaningAuthorization),
    Activated(ActiveAuthorization),
    StaleEpoch(CleaningAuthorization),
}

pub(super) enum CleanupRelease {
    Released(CleaningAuthorization),
    StaleEpoch(CleaningAuthorization),
}

enum CleanupAttempts {
    Idle,
    Running(NonZeroU32),
}

impl CleanupAttempts {
    fn begin(self) -> Self {
        match self {
            Self::Idle => Self::Running(NonZeroU32::MIN),
            Self::Running(count) => Self::Running(count.saturating_add(1)),
        }
    }

    fn finish(self) -> Self {
        match self {
            Self::Idle => Self::Idle,
            Self::Running(count) => {
                NonZeroU32::new(count.get() - 1).map_or(Self::Idle, Self::Running)
            }
        }
    }
}

impl ActiveAuthorization {
    pub(super) fn new(epoch: String) -> Self {
        Self { epoch }
    }

    pub(super) fn snapshot(&self) -> String {
        self.epoch.clone()
    }

    pub(super) fn is_current(&self, candidate: &str) -> bool {
        candidate == self.epoch
    }

    pub(super) fn begin_cleanup(self, next_epoch: String) -> CleaningAuthorization {
        // Cleanup retires the previously active epoch.
        drop(self.epoch);
        CleaningAuthorization {
            epoch: next_epoch,
            attempts: CleanupAttempts::Running(NonZeroU32::MIN),
            requirement: FullCleanupRequirement::NotRequired,
        }
    }
}

impl CleaningAuthorization {
    pub(super) fn snapshot(&self) -> String {
        self.epoch.clone()
    }

    pub(super) fn begin_overlapping_cleanup(mut self) -> Self {
        self.attempts = self.attempts.begin();
        self
    }

    pub(super) fn complete_cleanup(
        mut self,
        candidate: &str,
        evidence: CleanupEvidence,
    ) -> CleanupCompletion {
        if candidate != self.epoch {
            return CleanupCompletion::StaleEpoch(self);
        }
        match self.decision(evidence) {
            CleanupDecision::Activate => {
                CleanupCompletion::Activated(ActiveAuthorization::new(self.epoch))
            }
            CleanupDecision::Pending(requirement) => {
                self.requirement = requirement;
                self.attempts = self.attempts.finish();
                CleanupCompletion::Pending(self)
            }
        }
    }

    pub(super) fn is_final_cleanup(&self, candidate: &str, evidence: CleanupEvidence) -> bool {
        candidate == self.epoch && matches!(self.decision(evidence), CleanupDecision::Activate)
    }

    fn decision(&self, evidence: CleanupEvidence) -> CleanupDecision {
        match (&self.requirement, evidence) {
            (FullCleanupRequirement::Required, CleanupEvidence::Partial) => {
                CleanupDecision::Pending(FullCleanupRequirement::Required)
            }
            (FullCleanupRequirement::NotRequired, CleanupEvidence::Partial)
            | (
                FullCleanupRequirement::NotRequired | FullCleanupRequirement::Required,
                CleanupEvidence::Full,
            ) => match self.attempts {
                CleanupAttempts::Running(NonZeroU32::MIN) => CleanupDecision::Activate,
                CleanupAttempts::Idle | CleanupAttempts::Running(_) => {
                    CleanupDecision::Pending(FullCleanupRequirement::NotRequired)
                }
            },
        }
    }

    pub(super) fn release_cleanup(mut self, candidate: &str) -> CleanupRelease {
        if candidate != self.epoch {
            return CleanupRelease::StaleEpoch(self);
        }
        self.attempts = self.attempts.finish();
        self.requirement = FullCleanupRequirement::Required;
        CleanupRelease::Released(self)
    }
}
