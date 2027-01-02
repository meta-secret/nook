//! Session-bound, provider-independent Sentinel quorum unlock.
//!
//! Opened SLIP-0039 mnemonics exist only inside Rust while a participant
//! creates a response and while the requester finalizes a quorum. The public
//! protocol types expose only signed metadata and age-encrypted ciphertext.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

mod response;

pub use response::CheckedSentinelUnlockRequest;

use super::multi_device::{AppKey, OpenedSentinelShare, SentinelKeyReconstruction, VaultKeys};
use crate::{
    AgeArmoredCiphertext, AppId, CompactToken, DevicePublicKey, DeviceSigningPublicKey,
    MultiDeviceError, MultiDeviceResult, StoreId, StoredSecretRecord,
};
use crate::{SentinelParticipantCount, SentinelShareCount, SentinelShareIndex, SentinelThreshold};
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32")]
pub struct SentinelUnlockVersion(u32);

impl SentinelUnlockVersion {
    pub const CURRENT: Self = Self(1);
}

impl From<SentinelUnlockVersion> for u32 {
    fn from(value: SentinelUnlockVersion) -> Self {
        value.0
    }
}

impl TryFrom<u32> for SentinelUnlockVersion {
    type Error = crate::UnsupportedProtocolVersion;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::CURRENT),
            _ => Err(crate::UnsupportedProtocolVersion::SentinelUnlock),
        }
    }
}

const UNLOCK_VERSION: SentinelUnlockVersion = SentinelUnlockVersion::CURRENT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentinelUnlockPolicy {
    pub threshold: SentinelThreshold,
    pub required_participants: SentinelParticipantCount,
}

impl SentinelUnlockPolicy {
    pub fn validate(self) -> MultiDeviceResult<()> {
        if !self.threshold.is_valid_for(self.required_participants)
            || !self.required_participants.is_supported_quorum()
        {
            return Err(MultiDeviceError::InvalidSentinelThreshold(
                crate::SentinelThresholdError::Policy,
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentinelUnlockRequest {
    pub version: SentinelUnlockVersion,
    pub session_id: CompactToken,
    pub store_id: StoreId,
    pub policy: SentinelUnlockPolicy,
    pub requester_device_id: AppId,
    pub requester_encryption_public_key: DevicePublicKey,
    pub requester_signing_public_key: DeviceSigningPublicKey,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentinelUnlockResponse {
    pub version: SentinelUnlockVersion,
    pub session_id: CompactToken,
    pub store_id: StoreId,
    pub policy: SentinelUnlockPolicy,
    pub participant_device_id: AppId,
    pub participant_signing_public_key: DeviceSigningPublicKey,
    pub share_index: SentinelShareIndex,
    pub ciphertext: AgeArmoredCiphertext,
    pub signature: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentinelUnlockStatus {
    pub collected: SentinelShareCount,
    pub threshold: SentinelThreshold,
    pub readiness: SentinelUnlockReadiness,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SentinelUnlockReadiness {
    Collecting,
    Ready,
}

/// Public session state contains only encrypted vault rows and opaque signed
/// responses. It deliberately stores neither a requester private key nor an
/// opened mnemonic contribution.
/// Collection and quorum admission return ownership on rejection:
///
/// ```
/// use nook_auth2::{SentinelUnlockSession, SentinelUnlockResponse, AppKey,
///     MultiDeviceResult, VaultKeys, StoreId, SentinelUnlockPolicy};
/// let complete = |session: SentinelUnlockSession, response: SentinelUnlockResponse,
///     identity: &AppKey, store_id: &StoreId, policy: SentinelUnlockPolicy| -> MultiDeviceResult<VaultKeys> {
///     let session = session.collect(response).map_err(|rejected| {
///         let (_, error) = <(_, _)>::from(rejected);
///         error
///     })?;
///     let quorum = session.into_quorum(identity).map_err(|rejected| {
///         let (_, error) = <(_, _)>::from(rejected);
///         error
///     })?;
///     quorum.check_context(store_id, policy)?.finalize()
/// };
/// ```
///
/// Collecting sessions cannot finalize or duplicate themselves.
///
/// ```compile_fail,E0599
/// use nook_auth2::SentinelUnlockSession;
/// let premature = |session: SentinelUnlockSession| session.finalize();
/// ```
///
/// ```compile_fail,E0599
/// use nook_auth2::SentinelUnlockSession;
/// let duplicate = |session: SentinelUnlockSession| session.clone();
/// ```
///
/// ```compile_fail,E0277
/// use nook_auth2::SentinelUnlockSession;
/// let decode = |json: &str| serde_json::from_str::<SentinelUnlockSession>(json);
/// ```
///
/// ```compile_fail,E0382
/// use nook_auth2::{SentinelUnlockSession, SentinelUnlockResponse};
/// let reuse = |session: SentinelUnlockSession, response: SentinelUnlockResponse| {
///     let successor = session.collect(response);
///     session.request()
/// };
/// ```
pub struct SentinelUnlockSession {
    request: SentinelUnlockRequest,
    records: Vec<StoredSecretRecord>,
    responses: Vec<SentinelUnlockResponse>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SentinelUnlockContribution {
    version: SentinelUnlockVersion,
    session_id: CompactToken,
    store_id: StoreId,
    policy: SentinelUnlockPolicy,
    participant_device_id: AppId,
    participant_signing_public_key: DeviceSigningPublicKey,
    opened_share: OpenedSentinelShare,
}

/// Rejected collection or quorum admission retains the sole collecting session.
pub struct SentinelUnlockRejection {
    session: Box<SentinelUnlockSession>,
    error: MultiDeviceError,
}

impl From<SentinelUnlockRejection> for (SentinelUnlockSession, MultiDeviceError) {
    fn from(rejected: SentinelUnlockRejection) -> Self {
        (*rejected.session, rejected.error)
    }
}

/// A quorum awaiting binding to the live vault context before key reconstruction.
///
/// ```compile_fail,E0599
/// use nook_auth2::SentinelUnlockQuorum;
/// let premature = |quorum: SentinelUnlockQuorum<'_>| quorum.finalize();
/// ```
///
/// ```compile_fail,E0277
/// use nook_auth2::SentinelUnlockQuorum;
/// let decode = |json: &str| serde_json::from_str::<SentinelUnlockQuorum<'_>>(json);
/// ```
pub struct SentinelUnlockQuorum<'a> {
    session: SentinelUnlockSession,
    requester_identity: &'a AppKey,
}

impl SentinelUnlockSession {
    pub fn start(
        store_id: StoreId,
        policy: SentinelUnlockPolicy,
        records: &[StoredSecretRecord],
        requester_identity: &AppKey,
        requester_signing_key: &SigningKey,
    ) -> MultiDeviceResult<SentinelUnlockSession> {
        policy.validate()?;
        let mut request = SentinelUnlockRequest {
            version: UNLOCK_VERSION,
            session_id: CompactToken::generate()?,
            store_id,
            policy,
            requester_device_id: requester_identity.app_id().clone(),
            requester_encryption_public_key: requester_identity.public_key(),
            requester_signing_public_key: DeviceSigningPublicKey::from(requester_signing_key),
            signature: String::new(),
        };
        request.signature = hex::encode(
            requester_signing_key
                .sign(&request.signing_bytes()?)
                .to_bytes(),
        );
        request.validate()?;
        Ok(SentinelUnlockSession {
            request,
            records: records.to_vec(),
            responses: Vec::new(),
        })
    }
    #[must_use]
    pub fn request(&self) -> SentinelUnlockRequest {
        self.request.clone()
    }

    /// Validate an opaque contribution before retaining it; do not open shares.
    pub fn collect(
        mut self,
        response: SentinelUnlockResponse,
    ) -> Result<Self, SentinelUnlockRejection> {
        match self.validate_response(&response) {
            Ok(()) => {
                self.responses.push(response);
                Ok(self)
            }
            Err(error) => Err(SentinelUnlockRejection {
                session: Box::new(self),
                error,
            }),
        }
    }

    fn validate_response(&self, response: &SentinelUnlockResponse) -> MultiDeviceResult<()> {
        self.request.validate()?;
        response.validate_binding(&self.request)?;
        response.verify_signature()?;
        if self.responses.iter().any(|existing| {
            existing.participant_device_id == response.participant_device_id
                || existing.participant_signing_public_key
                    == response.participant_signing_public_key
                || existing.share_index == response.share_index
        }) {
            Err(MultiDeviceError::DuplicateSentinelUnlockParticipant {
                device_id: response.participant_device_id.to_string(),
            })
        } else {
            Ok(())
        }
    }

    pub fn into_quorum(
        self,
        requester_identity: &AppKey,
    ) -> Result<SentinelUnlockQuorum<'_>, SentinelUnlockRejection> {
        match self.validate_quorum_identity(requester_identity) {
            Ok(()) => Ok(SentinelUnlockQuorum {
                session: self,
                requester_identity,
            }),
            Err(error) => Err(SentinelUnlockRejection {
                session: Box::new(self),
                error,
            }),
        }
    }

    fn validate_quorum_identity(&self, requester_identity: &AppKey) -> MultiDeviceResult<()> {
        self.request.validate()?;
        if requester_identity.app_id() != &self.request.requester_device_id
            || requester_identity.public_key() != self.request.requester_encryption_public_key
        {
            Err(MultiDeviceError::SentinelUnlockRecipientMismatch)
        } else if self.responses.len() < usize::from(u8::from(self.request.policy.threshold)) {
            Err(MultiDeviceError::NotEnoughSentinelShares {
                threshold: self.request.policy.threshold,
                available: self.responses.len().into(),
            })
        } else {
            Ok(())
        }
    }
    #[must_use]
    pub fn status(&self) -> SentinelUnlockStatus {
        let collected = self.responses.len().into();
        SentinelUnlockStatus {
            collected,
            threshold: self.request.policy.threshold,
            readiness: if self.responses.len()
                >= usize::from(u8::from(self.request.policy.threshold))
            {
                SentinelUnlockReadiness::Ready
            } else {
                SentinelUnlockReadiness::Collecting
            },
        }
    }
}

impl<'a> SentinelUnlockQuorum<'a> {
    pub fn check_context(
        self,
        store_id: &StoreId,
        policy: SentinelUnlockPolicy,
    ) -> MultiDeviceResult<ContextBoundSentinelUnlock<'a>> {
        if &self.session.request.store_id != store_id || self.session.request.policy != policy {
            Err(MultiDeviceError::InvalidSentinelUnlockSession)
        } else {
            Ok(ContextBoundSentinelUnlock { quorum: self })
        }
    }
}

/// Context-admitted, single-use reconstruction capability. No public constructor,
/// clone or deserializer can skip quorum and live-context admission.
///
/// ```compile_fail,E0382
/// use nook_auth2::{ContextBoundSentinelUnlock, MultiDeviceResult, VaultKeys};
/// let twice = |ready: ContextBoundSentinelUnlock<'_>| -> MultiDeviceResult<VaultKeys> {
///     ready.finalize()?;
///     ready.finalize()
/// };
/// ```
///
/// ```compile_fail,E0451
/// use nook_auth2::{ContextBoundSentinelUnlock, SentinelUnlockQuorum};
/// let forge = |quorum: SentinelUnlockQuorum<'_>| ContextBoundSentinelUnlock { quorum };
/// ```
pub struct ContextBoundSentinelUnlock<'a> {
    quorum: SentinelUnlockQuorum<'a>,
}

impl ContextBoundSentinelUnlock<'_> {
    pub fn finalize(self) -> MultiDeviceResult<VaultKeys> {
        let quorum = self.quorum;
        quorum
            .session
            .validate_quorum_identity(quorum.requester_identity)?;
        let SentinelUnlockQuorum {
            session,
            requester_identity,
        } = quorum;
        let SentinelUnlockSession {
            request,
            records,
            responses,
        } = session;
        let mut opened = Vec::with_capacity(responses.len());
        let mut device_ids = BTreeSet::new();
        let mut share_indices = BTreeSet::new();
        for response in &responses {
            response.validate_binding(&request)?;
            response.verify_signature()?;
            let plaintext = requester_identity.open_utf8(&response.ciphertext)?;
            let contribution: SentinelUnlockContribution = serde_json::from_str(plaintext.as_str())
                .map_err(crate::JsonInputError::from)
                .map_err(crate::SentinelPayloadError::Json)
                .map_err(MultiDeviceError::InvalidSentinelUnlockPayload)?;
            if contribution.version != response.version
                || contribution.session_id != response.session_id
                || contribution.store_id != response.store_id
                || contribution.policy != response.policy
                || contribution.participant_device_id != response.participant_device_id
                || contribution.participant_signing_public_key
                    != response.participant_signing_public_key
                || contribution.opened_share.device_id != response.participant_device_id.as_str()
                || contribution.opened_share.share_index != response.share_index
                || contribution.opened_share.threshold != response.policy.threshold
                || contribution.opened_share.required_participants
                    != response.policy.required_participants
                || !device_ids.insert(contribution.participant_device_id.clone())
                || !share_indices.insert(contribution.opened_share.share_index)
            {
                return Err(MultiDeviceError::InvalidSentinelUnlockPayload(
                    crate::SentinelPayloadError::Invalid,
                ));
            }
            opened.push(contribution.opened_share);
        }
        SentinelKeyReconstruction::from_opened(&records, &opened).reconstruct()
    }
}

impl SentinelUnlockRequest {
    fn validate(&self) -> MultiDeviceResult<()> {
        self.policy.validate()?;
        if self.version != UNLOCK_VERSION
            || self.requester_signing_public_key.is_empty()
            || self.requester_encryption_public_key.try_app_id()? != self.requester_device_id
        {
            return Err(MultiDeviceError::InvalidSentinelUnlockSession);
        }
        self.requester_signing_public_key.verify_signature(
            &self.signature,
            &self.signing_bytes()?,
            MultiDeviceError::InvalidSentinelUnlockSignature,
        )
    }
    fn signing_bytes(&self) -> MultiDeviceResult<Vec<u8>> {
        serde_json::to_vec(&(
            self.version,
            &self.session_id,
            &self.store_id,
            self.policy,
            &self.requester_device_id,
            &self.requester_encryption_public_key,
            &self.requester_signing_public_key,
        ))
        .map_err(crate::SentinelPayloadError::Serialize)
        .map_err(MultiDeviceError::InvalidSentinelUnlockPayload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CreateSentinelRootShareRecordsForRecipientsRequest, SentinelShareEnvelope,
        SentinelShareOpening,
    };

    struct Fixture {
        keys: VaultKeys,
        records: Vec<StoredSecretRecord>,
        participants: Vec<AppKey>,
        requester: AppKey,
        requester_signing: SigningKey,
        store_id: StoreId,
        policy: SentinelUnlockPolicy,
    }

    #[test]
    fn sentinel_unlock_version_validates_serde_input() -> anyhow::Result<()> {
        assert_eq!(
            serde_json::from_str::<SentinelUnlockVersion>("1")?,
            SentinelUnlockVersion::CURRENT
        );
        assert!(serde_json::from_str::<SentinelUnlockVersion>("2").is_err());
        assert_eq!(
            SentinelUnlockVersion::try_from(2),
            Err(crate::UnsupportedProtocolVersion::SentinelUnlock)
        );
        assert!(serde_json::from_str::<SentinelUnlockVersion>("4294967296").is_err());
        Ok(())
    }
    #[test]
    fn signed_two_of_three_responses_unlock_without_exposing_mnemonics() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let mut session = fixture.session()?;
        let request = session.request();
        let first = fixture.response(&request, 0)?;
        let second = fixture.response(&request, 1)?;
        let participant = fixture
            .participants
            .first()
            .ok_or_else(|| anyhow::anyhow!("fixture must contain its first participant"))?;
        let local_plaintext = SentinelShareOpening::new(&fixture.records, participant).open()?;
        assert!(!serde_json::to_string(&first)?.contains(local_plaintext.share.as_str()));
        session = Fixture::collect(session, first)?;
        assert_eq!(
            session.status(),
            SentinelUnlockStatus {
                collected: 1.into(),
                threshold: 2.into(),
                readiness: SentinelUnlockReadiness::Collecting,
            }
        );
        session = Fixture::collect(session, second)?;
        assert_eq!(session.status().readiness, SentinelUnlockReadiness::Ready);
        assert_eq!(
            session
                .into_quorum(&fixture.requester)
                .map_err(|rejected| {
                    let (_, error) = <(_, _)>::from(rejected);
                    error
                })?
                .check_context(&fixture.store_id, fixture.policy)?
                .finalize()?,
            fixture.keys
        );
        Ok(())
    }

    #[test]
    fn below_quorum_and_wrong_requester_are_rejected() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let session = fixture.session()?;
        let request = session.request();
        let session = Fixture::collect(session, fixture.response(&request, 0)?)?;
        let before = session.status();
        let rejected = session
            .into_quorum(&fixture.requester)
            .err()
            .ok_or_else(|| anyhow::anyhow!("incomplete quorum must reject"))?;
        let (session, error) = <(_, _)>::from(rejected);
        assert!(matches!(
            error,
            MultiDeviceError::NotEnoughSentinelShares { .. }
        ));
        assert_eq!(session.status(), before);
        let wrong = AppKey::generate();
        let rejected = session
            .into_quorum(&wrong)
            .err()
            .ok_or_else(|| anyhow::anyhow!("wrong requester must reject"))?;
        let (session, error) = <(_, _)>::from(rejected);
        assert!(matches!(
            error,
            MultiDeviceError::SentinelUnlockRecipientMismatch
        ));
        assert_eq!(session.status(), before);
        let session = Fixture::collect(session, fixture.response(&request, 1)?)?;
        assert_eq!(
            session
                .into_quorum(&fixture.requester)
                .map_err(|rejected| {
                    let (_, error) = <(_, _)>::from(rejected);
                    error
                })?
                .check_context(&fixture.store_id, fixture.policy)?
                .finalize()?,
            fixture.keys
        );
        Ok(())
    }

    #[test]
    fn duplicate_device_and_share_index_are_rejected() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let mut session = fixture.session()?;
        let request = session.request();
        let first = fixture.response(&request, 0)?;
        let duplicate_index = first.share_index;
        session = Fixture::collect(session, first.clone())?;
        let before = session.status();
        let (retained, error) = Fixture::rejected_collection(session, first)?;
        session = retained;
        assert!(matches!(
            error,
            MultiDeviceError::DuplicateSentinelUnlockParticipant { .. }
        ));
        assert_eq!(session.status(), before);

        let mut second = fixture.response(&request, 1)?;
        second.share_index = duplicate_index;
        second.signature = hex::encode(
            Fixture::signing_key(2)
                .sign(&second.signing_bytes()?)
                .to_bytes(),
        );
        let (session, error) = Fixture::rejected_collection(session, second)?;
        assert!(matches!(
            error,
            MultiDeviceError::DuplicateSentinelUnlockParticipant { .. }
        ));
        assert_eq!(session.status(), before);
        Ok(())
    }

    #[test]
    fn duplicate_signing_key_retains_the_collecting_session() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let session = fixture.session()?;
        let request = session.request();
        let session = Fixture::collect(session, fixture.response(&request, 0)?)?;
        let response = request
            .check(&DeviceSigningPublicKey::from(&fixture.requester_signing))?
            .respond(
                &fixture.records,
                fixture.participants.get(1).ok_or_else(|| {
                    anyhow::anyhow!("fixture must contain its second participant")
                })?,
                &Fixture::signing_key(1),
            )?;
        let before = session.status();
        let (session, error) = Fixture::rejected_collection(session, response)?;
        assert!(matches!(
            error,
            MultiDeviceError::DuplicateSentinelUnlockParticipant { .. }
        ));
        assert_eq!(session.status(), before);
        Ok(())
    }

    #[test]
    fn tampered_request_response_and_wrong_session_are_rejected() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let first_session = fixture.session()?;
        let first_request = first_session.request();
        let mut tampered_request = first_request.clone();
        tampered_request.policy.threshold = 3.into();
        assert!(matches!(
            tampered_request.check(&DeviceSigningPublicKey::from(&fixture.requester_signing)),
            Err(MultiDeviceError::InvalidSentinelUnlockSignature(_))
        ));

        let response = fixture.response(&first_request, 0)?;
        let second_session = fixture.session()?;
        let wrong_session = second_session;
        let (wrong_session, error) = Fixture::rejected_collection(wrong_session, response.clone())?;
        assert!(matches!(
            error,
            MultiDeviceError::InvalidSentinelUnlockSession
        ));
        assert_eq!(usize::from(wrong_session.status().collected), 0);

        let mut tampered_response = response;
        tampered_response.share_index = 2.into();
        let (first_session, error) =
            Fixture::rejected_collection(first_session, tampered_response)?;
        assert!(matches!(
            error,
            MultiDeviceError::InvalidSentinelUnlockSignature(_)
        ));
        assert_eq!(usize::from(first_session.status().collected), 0);
        Ok(())
    }

    #[test]
    fn unenrolled_requester_receives_no_unlock_response() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let unknown_identity = AppKey::generate();
        let unknown_signing = Fixture::signing_key(91);
        let session = SentinelUnlockSession::start(
            fixture.store_id.clone(),
            fixture.policy,
            &fixture.records,
            &unknown_identity,
            &unknown_signing,
        )?;
        let request = session.request();

        assert!(matches!(
            request.check(&DeviceSigningPublicKey::from(&fixture.requester_signing)),
            Err(MultiDeviceError::InvalidSentinelUnlockPayload(_))
        ));
        Ok(())
    }
    #[test]
    fn checking_preserves_policy_then_signature_then_expected_key_precedence() -> anyhow::Result<()>
    {
        let fixture = Fixture::new()?;
        let request = fixture.session()?.request();
        let wrong_key = DeviceSigningPublicKey::from(&Fixture::signing_key(92));
        let mut invalid_policy = request.clone();
        invalid_policy.policy.threshold = 1.into();
        assert!(matches!(
            invalid_policy.check(&wrong_key),
            Err(MultiDeviceError::InvalidSentinelThreshold(_))
        ));
        let mut invalid_signature = request.clone();
        invalid_signature.signature = "00".to_owned();
        assert!(matches!(
            invalid_signature.check(&wrong_key),
            Err(MultiDeviceError::InvalidSentinelUnlockSignature(_))
        ));
        assert!(matches!(
            request.check(&wrong_key),
            Err(MultiDeviceError::InvalidSentinelUnlockPayload(_))
        ));
        Ok(())
    }

    #[test]
    fn checked_response_still_requires_the_participants_local_share() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let request = fixture.session()?.request();
        let checked = request.check(&DeviceSigningPublicKey::from(&fixture.requester_signing))?;
        let stranger = AppKey::generate();
        assert!(
            matches!(checked.respond(&fixture.records, &stranger, &Fixture::signing_key(93)),
            Err(MultiDeviceError::SentinelShareNotFound { device_id }) if device_id == stranger.app_id().as_str())
        );
        Ok(())
    }

    #[test]
    fn checked_response_rejects_a_signed_policy_that_does_not_match_the_share() -> anyhow::Result<()>
    {
        let fixture = Fixture::new()?;
        let session = SentinelUnlockSession::start(
            fixture.store_id.clone(),
            SentinelUnlockPolicy {
                threshold: 3.into(),
                required_participants: 3.into(),
            },
            &fixture.records,
            &fixture.requester,
            &fixture.requester_signing,
        )?;
        let checked = session
            .request()
            .check(&DeviceSigningPublicKey::from(&fixture.requester_signing))?;
        assert!(matches!(
            checked.respond(
                &fixture.records,
                fixture
                    .participants
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("fixture must contain its first participant"))?,
                &Fixture::signing_key(1)
            ),
            Err(MultiDeviceError::InvalidSentinelUnlockPayload(_))
        ));
        Ok(())
    }

    #[test]
    fn every_alternative_quorum_reconstructs_and_context_is_bound() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        for pair in [[0, 1], [0, 2], [1, 2]] {
            let mut session = fixture.session()?;
            let request = session.request();
            for index in pair {
                session = Fixture::collect(session, fixture.response(&request, index)?)?;
            }
            let quorum = session
                .into_quorum(&fixture.requester)
                .map_err(|rejected| {
                    let (_, error) = <(_, _)>::from(rejected);
                    error
                })?;
            assert_eq!(
                quorum
                    .check_context(&fixture.store_id, fixture.policy)?
                    .finalize()?,
                fixture.keys
            );
        }
        Ok(())
    }

    #[test]
    fn context_admission_rejects_wrong_store_and_policy() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        for (store_id, policy) in [
            (StoreId::parse("store_BBBBBBBBBBB")?, fixture.policy),
            (
                fixture.store_id.clone(),
                SentinelUnlockPolicy {
                    threshold: 3.into(),
                    ..fixture.policy
                },
            ),
        ] {
            let mut session = fixture.session()?;
            let request = session.request();
            for index in [0, 1] {
                session = Fixture::collect(session, fixture.response(&request, index)?)?;
            }
            let quorum = session
                .into_quorum(&fixture.requester)
                .map_err(|rejected| {
                    let (_, error) = <(_, _)>::from(rejected);
                    error
                })?;
            assert!(matches!(
                quorum.check_context(&store_id, policy),
                Err(MultiDeviceError::InvalidSentinelUnlockSession)
            ));
        }
        Ok(())
    }

    #[test]
    fn signed_but_invalid_ciphertext_fails_only_at_terminal_finalization() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let mut session = fixture.session()?;
        let request = session.request();
        let mut response = fixture.response(&request, 0)?;
        response.ciphertext = AgeArmoredCiphertext::from_trusted("invalid".to_owned());
        response.signature = hex::encode(
            Fixture::signing_key(1)
                .sign(&response.signing_bytes()?)
                .to_bytes(),
        );
        session = Fixture::collect(session, response)?;
        session = Fixture::collect(session, fixture.response(&request, 1)?)?;
        let quorum = session
            .into_quorum(&fixture.requester)
            .map_err(|rejected| {
                let (_, error) = <(_, _)>::from(rejected);
                error
            })?;
        assert!(
            quorum
                .check_context(&fixture.store_id, fixture.policy)?
                .finalize()
                .is_err()
        );
        Ok(())
    }

    impl Fixture {
        fn collect(
            session: SentinelUnlockSession,
            response: SentinelUnlockResponse,
        ) -> anyhow::Result<SentinelUnlockSession> {
            session.collect(response).map_err(|rejected| {
                let (_, error) = <(_, _)>::from(rejected);
                error.into()
            })
        }

        fn rejected_collection(
            session: SentinelUnlockSession,
            response: SentinelUnlockResponse,
        ) -> anyhow::Result<(SentinelUnlockSession, MultiDeviceError)> {
            session
                .collect(response)
                .err()
                .map(Into::into)
                .ok_or_else(|| anyhow::anyhow!("invalid contribution must reject"))
        }

        fn signing_key(fill: u8) -> SigningKey {
            SigningKey::from_bytes(&[fill; 32])
        }

        fn new() -> anyhow::Result<Fixture> {
            let participants = (0..3).map(|_| AppKey::generate()).collect::<Vec<_>>();
            let recipients = participants
                .iter()
                .map(|identity| (identity.app_id().clone(), identity.public_key()))
                .collect::<Vec<_>>();
            let (keys, records) =
                SentinelShareEnvelope::create_sentinel_root_share_records_for_recipients(
                    CreateSentinelRootShareRecordsForRecipientsRequest {
                        recipients: &recipients,
                        threshold: 2.into(),
                    },
                )?;
            let requester = participants
                .get(2)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("fixture must contain its requester"))?;
            Ok(Fixture {
                keys,
                records,
                participants,
                requester,
                requester_signing: Self::signing_key(90),
                store_id: StoreId::parse("store_AAAAAAAAAAA")?,
                policy: SentinelUnlockPolicy {
                    threshold: 2.into(),
                    required_participants: 3.into(),
                },
            })
        }

        fn session(&self) -> anyhow::Result<SentinelUnlockSession> {
            Ok(SentinelUnlockSession::start(
                self.store_id.clone(),
                self.policy,
                &self.records,
                &self.requester,
                &self.requester_signing,
            )?)
        }

        fn response(
            &self,
            request: &SentinelUnlockRequest,
            index: usize,
        ) -> anyhow::Result<SentinelUnlockResponse> {
            Ok(request
                .clone()
                .check(&DeviceSigningPublicKey::from(&self.requester_signing))?
                .respond(
                    &self.records,
                    self.participants.get(index).ok_or_else(|| {
                        anyhow::anyhow!("participant index must be in the fixture")
                    })?,
                    &Self::signing_key(u8::try_from(index + 1)?),
                )?)
        }
    }
}
