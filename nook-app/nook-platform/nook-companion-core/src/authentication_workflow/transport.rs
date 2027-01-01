//! Canonical browser transport admission and non-secret recovery copy projection.
use super::{AuthenticationBackupCodesObservation, AuthenticationPageObservationFacts};
use crate::{AuthenticationBackupCodesEvidence, BackupCodeCandidatePresence, BackupCodePageText};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use zeroize::Zeroizing;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum AuthenticationWorkflowTransportType {
    #[serde(rename = "nook:authentication-workflow-snapshot")]
    Snapshot,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct AuthenticationWorkflowSnapshotTransport {
    #[serde(rename = "type")]
    pub message_type: AuthenticationWorkflowTransportType,
    pub payload: AuthenticationWorkflowTransportPayload,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct AuthenticationWorkflowTransportPayload {
    pub origin: String,
    pub observations: Vec<AuthenticationPageObservationFacts>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AuthenticationWorkflowTransportAdmission {
    Rejected,
    Accepted {
        message: AuthenticationWorkflowSnapshotTransport,
    },
}
impl AuthenticationWorkflowSnapshotTransport {
    #[must_use]
    pub fn admit(self) -> AuthenticationWorkflowTransportAdmission {
        // Transport batches precede candidate classification (whose independent cap is 20).
        if self.payload.observations.is_empty()
            || self.payload.observations.len() > 64
            || self
                .payload
                .observations
                .iter()
                .any(|facts| !facts.is_bounded())
        {
            AuthenticationWorkflowTransportAdmission::Rejected
        } else {
            AuthenticationWorkflowTransportAdmission::Accepted { message: self }
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Tsify)]
pub struct AuthenticationRecoveryCopyRequest {
    // Each element owns its cleanup even if a later browser value fails to decode.
    #[tsify(type = "string[]")]
    pub texts: Vec<Zeroizing<String>>,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct AuthenticationRecoveryCopyEvidence {
    #[tsify(type = "string")]
    pub copy: Zeroizing<String>,
    pub hint: AuthenticationBackupCodesObservation,
}
impl AuthenticationRecoveryCopyRequest {
    #[must_use]
    pub fn project(self) -> AuthenticationRecoveryCopyEvidence {
        const MAX_COPY_CHARS: usize = 128;
        let candidate_presence =
            if self.texts.iter().any(|text| {
                BackupCodePageText::from(text.as_str()).contains_backup_code_candidate()
            }) {
                BackupCodeCandidatePresence::Present
            } else {
                BackupCodeCandidatePresence::Absent
            };
        let safe: Vec<_> = self
            .texts
            .iter()
            .filter(|text| {
                !BackupCodePageText::from(text.as_str()).contains_backup_code_candidate()
            })
            .collect();
        let mut selected: Vec<_> = safe
            .iter()
            .copied()
            .filter(|text| {
                AuthenticationBackupCodesObservation::from(AuthenticationBackupCodesEvidence {
                    text,
                    candidate_presence: BackupCodeCandidatePresence::Absent,
                }) == AuthenticationBackupCodesObservation::Present
            })
            .collect();
        if candidate_presence == BackupCodeCandidatePresence::Present {
            // Match the original filter against the initial strict set, not incrementally.
            let contextual: Vec<_> = safe
                .iter()
                .copied()
                .filter(|text| {
                    !selected.contains(text)
                        && AuthenticationBackupCodesObservation::from(
                            AuthenticationBackupCodesEvidence {
                                text,
                                candidate_presence: BackupCodeCandidatePresence::Present,
                            },
                        ) == AuthenticationBackupCodesObservation::Present
                })
                .collect();
            selected.extend(contextual);
        }
        let hint = if selected.is_empty() {
            AuthenticationBackupCodesObservation::Absent
        } else {
            AuthenticationBackupCodesObservation::Present
        };
        // Reserve the full UTF-8 budget so appending cannot abandon earlier copies.
        let mut copy = Zeroizing::new(String::with_capacity(MAX_COPY_CHARS * 4));
        for text in selected {
            let separator = if copy.is_empty() { "" } else { " " };
            let remaining = MAX_COPY_CHARS.saturating_sub(copy.chars().count() + separator.len());
            if remaining == 0 {
                break;
            }
            copy.push_str(separator);
            copy.extend(text.chars().take(remaining));
        }
        AuthenticationRecoveryCopyEvidence { copy, hint }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;
    #[test]
    fn recovery_copy_never_discloses_candidates() -> anyhow::Result<()> {
        let encoded = r#"{"texts":["Save your recovery codes","A1B2-C3D4-E5F6"]}"#;
        let request: AuthenticationRecoveryCopyRequest = serde_json::from_str(encoded)?;
        assert!(!format!("{request:?}").contains("A1B2-C3D4-E5F6"));
        assert_eq!(
            serde_json::to_string(&request)?.as_str().cmp(encoded),
            Ordering::Equal
        );

        let evidence = request.project();
        assert!(!format!("{evidence:?}").contains("Save your recovery codes"));
        assert_eq!(
            evidence.copy.as_str().cmp("Save your recovery codes"),
            Ordering::Equal
        );
        assert_eq!(evidence.hint, AuthenticationBackupCodesObservation::Present);

        // A heading and code in the same browser text must be omitted together,
        // even when the two code groups are only recognizable after normalization.
        let grouped: AuthenticationRecoveryCopyRequest =
            serde_json::from_str(r#"{"texts":["Save your recovery codes\n1234\t  5678"]}"#)?;
        let withheld = grouped.project();
        assert!(withheld.copy.is_empty());
        assert_eq!(withheld.hint, AuthenticationBackupCodesObservation::Absent);
        Ok(())
    }
    #[test]
    fn recovery_copy_budget_counts_unicode_scalars() {
        let text = format!("Save your recovery codes {}", "🔐".repeat(150));
        let evidence = AuthenticationRecoveryCopyRequest {
            texts: vec![text.into()],
        }
        .project();
        assert!(evidence.copy.chars().count() <= 128);
        assert!(!evidence.copy.contains("A1B2-C3D4-E5F6"));
    }
    #[test]
    fn transport_cap_is_independent_from_classifier_cap() {
        let message = AuthenticationWorkflowSnapshotTransport {
            message_type: AuthenticationWorkflowTransportType::Snapshot,
            payload: AuthenticationWorkflowTransportPayload {
                origin: "https://example.test".into(),
                observations: vec![AuthenticationPageObservationFacts::default(); 65],
            },
        };
        assert!(matches!(
            message.admit(),
            AuthenticationWorkflowTransportAdmission::Rejected
        ));
    }
}
