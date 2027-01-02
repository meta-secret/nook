//! Sentinel draft and share evidence projection, independent of the browser.
use super::{SentinelConfiguration, SentinelPolicy};
use crate::{MultiDeviceError, SentinelParticipantCount, SentinelThreshold, VaultMetaState};
use nook_auth2::{
    SentinelShareError, SentinelThresholdError, SupportedSentinelQuorum, UnsupportedSentinelQuorum,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;
use tsify::Tsify;
impl SentinelPolicy {
    pub fn from_share_records(
        meta: &VaultMetaState,
    ) -> Result<SentinelConfiguration, MultiDeviceError> {
        if meta.sentinel_shares.is_empty() {
            return Ok(SentinelConfiguration::Disabled);
        }
        let mut shares = meta.sentinel_shares.values();
        let first = shares
            .next()
            .ok_or(MultiDeviceError::InvalidSentinelShareEncoding(
                SentinelShareError::Invalid,
            ))?;
        let version = first.version;
        let threshold = first.threshold;
        let required = first.required_participants;
        let mut indexes = BTreeSet::new();
        indexes.insert(first.share_index);
        if !threshold.is_valid_for(required)
            || !required.is_supported_quorum()
            || !first.share_index.belongs_to(required)
            || shares.any(|share| {
                share.version != version
                    || share.threshold != threshold
                    || share.required_participants != required
                    || !share.share_index.belongs_to(required)
                    || !indexes.insert(share.share_index)
            })
        {
            return Err(MultiDeviceError::InvalidSentinelShareEncoding(
                SentinelShareError::Invalid,
            ));
        }
        let share_count = SentinelParticipantCount::try_from(meta.sentinel_shares.len())
            .map_err(SentinelThresholdError::Count)
            .map_err(MultiDeviceError::InvalidSentinelThreshold)?;
        Ok(SentinelConfiguration::Enabled(Self {
            threshold,
            required_participants: required,
            ready_participants: share_count,
        }))
    }
}

/// Browser numeric draft; finite integer admission precedes typed policy evaluation.
#[derive(Debug, Deserialize, Tsify)]
pub struct SentinelPolicyDraft {
    pub participants: SentinelParticipantDraftValue,
    pub threshold: SentinelThresholdDraftValue,
}
#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SentinelPolicyDraftAdmission {
    InvalidParticipants,
    InvalidThreshold,
    Accepted {
        #[tsify(type = "number")]
        participants: SentinelParticipantCount,
        #[tsify(type = "number")]
        threshold: SentinelThreshold,
    },
}
#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct SentinelPolicyDraftEvaluation {
    pub admission: SentinelPolicyDraftAdmission,
    #[tsify(type = "number[]")]
    pub participant_choices: Vec<SentinelParticipantCount>,
    #[tsify(type = "number[]")]
    pub threshold_choices: Vec<SentinelThreshold>,
}
impl SentinelPolicyDraft {
    #[must_use]
    pub fn evaluate(self) -> SentinelPolicyDraftEvaluation {
        let participant_choices = SentinelParticipantCount::supported_quorums();
        let request = match ThresholdRequest::try_from(self) {
            Ok(request) => request,
            Err(ParticipantRejection::Numeric(_) | ParticipantRejection::UnsupportedQuorum(_)) => {
                return SentinelPolicyDraftEvaluation {
                    admission: SentinelPolicyDraftAdmission::InvalidParticipants,
                    participant_choices,
                    threshold_choices: Vec::new(),
                };
            }
        };
        match AcceptedPolicy::try_from(request) {
            Ok(AcceptedPolicy { quorum, threshold }) => SentinelPolicyDraftEvaluation {
                admission: SentinelPolicyDraftAdmission::Accepted {
                    participants: quorum.into(),
                    threshold,
                },
                participant_choices,
                threshold_choices: SentinelParticipantCount::threshold_choices_for(quorum),
            },
            Err(
                ThresholdRejection::Numeric { quorum, .. }
                | ThresholdRejection::IncompatibleWithQuorum(quorum),
            ) => SentinelPolicyDraftEvaluation {
                admission: SentinelPolicyDraftAdmission::InvalidThreshold,
                participant_choices,
                threshold_choices: SentinelParticipantCount::threshold_choices_for(quorum),
            },
        }
    }
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "number")]
pub struct SentinelParticipantDraftValue(f64);
#[derive(Debug, Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "number")]
pub struct SentinelThresholdDraftValue(f64);

#[derive(Debug, Error, PartialEq, Eq)]
enum DraftNumberError {
    #[error("The draft value is not finite")]
    NotFinite,
    #[error("The draft value is fractional")]
    Fractional,
    #[error("The draft value is outside the unsigned byte range")]
    OutOfRange,
}

struct DraftInteger(u8);

impl TryFrom<f64> for DraftInteger {
    type Error = DraftNumberError;

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "finite integral browser values are range-checked before conversion"
    )]
    fn try_from(raw: f64) -> Result<Self, Self::Error> {
        match raw {
            value if !value.is_finite() => Err(DraftNumberError::NotFinite),
            value if value.fract() != 0.0 => Err(DraftNumberError::Fractional),
            value if !(0.0..=f64::from(u8::MAX)).contains(&value) => {
                Err(DraftNumberError::OutOfRange)
            }
            value => Ok(Self(value as u8)),
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
enum ParticipantRejection {
    #[error("Invalid Sentinel participant count")]
    Numeric(#[from] DraftNumberError),
    #[error("Unsupported Sentinel quorum")]
    UnsupportedQuorum(#[from] UnsupportedSentinelQuorum),
}

struct ThresholdRequest {
    quorum: SupportedSentinelQuorum,
    draft: SentinelThresholdDraftValue,
}

impl TryFrom<SentinelPolicyDraft> for ThresholdRequest {
    type Error = ParticipantRejection;

    fn try_from(policy: SentinelPolicyDraft) -> Result<Self, Self::Error> {
        policy.participants.request_threshold(policy.threshold)
    }
}

impl SentinelParticipantDraftValue {
    fn request_threshold(
        self,
        draft: SentinelThresholdDraftValue,
    ) -> Result<ThresholdRequest, ParticipantRejection> {
        let Self(raw) = self;
        let count = DraftInteger::try_from(raw)?;
        Ok(count.bind_threshold(draft)?)
    }
}

impl DraftInteger {
    fn bind_threshold(
        self,
        draft: SentinelThresholdDraftValue,
    ) -> Result<ThresholdRequest, UnsupportedSentinelQuorum> {
        let Self(count) = self;
        let quorum = SupportedSentinelQuorum::try_from(SentinelParticipantCount::from(count))?;
        Ok(ThresholdRequest { quorum, draft })
    }
}

#[derive(Debug, PartialEq, Eq)]
struct AcceptedPolicy {
    quorum: SupportedSentinelQuorum,
    threshold: SentinelThreshold,
}

#[derive(Debug, Error, PartialEq, Eq)]
enum ThresholdRejection {
    #[error("Invalid Sentinel threshold")]
    Numeric {
        quorum: SupportedSentinelQuorum,
        #[source]
        source: DraftNumberError,
    },
    #[error("The threshold is incompatible with this Sentinel quorum")]
    IncompatibleWithQuorum(SupportedSentinelQuorum),
}

impl TryFrom<ThresholdRequest> for AcceptedPolicy {
    type Error = ThresholdRejection;

    fn try_from(request: ThresholdRequest) -> Result<Self, Self::Error> {
        request.draft.evaluate_for(request.quorum)
    }
}

impl SentinelThresholdDraftValue {
    fn evaluate_for(
        self,
        quorum: SupportedSentinelQuorum,
    ) -> Result<AcceptedPolicy, ThresholdRejection> {
        let Self(raw) = self;
        let number = DraftInteger::try_from(raw)
            .map_err(|source| ThresholdRejection::Numeric { quorum, source })?;
        number.check_threshold(quorum)
    }
}

impl DraftInteger {
    fn check_threshold(
        self,
        quorum: SupportedSentinelQuorum,
    ) -> Result<AcceptedPolicy, ThresholdRejection> {
        let Self(value) = self;
        match SentinelThreshold::from(value) {
            threshold if threshold.is_valid_for(quorum.into()) => {
                Ok(AcceptedPolicy { quorum, threshold })
            }
            _ => Err(ThresholdRejection::IncompatibleWithQuorum(quorum)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn participant_admission_distinguishes_numeric_rejection_from_policy() -> anyhow::Result<()> {
        let admit = |participants| {
            ThresholdRequest::try_from(SentinelPolicyDraft {
                participants,
                threshold: SentinelThresholdDraftValue(f64::NAN),
            })
            .map(|request| request.quorum)
        };
        for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                admit(SentinelParticipantDraftValue(invalid)),
                Err(ParticipantRejection::Numeric(DraftNumberError::NotFinite))
            );
        }
        assert_eq!(
            admit(SentinelParticipantDraftValue(2.5)),
            Err(ParticipantRejection::Numeric(DraftNumberError::Fractional))
        );
        for invalid in [-1.0, 256.0] {
            assert_eq!(
                admit(SentinelParticipantDraftValue(invalid)),
                Err(ParticipantRejection::Numeric(DraftNumberError::OutOfRange))
            );
        }
        for unsupported in [0.0, 1.0, 17.0, 255.0] {
            let Err(error) = admit(SentinelParticipantDraftValue(unsupported)) else {
                anyhow::bail!("unsupported quorum admitted");
            };
            assert_eq!(
                error,
                ParticipantRejection::UnsupportedQuorum(UnsupportedSentinelQuorum)
            );
            assert!(
                error
                    .source()
                    .is_some_and(<dyn Error>::is::<UnsupportedSentinelQuorum>)
            );
        }
        assert_eq!(
            admit(SentinelParticipantDraftValue(3.0))?,
            SupportedSentinelQuorum::try_from(SentinelParticipantCount::from(3))?
        );
        Ok(())
    }

    #[test]
    fn threshold_rejection_carries_the_quorum_and_precise_cause() -> anyhow::Result<()> {
        let quorum = SupportedSentinelQuorum::try_from(SentinelParticipantCount::from(3))?;
        let request = |draft| ThresholdRequest { quorum, draft };
        let Err(error) = AcceptedPolicy::try_from(request(SentinelThresholdDraftValue(2.5))) else {
            anyhow::bail!("fractional threshold admitted");
        };
        assert_eq!(
            error,
            ThresholdRejection::Numeric {
                quorum,
                source: DraftNumberError::Fractional
            }
        );
        assert_eq!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<DraftNumberError>()),
            Some(&DraftNumberError::Fractional)
        );
        assert_eq!(
            AcceptedPolicy::try_from(request(SentinelThresholdDraftValue(f64::INFINITY))),
            Err(ThresholdRejection::Numeric {
                quorum,
                source: DraftNumberError::NotFinite
            })
        );
        assert_eq!(
            AcceptedPolicy::try_from(request(SentinelThresholdDraftValue(256.0))),
            Err(ThresholdRejection::Numeric {
                quorum,
                source: DraftNumberError::OutOfRange
            })
        );
        for invalid in [0.0, 1.0, 4.0, 255.0] {
            assert_eq!(
                AcceptedPolicy::try_from(request(SentinelThresholdDraftValue(invalid))),
                Err(ThresholdRejection::IncompatibleWithQuorum(quorum))
            );
        }
        Ok(())
    }

    #[test]
    fn draft_admission_rejects_nonintegral_and_out_of_policy_values() {
        for participants in [f64::NAN, f64::INFINITY, -1.0, 1.0, 2.5, 17.0, 256.0] {
            let result = SentinelPolicyDraft {
                participants: SentinelParticipantDraftValue(participants),
                threshold: SentinelThresholdDraftValue(2.0),
            }
            .evaluate();
            assert!(matches!(
                result.admission,
                SentinelPolicyDraftAdmission::InvalidParticipants
            ));
            assert_eq!(
                result.participant_choices,
                SentinelParticipantCount::supported_quorums()
            );
            assert!(result.threshold_choices.is_empty());
        }
        for threshold in [f64::NAN, -1.0, 1.0, 2.5, 4.0, 256.0] {
            let result = SentinelPolicyDraft {
                participants: SentinelParticipantDraftValue(3.0),
                threshold: SentinelThresholdDraftValue(threshold),
            }
            .evaluate();
            assert!(matches!(
                result.admission,
                SentinelPolicyDraftAdmission::InvalidThreshold
            ));
            assert_eq!(result.threshold_choices, vec![2.into(), 3.into()]);
        }
        let result = SentinelPolicyDraft {
            participants: SentinelParticipantDraftValue(3.0),
            threshold: SentinelThresholdDraftValue(2.0),
        }
        .evaluate();
        assert!(matches!(
            result.admission,
            SentinelPolicyDraftAdmission::Accepted { participants, threshold }
                if participants == SentinelParticipantCount::from(3) && threshold == SentinelThreshold::from(2)
        ));
        assert_eq!(result.threshold_choices, vec![2.into(), 3.into()]);
    }

    #[test]
    fn the_same_threshold_is_accepted_only_when_its_quorum_supports_it() {
        let evaluation = SentinelPolicyDraft {
            participants: SentinelParticipantDraftValue(4.0),
            threshold: SentinelThresholdDraftValue(4.0),
        }
        .evaluate();
        assert!(matches!(
            evaluation.admission,
            SentinelPolicyDraftAdmission::Accepted { participants, threshold }
                if participants == SentinelParticipantCount::from(4) && threshold == SentinelThreshold::from(4)
        ));
        assert_eq!(
            evaluation.threshold_choices,
            vec![2.into(), 3.into(), 4.into()]
        );
    }
}
