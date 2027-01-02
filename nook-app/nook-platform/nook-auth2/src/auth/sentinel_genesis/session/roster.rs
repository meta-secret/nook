//! Only this module appends verified participants. A full roster has no append
//! operation, and only a full roster can enter signer-bound issuance.
use super::{
    BuildMembersRecordsRequest, CreateSentinelRootShareRecordsForRecipientsRequest,
    DeviceSigningPublicKey, GENESIS_VERSION, MemberLabelState, MultiDeviceError, MultiDeviceResult,
    ReadySentinelGenesis, SentinelGenesisIssued, SentinelGenesisParticipant,
    SentinelGenesisParticipantResponse, SentinelGenesisReadiness, SentinelGenesisRejection,
    SentinelGenesisSession, SentinelGenesisShareDelivery, SentinelParticipantCount,
    SentinelShareEnvelope, Signer, SigningKey, StoreId, VaultMember, VaultMetaRecord,
};

#[derive(Debug)]
pub(super) enum Roster {
    Collecting(OpenRoster),
    Full(FullRoster),
}

#[derive(Debug)]
pub(super) struct OpenRoster {
    available: SentinelParticipantCount,
    participants: Vec<SentinelGenesisParticipant>,
}

#[derive(Debug)]
pub(super) struct FullRoster(Vec<SentinelGenesisParticipant>);

pub(super) struct Submission<'a> {
    pub(super) response: SentinelGenesisParticipantResponse,
    pub(super) label: ParticipantLabel<'a>,
}

pub(super) enum ParticipantLabel<'a> {
    Signed,
    Owner(&'a str),
}

impl Roster {
    pub(super) fn empty() -> Self {
        Self::Collecting(OpenRoster {
            available: 0.into(),
            participants: Vec::new(),
        })
    }
}

impl SentinelGenesisSession {
    #[must_use]
    pub fn participants(&self) -> &[SentinelGenesisParticipant] {
        match &self.participants {
            Roster::Collecting(open) => &open.participants,
            Roster::Full(FullRoster(participants)) => participants,
        }
    }

    #[must_use]
    pub fn readiness(&self) -> SentinelGenesisReadiness {
        match &self.participants {
            Roster::Collecting(_) => SentinelGenesisReadiness::Collecting,
            Roster::Full(_) => SentinelGenesisReadiness::Complete,
        }
    }

    fn verify(
        &self,
        response: SentinelGenesisParticipantResponse,
    ) -> MultiDeviceResult<SentinelGenesisParticipant> {
        self.request.validate()?;
        if response.version != GENESIS_VERSION || response.session_id != self.request.session_id {
            return Err(MultiDeviceError::InvalidSentinelGenesisSession);
        }
        response.participant.validate_for(&response.session_id)?;
        response.verify_signature()?;
        let participant = response.participant;
        if self.participants().iter().any(|existing| {
            existing.device_id == participant.device_id
                || existing.encryption_public_key == participant.encryption_public_key
                || existing.signing_public_key == participant.signing_public_key
        }) {
            return Err(MultiDeviceError::DuplicateSentinelGenesisParticipant {
                device_id: participant.device_id,
            });
        }
        Ok(participant)
    }

    pub(super) fn submit(
        self,
        submission: Submission<'_>,
    ) -> Result<Self, SentinelGenesisRejection> {
        let mut participant = match self.verify(submission.response) {
            Ok(verified) => verified,
            Err(error) => return Err(self.reject(error)),
        };
        let Roster::Collecting(mut open) = self.participants else {
            return Err(self.reject(MultiDeviceError::SentinelGenesisRosterFull));
        };
        let available = match SentinelParticipantCount::try_from(open.participants.len() + 1) {
            Ok(available) => available,
            Err(error) => {
                return Err(Self {
                    request: self.request,
                    participants: Roster::Collecting(open),
                }
                .reject(MultiDeviceError::SentinelParticipantCountOverflow(error)));
            }
        };
        if let ParticipantLabel::Owner(label) = submission.label {
            label.clone_into(&mut participant.label);
        }
        open.participants.push(participant);
        let participants = match available {
            count if count == self.request.policy.participant_count => {
                Roster::Full(FullRoster(open.participants))
            }
            available => Roster::Collecting(OpenRoster {
                available,
                participants: open.participants,
            }),
        };
        Ok(Self {
            request: self.request,
            participants,
        })
    }

    pub fn prepare(
        self,
        signing_key: &SigningKey,
    ) -> Result<ReadySentinelGenesis<'_>, SentinelGenesisRejection> {
        match self.participants {
            Roster::Collecting(ref open) => {
                let error = MultiDeviceError::SentinelGenesisIncomplete {
                    required: self.request.policy.participant_count,
                    available: open.available,
                };
                Err(self.reject(error))
            }
            Roster::Full(FullRoster(participants)) => CompletedGenesis {
                request: self.request,
                participants,
            }
            .bind(signing_key),
        }
    }
}

pub(super) struct CompletedGenesis {
    request: super::SentinelGenesisRequest,
    participants: Vec<SentinelGenesisParticipant>,
}

impl CompletedGenesis {
    fn bind(
        self,
        signing_key: &SigningKey,
    ) -> Result<ReadySentinelGenesis<'_>, SentinelGenesisRejection> {
        match self.validate_issuer(signing_key) {
            Ok(()) => Ok(ReadySentinelGenesis {
                session: self,
                signing_key,
            }),
            Err(error) => Err(SentinelGenesisSession {
                request: self.request,
                participants: Roster::Full(FullRoster(self.participants)),
            }
            .reject(error)),
        }
    }
    fn validate_issuer(&self, signing_key: &SigningKey) -> MultiDeviceResult<()> {
        if DeviceSigningPublicKey::from(signing_key) != self.request.initiator_signing_public_key
            || !self.participants.iter().any(|participant| {
                participant.device_id == self.request.initiator_device_id
                    && participant.signing_public_key == self.request.initiator_signing_public_key
            })
        {
            Err(MultiDeviceError::InvalidSentinelGenesisSignature(
                crate::SentinelSignatureError::Issuer,
            ))
        } else {
            self.request.validate()
        }
    }
}

impl ReadySentinelGenesis<'_> {
    pub fn issue(self, store_id: &StoreId) -> MultiDeviceResult<SentinelGenesisIssued> {
        let Self {
            session:
                CompletedGenesis {
                    request,
                    participants,
                },
            signing_key: initiator_signing_key,
        } = self;
        let recipients = participants
            .iter()
            .map(|participant| {
                (
                    participant.device_id.clone(),
                    participant.encryption_public_key.clone(),
                )
            })
            .collect::<Vec<_>>();
        let (keys, share_records) =
            SentinelShareEnvelope::create_sentinel_root_share_records_for_recipients(
                CreateSentinelRootShareRecordsForRecipientsRequest {
                    recipients: &recipients,
                    threshold: request.policy.threshold,
                },
            )?;
        // Construction is all-or-nothing: only publish the result after every
        // record has parsed and every delivery has been signed.
        let mut deliveries = Vec::with_capacity(share_records.len());
        for (participant, record) in participants.iter().zip(&share_records) {
            let VaultMetaRecord::SentinelShare(device_id, share) =
                VaultMetaRecord::try_from(record)?
            else {
                return Err(MultiDeviceError::InvalidSentinelGenesisPayload(
                    crate::SentinelPayloadError::Invalid,
                ));
            };
            if device_id != participant.device_id {
                return Err(MultiDeviceError::InvalidSentinelGenesisPayload(
                    crate::SentinelPayloadError::Invalid,
                ));
            }
            let mut delivery = SentinelGenesisShareDelivery {
                version: GENESIS_VERSION,
                session_id: request.session_id.clone(),
                store_id: store_id.clone(),
                policy: request.policy,
                device_id,
                encryption_public_key: participant.encryption_public_key.clone(),
                share,
                initiator_signing_public_key: request.initiator_signing_public_key.clone(),
                signature: String::new(),
            };
            delivery.signature = hex::encode(
                initiator_signing_key
                    .sign(&delivery.signing_bytes()?)
                    .to_bytes(),
            );
            deliveries.push(delivery);
        }
        let roster = participants
            .iter()
            .map(|participant| {
                Ok(VaultMember {
                    auth_id: participant.encryption_public_key.auth_id()?,
                    device_id: participant.device_id.clone(),
                    public_key: participant.encryption_public_key.clone(),
                    enrolled_at: String::new(),
                    label: if participant.label.is_empty() {
                        MemberLabelState::Unnamed
                    } else {
                        MemberLabelState::Named(participant.label.clone())
                    },
                })
            })
            .collect::<MultiDeviceResult<Vec<_>>>()?;
        let mut records = VaultMember::build_members_records(BuildMembersRecordsRequest {
            roster,
            members_key: &keys.members_key,
        })?;
        records.extend(share_records);
        Ok(SentinelGenesisIssued {
            records,
            participants,
            deliveries,
        })
    }
}
