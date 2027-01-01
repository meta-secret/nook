use serde::{Deserialize, Serialize};
use tsify::Tsify;

/// Portable vault readiness facts relevant to extension consent.
/// Browser reactivity remains responsible for producing the current fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum ExtensionConsentVaultReadiness {
    ManagerUnavailable,
    Locked,
    Verifying,
    Saving,
    Ready,
}

/// Durable authorization state. Browser delivery, export, refresh, and
/// presentation status are deliberately orthogonal to this phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ExtensionConsentPhase {
    AwaitingAuthorization,
    Authorizing,
    Approved,
    AuthorizationFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ExtensionConsentApprovalAvailability {
    Available,
    ManagerUnavailable,
    VaultLocked,
    VaultBusy,
    AuthorizationInProgress,
    AlreadyApproved,
    RetryAvailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExtensionConsentObservation {
    pub vault: ExtensionConsentVaultReadiness,
    pub phase: ExtensionConsentPhase,
}

/// Only a pending consent can offer an action. Once authorization has
/// started, a concurrent vault update cannot offer a second start.
enum ConsentState {
    Pending(ApprovalAttempt),
    Authorizing,
    Approved,
}

enum ApprovalAttempt {
    First,
    Retry,
}

impl From<ExtensionConsentPhase> for ConsentState {
    fn from(phase: ExtensionConsentPhase) -> Self {
        match phase {
            ExtensionConsentPhase::AwaitingAuthorization => Self::Pending(ApprovalAttempt::First),
            ExtensionConsentPhase::AuthorizationFailed => Self::Pending(ApprovalAttempt::Retry),
            ExtensionConsentPhase::Authorizing => Self::Authorizing,
            ExtensionConsentPhase::Approved => Self::Approved,
        }
    }
}

impl From<ExtensionConsentObservation> for ExtensionConsentApprovalAvailability {
    fn from(observation: ExtensionConsentObservation) -> Self {
        match ConsentState::from(observation.phase) {
            ConsentState::Pending(attempt) => attempt.availability(observation.vault),
            ConsentState::Authorizing => {
                ExtensionConsentApprovalAvailability::AuthorizationInProgress
            }
            ConsentState::Approved => ExtensionConsentApprovalAvailability::AlreadyApproved,
        }
    }
}

impl ApprovalAttempt {
    fn availability(
        self,
        vault: ExtensionConsentVaultReadiness,
    ) -> ExtensionConsentApprovalAvailability {
        match vault {
            ExtensionConsentVaultReadiness::ManagerUnavailable => {
                ExtensionConsentApprovalAvailability::ManagerUnavailable
            }
            ExtensionConsentVaultReadiness::Locked => {
                ExtensionConsentApprovalAvailability::VaultLocked
            }
            ExtensionConsentVaultReadiness::Verifying | ExtensionConsentVaultReadiness::Saving => {
                ExtensionConsentApprovalAvailability::VaultBusy
            }
            ExtensionConsentVaultReadiness::Ready => match self {
                Self::First => ExtensionConsentApprovalAvailability::Available,
                Self::Retry => ExtensionConsentApprovalAvailability::RetryAvailable,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ExtensionConsentEvent {
    AuthorizationStarted,
    AuthorizationFailed,
    AuthorizationSucceeded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExtensionConsentTransitionRequest {
    pub phase: ExtensionConsentPhase,
    pub event: ExtensionConsentEvent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum ExtensionConsentTransitionFailure {
    #[error("invalid extension consent transition")]
    InvalidTransition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ExtensionConsentTransitionOutcome {
    Transitioned {
        phase: ExtensionConsentPhase,
    },
    Rejected {
        failure: ExtensionConsentTransitionFailure,
    },
}

impl ConsentState {
    fn advance(
        self,
        event: ExtensionConsentEvent,
    ) -> Result<ExtensionConsentPhase, ExtensionConsentTransitionFailure> {
        match (self, event) {
            (Self::Pending(_), ExtensionConsentEvent::AuthorizationStarted) => {
                Ok(ExtensionConsentPhase::Authorizing)
            }
            (Self::Authorizing, ExtensionConsentEvent::AuthorizationFailed) => {
                Ok(ExtensionConsentPhase::AuthorizationFailed)
            }
            (Self::Authorizing | Self::Approved, ExtensionConsentEvent::AuthorizationSucceeded) => {
                Ok(ExtensionConsentPhase::Approved)
            }
            (
                Self::Pending(_),
                ExtensionConsentEvent::AuthorizationFailed
                | ExtensionConsentEvent::AuthorizationSucceeded,
            )
            | (Self::Authorizing | Self::Approved, ExtensionConsentEvent::AuthorizationStarted)
            | (Self::Approved, ExtensionConsentEvent::AuthorizationFailed) => {
                Err(ExtensionConsentTransitionFailure::InvalidTransition)
            }
        }
    }
}

impl ExtensionConsentTransitionRequest {
    #[must_use]
    pub fn transition(self) -> ExtensionConsentTransitionOutcome {
        match ConsentState::from(self.phase).advance(self.event) {
            Ok(phase) => ExtensionConsentTransitionOutcome::Transitioned { phase },
            Err(failure) => ExtensionConsentTransitionOutcome::Rejected { failure },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ConsentScenario;

    impl ConsentScenario {
        fn observation(
            vault: ExtensionConsentVaultReadiness,
            phase: ExtensionConsentPhase,
        ) -> ExtensionConsentObservation {
            ExtensionConsentObservation { vault, phase }
        }

        fn assert_approval_availability() {
            let cases = [
                (
                    Self::observation(
                        ExtensionConsentVaultReadiness::Ready,
                        ExtensionConsentPhase::AwaitingAuthorization,
                    ),
                    ExtensionConsentApprovalAvailability::Available,
                ),
                (
                    Self::observation(
                        ExtensionConsentVaultReadiness::ManagerUnavailable,
                        ExtensionConsentPhase::AwaitingAuthorization,
                    ),
                    ExtensionConsentApprovalAvailability::ManagerUnavailable,
                ),
                (
                    Self::observation(
                        ExtensionConsentVaultReadiness::Locked,
                        ExtensionConsentPhase::AwaitingAuthorization,
                    ),
                    ExtensionConsentApprovalAvailability::VaultLocked,
                ),
                (
                    Self::observation(
                        ExtensionConsentVaultReadiness::Verifying,
                        ExtensionConsentPhase::AwaitingAuthorization,
                    ),
                    ExtensionConsentApprovalAvailability::VaultBusy,
                ),
                (
                    Self::observation(
                        ExtensionConsentVaultReadiness::Saving,
                        ExtensionConsentPhase::AwaitingAuthorization,
                    ),
                    ExtensionConsentApprovalAvailability::VaultBusy,
                ),
                (
                    Self::observation(
                        ExtensionConsentVaultReadiness::Ready,
                        ExtensionConsentPhase::Authorizing,
                    ),
                    ExtensionConsentApprovalAvailability::AuthorizationInProgress,
                ),
                (
                    Self::observation(
                        ExtensionConsentVaultReadiness::Locked,
                        ExtensionConsentPhase::Approved,
                    ),
                    ExtensionConsentApprovalAvailability::AlreadyApproved,
                ),
                (
                    Self::observation(
                        ExtensionConsentVaultReadiness::Ready,
                        ExtensionConsentPhase::AuthorizationFailed,
                    ),
                    ExtensionConsentApprovalAvailability::RetryAvailable,
                ),
            ];

            for (observation, expected) in cases {
                assert_eq!(
                    ExtensionConsentApprovalAvailability::from(observation),
                    expected
                );
            }
        }

        fn assert_legal_transitions() {
            let approving = ExtensionConsentTransitionRequest {
                phase: ExtensionConsentPhase::AwaitingAuthorization,
                event: ExtensionConsentEvent::AuthorizationStarted,
            }
            .transition();
            assert_eq!(
                approving,
                ExtensionConsentTransitionOutcome::Transitioned {
                    phase: ExtensionConsentPhase::Authorizing,
                }
            );

            let failed = ExtensionConsentTransitionRequest {
                phase: ExtensionConsentPhase::Authorizing,
                event: ExtensionConsentEvent::AuthorizationFailed,
            }
            .transition();
            assert_eq!(
                failed,
                ExtensionConsentTransitionOutcome::Transitioned {
                    phase: ExtensionConsentPhase::AuthorizationFailed,
                }
            );

            let retrying = ExtensionConsentTransitionRequest {
                phase: ExtensionConsentPhase::AuthorizationFailed,
                event: ExtensionConsentEvent::AuthorizationStarted,
            }
            .transition();
            assert_eq!(
                retrying,
                ExtensionConsentTransitionOutcome::Transitioned {
                    phase: ExtensionConsentPhase::Authorizing,
                }
            );

            let approved = ExtensionConsentTransitionRequest {
                phase: ExtensionConsentPhase::Authorizing,
                event: ExtensionConsentEvent::AuthorizationSucceeded,
            }
            .transition();
            assert_eq!(
                approved,
                ExtensionConsentTransitionOutcome::Transitioned {
                    phase: ExtensionConsentPhase::Approved,
                }
            );

            let remains_approved = ExtensionConsentTransitionRequest {
                phase: ExtensionConsentPhase::Approved,
                event: ExtensionConsentEvent::AuthorizationSucceeded,
            }
            .transition();
            assert_eq!(
                remains_approved,
                ExtensionConsentTransitionOutcome::Transitioned {
                    phase: ExtensionConsentPhase::Approved,
                }
            );
        }

        fn assert_illegal_transitions_are_rejected() {
            let cases = [
                ExtensionConsentTransitionRequest {
                    phase: ExtensionConsentPhase::AwaitingAuthorization,
                    event: ExtensionConsentEvent::AuthorizationSucceeded,
                },
                ExtensionConsentTransitionRequest {
                    phase: ExtensionConsentPhase::Approved,
                    event: ExtensionConsentEvent::AuthorizationStarted,
                },
                ExtensionConsentTransitionRequest {
                    phase: ExtensionConsentPhase::Approved,
                    event: ExtensionConsentEvent::AuthorizationFailed,
                },
                ExtensionConsentTransitionRequest {
                    phase: ExtensionConsentPhase::AuthorizationFailed,
                    event: ExtensionConsentEvent::AuthorizationFailed,
                },
            ];

            for request in cases {
                assert_eq!(
                    request.transition(),
                    ExtensionConsentTransitionOutcome::Rejected {
                        failure: ExtensionConsentTransitionFailure::InvalidTransition,
                    }
                );
            }
        }
    }

    #[test]
    fn approval_availability_is_derived_from_portable_vault_and_consent_state() {
        ConsentScenario::assert_approval_availability();
    }

    #[test]
    fn consent_phase_accepts_only_legal_transitions() {
        ConsentScenario::assert_legal_transitions();
        ConsentScenario::assert_illegal_transitions_are_rejected();
    }
}
