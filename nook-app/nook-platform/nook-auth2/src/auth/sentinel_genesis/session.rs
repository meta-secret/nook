//! One-use collection and issuance authority for a Sentinel genesis roster.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

mod roster;
use super as genesis;
use super::super::multi_device;
use super::{
    GENESIS_VERSION, SentinelGenesisIssued, SentinelGenesisParticipant,
    SentinelGenesisParticipantResponse, SentinelGenesisPolicy, SentinelGenesisRequest,
    SentinelGenesisShareDelivery,
};
use crate::MemberLabelState;
use crate::VaultMember;
use crate::{
    AppKey, DeviceSigningPublicKey, MultiDeviceError, MultiDeviceResult, SentinelParticipantCount,
    SentinelThreshold, StoreId,
};
use crate::{
    BuildMembersRecordsRequest, CreateSentinelRootShareRecordsForRecipientsRequest,
    SentinelShareEnvelope,
};
use ed25519_dalek::{Signer, SigningKey};
use multi_device::VaultMetaRecord;
use roster::{CompletedGenesis, ParticipantLabel, Roster, Submission};

use super::payload::{SentinelPayloadClassification, SentinelPayloadHeader};

/// Public observations never construct a verified roster.
///
/// ```
/// use nook_auth2::{SentinelGenesisSession, SentinelGenesisParticipantResponse, StoreId};
/// use ed25519_dalek::SigningKey;
/// let issue = |session: SentinelGenesisSession, response: SentinelGenesisParticipantResponse,
///     signer: &SigningKey, store: &StoreId| -> anyhow::Result<_> {
///     Ok(session.collect(response)?.prepare(signer)?.issue(store)?)
/// };
/// ```
///
/// Collecting sessions cannot issue shares directly.
/// ```compile_fail,E0599
/// use nook_auth2::{SentinelGenesisSession, StoreId};
/// let issue = |session: SentinelGenesisSession, store: &StoreId| session.issue(store);
/// ```
///
/// Collection consumes the old roster.
/// ```compile_fail,E0382
/// use nook_auth2::{SentinelGenesisSession, SentinelGenesisParticipantResponse};
/// let collect = |session: SentinelGenesisSession, response: SentinelGenesisParticipantResponse| {
///     let next = session.collect(response);
///     session.request();
/// };
/// ```
///
/// Preparation consumes its source.
/// ```compile_fail,E0382
/// use nook_auth2::SentinelGenesisSession;
/// use ed25519_dalek::SigningKey;
/// let prepare = |session: SentinelGenesisSession, signer: &SigningKey| {
///     let ready = session.prepare(signer);
///     session.request();
/// };
/// ```
///
/// Public request data cannot construct a collecting capability.
/// ```compile_fail,E0451
/// use nook_auth2::{SentinelGenesisSession, SentinelGenesisRequest};
/// let forge = |session: SentinelGenesisSession, request: SentinelGenesisRequest| {
///     let _ = SentinelGenesisSession { request, ..session };
/// };
/// ```
///
/// ```compile_fail,E0594
/// use nook_auth2::SentinelGenesisSession;
/// let amend = |session: SentinelGenesisSession| {
///     session.request().signature = String::new();
/// };
/// ```
///
/// ```compile_fail,E0599
/// use nook_auth2::SentinelGenesisSession;
/// let duplicate = |session: SentinelGenesisSession| session.clone();
/// ```
///
/// ```compile_fail,E0277
/// use nook_auth2::SentinelGenesisSession;
/// let decode = |json: &str| serde_json::from_str::<SentinelGenesisSession>(json);
/// ```
#[derive(Debug)]
pub struct SentinelGenesisSession {
    request: SentinelGenesisRequest,
    participants: Roster,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SentinelGenesisReadiness {
    Collecting,
    Complete,
}

#[derive(Debug, thiserror::Error)]
#[error("{error}")]
pub struct SentinelGenesisRejection {
    session: Box<SentinelGenesisSession>,
    error: MultiDeviceError,
}
impl From<SentinelGenesisRejection> for (SentinelGenesisSession, MultiDeviceError) {
    fn from(rejected: SentinelGenesisRejection) -> Self {
        (*rejected.session, rejected.error)
    }
}

/// All configured participants have been admitted and the issuer is bound.
/// The signer is borrowed until issuance; no alternative signer is accepted.
///
/// Issuance consumes the prepared signer-bound capability.
/// ```compile_fail,E0382
/// use nook_auth2::{ReadySentinelGenesis, StoreId};
/// let issue = |ready: ReadySentinelGenesis<'_>, store: &StoreId| {
///     let first = ready.issue(store);
///     ready.issue(store);
/// };
/// ```
///
/// ```compile_fail,E0451
/// use nook_auth2::ReadySentinelGenesis;
/// use ed25519_dalek::SigningKey;
/// fn substitute<'a>(ready: ReadySentinelGenesis<'a>, signing_key: &'a SigningKey) {
///     let _ = ReadySentinelGenesis { signing_key, ..ready };
/// }
/// ```
///
/// ```compile_fail,E0061
/// use nook_auth2::{ReadySentinelGenesis, StoreId};
/// use ed25519_dalek::SigningKey;
/// let substitute = |ready: ReadySentinelGenesis<'_>, store: &StoreId, signer: &SigningKey| {
///     ready.issue(store, signer);
/// };
/// ```
///
/// ```compile_fail,E0599
/// use nook_auth2::ReadySentinelGenesis;
/// let duplicate = |ready: ReadySentinelGenesis<'_>| ready.clone();
/// ```
///
/// ```compile_fail,E0277
/// use nook_auth2::ReadySentinelGenesis;
/// let decode = |json: &str| serde_json::from_str::<ReadySentinelGenesis<'_>>(json);
/// ```
pub struct ReadySentinelGenesis<'signing> {
    session: CompletedGenesis,
    signing_key: &'signing SigningKey,
}

impl TryFrom<&str> for SentinelGenesisParticipantResponse {
    type Error = MultiDeviceError;

    fn try_from(payload: &str) -> MultiDeviceResult<Self> {
        let header = SentinelPayloadHeader::try_from(payload)?;
        match SentinelPayloadClassification::from(header) {
            SentinelPayloadClassification::PublicKeyAnnouncement => {
                Err(MultiDeviceError::StandaloneSentinelGenesisAnnouncementRejected)
            }
            SentinelPayloadClassification::ParticipantResponseCandidate => {
                serde_json::from_str(payload)
                    .map_err(crate::JsonInputError::from)
                    .map_err(crate::SentinelPayloadError::Json)
                    .map_err(MultiDeviceError::InvalidSentinelGenesisPayload)
            }
        }
    }
}

impl SentinelGenesisSession {
    pub fn start(
        identity: &AppKey,
        signing_key: &SigningKey,
        participant_count: SentinelParticipantCount,
        threshold: SentinelThreshold,
        label: String,
    ) -> MultiDeviceResult<Self> {
        let policy = SentinelGenesisPolicy {
            participant_count,
            threshold,
        };
        policy.validate()?;
        let session_id = crate::CompactToken::generate()?;
        let signing_public_key = DeviceSigningPublicKey::from(signing_key);
        let mut request = SentinelGenesisRequest {
            version: GENESIS_VERSION,
            session_id: session_id.clone(),
            policy,
            initiator_device_id: identity.app_id().clone(),
            initiator_signing_public_key: signing_public_key,
            signature: String::new(),
        };
        request.signature = hex::encode(signing_key.sign(&request.signing_bytes()?).to_bytes());
        let response = request
            .prepare_response(genesis::SentinelGenesisResponder {
                identity,
                signing_key,
                label,
            })
            .and_then(genesis::CheckedSentinelGenesisResponse::sign)?;
        let session = Self {
            request,
            participants: Roster::empty(),
        };
        session.collect(response).map_err(|rejected| {
            let (_, error) = <(_, _)>::from(rejected);
            error
        })
    }
    #[must_use]
    pub fn request(&self) -> &SentinelGenesisRequest {
        &self.request
    }
    fn reject(self, error: MultiDeviceError) -> SentinelGenesisRejection {
        SentinelGenesisRejection {
            session: Box::new(self),
            error,
        }
    }
    pub fn collect(
        self,
        response: SentinelGenesisParticipantResponse,
    ) -> Result<Self, SentinelGenesisRejection> {
        self.submit(Submission {
            response,
            label: ParticipantLabel::Signed,
        })
    }
    /// Verify signed keys before applying the owner's optional display label.
    pub fn collect_payload(
        self,
        payload: &str,
        label: &str,
    ) -> Result<Self, SentinelGenesisRejection> {
        let label = label.trim();
        if label.chars().count() > 80 {
            return Err(self.reject(MultiDeviceError::DeviceNameTooLong));
        }
        match SentinelGenesisParticipantResponse::try_from(payload) {
            Ok(response) => self.submit(Submission {
                response,
                label: match label {
                    "" => ParticipantLabel::Signed,
                    name => ParticipantLabel::Owner(name),
                },
            }),
            Err(error) => Err(self.reject(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture;
    impl Fixture {
        fn start(signer: &SigningKey) -> anyhow::Result<SentinelGenesisSession> {
            let identity = AppKey::generate();
            Ok(SentinelGenesisSession::start(
                &identity,
                signer,
                2.into(),
                2.into(),
                "Owner".to_owned(),
            )?)
        }
        fn response(
            session: &SentinelGenesisSession,
        ) -> anyhow::Result<SentinelGenesisParticipantResponse> {
            let identity = AppKey::generate();
            Ok(session
                .request()
                .prepare_response(genesis::SentinelGenesisResponder {
                    identity: &identity,
                    signing_key: &SigningKey::from_bytes(&[3; 32]),
                    label: "Peer".to_owned(),
                })
                .and_then(genesis::CheckedSentinelGenesisResponse::sign)?)
        }
    }
    #[test]
    fn preparation_preserves_error_precedence_and_rejected_roster() -> anyhow::Result<()> {
        let signer = SigningKey::from_bytes(&[1; 32]);
        let wrong = SigningKey::from_bytes(&[2; 32]);
        let session = Fixture::start(&signer)?;
        let request = session.request().clone();
        let rejected = session
            .prepare(&wrong)
            .err()
            .ok_or_else(|| anyhow::anyhow!("incomplete roster admitted"))?;
        let (session, error) = <(_, _)>::from(rejected);
        assert!(matches!(
            error,
            MultiDeviceError::SentinelGenesisIncomplete { .. }
        ));
        assert_eq!(session.request(), &request);
        let response = Fixture::response(&session)?;
        let session = session.collect(response)?;
        let rejected = session
            .prepare(&wrong)
            .err()
            .ok_or_else(|| anyhow::anyhow!("wrong signer admitted"))?;
        let (session, error) = <(_, _)>::from(rejected);
        assert!(matches!(
            error,
            MultiDeviceError::InvalidSentinelGenesisSignature(_)
        ));
        assert_eq!(session.participants().len(), 2);
        let ready = session.prepare(&signer)?;
        let issued = ready.issue(&StoreId::parse("store_AAAAAAAAAAA")?)?;
        assert_eq!(issued.deliveries.len(), 2);
        Ok(())
    }
    #[test]
    fn invalid_payload_labels_and_full_rosters_retain_the_unique_owner() -> anyhow::Result<()> {
        let signer = SigningKey::from_bytes(&[1; 32]);
        let mut session = Fixture::start(&signer)?;
        for (payload, label) in [
            ("invalid-json", String::new()),
            ("invalid-json", "x".repeat(81)),
        ] {
            let rejected = session
                .collect_payload(payload, &label)
                .err()
                .ok_or_else(|| anyhow::anyhow!("invalid payload admitted"))?;
            let (retained, error) = <(_, _)>::from(rejected);
            if label.is_empty() {
                assert!(matches!(
                    error,
                    MultiDeviceError::InvalidSentinelGenesisPayload(_)
                ));
            } else {
                assert!(matches!(error, MultiDeviceError::DeviceNameTooLong));
            }
            assert_eq!(retained.participants().len(), 1);
            session = retained;
        }
        let payload = serde_json::to_string(&Fixture::response(&session)?)?;
        let session = session.collect_payload(&payload, " ")?;
        assert_eq!(
            session
                .participants()
                .get(1)
                .ok_or_else(|| anyhow::anyhow!("peer participant must be collected"))?
                .label,
            "Peer"
        );
        // Distinct signing key too: capacity rejection must follow uniqueness checks.
        let identity = AppKey::generate();
        let extra = session
            .request()
            .prepare_response(genesis::SentinelGenesisResponder {
                identity: &identity,
                signing_key: &SigningKey::from_bytes(&[4; 32]),
                label: "Extra".to_owned(),
            })
            .and_then(genesis::CheckedSentinelGenesisResponse::sign)?;
        let (session, error) = session
            .collect(extra)
            .err()
            .map(<(_, _)>::from)
            .ok_or_else(|| anyhow::anyhow!("full roster admitted participant"))?;
        assert!(matches!(error, MultiDeviceError::SentinelGenesisRosterFull));
        assert_eq!(session.participants().len(), 2);
        Ok(())
    }
}
