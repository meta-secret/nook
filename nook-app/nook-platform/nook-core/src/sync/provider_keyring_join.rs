//! Asking a keyring this browser cannot open to let one app key in.
//!
//! The request is a self-signed `member-join-requested` carrying the asking
//! app key's public member keys only. It goes on top of the keyring log's
//! applicable heads at the provider, so a device of the keyring that syncs
//! the log sees it and answers it. Until a member approves it, the request
//! opens nothing.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::errors::{VaultError, VaultResult};
use crate::{
    AppId, EventError, EventId, EventStorageBytes, IsoTimestamp, KeyringControlLog,
    KeyringControlOperation, KeyringControlState, KeyringEvent, KeyringEventInsertStatus,
    KeyringEventSigning, KeyringId, KeyringMemberKeys, ReplicatedKeyringStanding, SigningIdentity,
};
use nook_event_log::KeyringControlError;
use std::collections::BTreeSet;

/// One keyring's log at a provider and the app key asking to join it.
pub struct ProviderKeyringJoinRequest<'a> {
    pub keyring_id: &'a KeyringId,
    /// The keyring's control log events, as the provider holds them.
    pub events: &'a [EventStorageBytes],
    /// The asking app key's public member keys.
    pub member: &'a KeyringMemberKeys,
    /// The asking app key's event signer; it signs its own request.
    pub signing: &'a SigningIdentity,
    pub created_at: &'a IsoTimestamp,
}

/// All inputs for one provider write, taken from the same successful insertion.
/// Transport can borrow the typed fields but cannot replace or mint any of them.
#[derive(Debug, PartialEq, Eq)]
pub struct AppliedKeyringWrite {
    keyring_id: KeyringId,
    publisher: AppId,
    approved: BTreeSet<EventId>,
    event_id: EventId,
    bytes: EventStorageBytes,
}

impl AppliedKeyringWrite {
    #[must_use]
    pub fn keyring_id(&self) -> &KeyringId {
        &self.keyring_id
    }

    #[must_use]
    pub fn publisher(&self) -> &AppId {
        &self.publisher
    }

    #[must_use]
    pub fn approved(&self) -> &BTreeSet<EventId> {
        &self.approved
    }

    #[must_use]
    pub fn event_id(&self) -> &EventId {
        &self.event_id
    }

    #[must_use]
    pub fn bytes(&self) -> &EventStorageBytes {
        &self.bytes
    }
}

/// A member publishes its own device's addition. A join request, by
/// contrast, is published by the self-signing applicant.
pub(super) struct SignedJoin<'a> {
    pub(super) log: KeyringControlLog,
    pub(super) event: KeyringEvent,
    pub(super) publisher: JoinPublisher<'a>,
}

pub(super) enum JoinPublisher<'a> {
    Member(&'a AppId),
    Applicant(&'a AppId),
}

impl TryFrom<SignedJoin<'_>> for AppliedKeyringWrite {
    type Error = VaultError;

    fn try_from(signed: SignedJoin<'_>) -> VaultResult<Self> {
        let SignedJoin {
            log,
            event,
            publisher,
        } = signed;
        let keyring_id = log.keyring_id().clone();
        let event_id = event.id()?;
        let bytes = event.serialize_storage_yaml()?;
        let approved = log.event_ids().into_iter().collect();
        let inserted = log.insert(event).map_err(|rejection| rejection.cause)?;
        match inserted.status {
            KeyringEventInsertStatus::Applied => Ok(Self {
                keyring_id,
                publisher: match publisher {
                    JoinPublisher::Member(app) | JoinPublisher::Applicant(app) => app.clone(),
                },
                approved,
                event_id,
                bytes,
            }),
            KeyringEventInsertStatus::Quarantined { reason } => {
                Err(EventError::from(match publisher {
                    JoinPublisher::Member(_) => KeyringControlError::AdditionQuarantined(reason),
                    JoinPublisher::Applicant(_) => {
                        KeyringControlError::JoinRequestQuarantined(reason)
                    }
                })
                .into())
            }
            KeyringEventInsertStatus::Pending { .. } | KeyringEventInsertStatus::Duplicate => {
                Err(EventError::from(match publisher {
                    JoinPublisher::Member(_) => KeyringControlError::AdditionNotApplied,
                    JoinPublisher::Applicant(_) => KeyringControlError::JoinRequestNotApplied,
                })
                .into())
            }
        }
    }
}

/// Only a self-signed request can enter the request plan.
#[derive(Debug, PartialEq, Eq)]
pub struct KeyringJoinRequestWrite {
    publication: AppliedKeyringWrite,
    requested_at: IsoTimestamp,
}

impl KeyringJoinRequestWrite {
    #[must_use]
    pub fn publication(&self) -> &AppliedKeyringWrite {
        &self.publication
    }
}

impl From<KeyringJoinRequestWrite> for AppliedKeyringWrite {
    fn from(request: KeyringJoinRequestWrite) -> Self {
        request.publication
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct PendingKeyringJoin {
    applicant: AppId,
    event_id: EventId,
    requested_at: IsoTimestamp,
}

/// What asking to join writes.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyringJoinRequestPlan {
    /// Put this self-signed request into the keyring's log.
    Write(KeyringJoinRequestWrite),
    /// The app key already asked, and no member answered yet.
    AlreadyPending(PendingKeyringJoin),
}

impl KeyringJoinRequestPlan {
    #[must_use]
    pub fn applicant(&self) -> &AppId {
        match self {
            Self::Write(request) => request.publication.publisher(),
            Self::AlreadyPending(request) => &request.applicant,
        }
    }

    #[must_use]
    pub fn event_id(&self) -> &EventId {
        match self {
            Self::Write(request) => request.publication.event_id(),
            Self::AlreadyPending(request) => &request.event_id,
        }
    }

    #[must_use]
    pub fn requested_at(&self) -> &IsoTimestamp {
        match self {
            Self::Write(request) => &request.requested_at,
            Self::AlreadyPending(request) => &request.requested_at,
        }
    }
}

/// A pending request has an event to reuse. Only a previously unlisted
/// applicant obtains the log and signer needed for a new write.
struct EligibleApplicant<'a> {
    log: KeyringControlLog,
    member: &'a KeyringMemberKeys,
    signing: &'a SigningIdentity,
    created_at: &'a IsoTimestamp,
}

impl ProviderKeyringJoinRequest<'_> {
    /// Verify the provider's log and sign the request on its heads. A member,
    /// a removed app key, or a log the provider does not hold is refused.
    pub fn plan(self) -> VaultResult<KeyringJoinRequestPlan> {
        if self.events.is_empty() {
            return Err(EventError::from(KeyringControlError::MissingControlLog).into());
        }
        let log = KeyringControlLog::from(self.keyring_id.clone())
            .union_storage_bytes(self.events)
            .map_err(|rejection| rejection.cause)?;
        let state = KeyringControlState::project(&log)?;
        let app_id = &self.member.app_id;
        match ReplicatedKeyringStanding::of(&state, app_id) {
            ReplicatedKeyringStanding::ActiveMember => {
                Err(EventError::from(KeyringControlError::AlreadyMember).into())
            }
            ReplicatedKeyringStanding::Revoked => {
                Err(EventError::from(KeyringControlError::AppRemoved).into())
            }
            ReplicatedKeyringStanding::PendingJoin => {
                let request = state
                    .pending_join(app_id)
                    .ok_or_else(|| EventError::from(KeyringControlError::PendingJoinDisappeared))?;
                Ok(KeyringJoinRequestPlan::AlreadyPending(PendingKeyringJoin {
                    applicant: app_id.clone(),
                    requested_at: request.requested_at.clone(),
                    event_id: request.request_event.clone(),
                }))
            }
            ReplicatedKeyringStanding::NotListed => EligibleApplicant {
                log,
                member: self.member,
                signing: self.signing,
                created_at: self.created_at,
            }
            .sign()
            .map(KeyringJoinRequestPlan::Write),
        }
    }
}

impl EligibleApplicant<'_> {
    fn sign(self) -> VaultResult<KeyringJoinRequestWrite> {
        let event = self.log.build_append(
            vec![KeyringControlOperation::MemberJoinRequested {
                member: self.member.clone(),
            }],
            &KeyringEventSigning {
                signing_key: self.signing.signing_key(),
                created_at: self.created_at,
            },
        )?;
        let requested_at = event.body.created_at.clone();
        let publication = SignedJoin {
            log: self.log,
            event,
            publisher: JoinPublisher::Applicant(&self.member.app_id),
        }
        .try_into()?;
        Ok(KeyringJoinRequestWrite {
            publication,
            requested_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppKey, KeyringGenesisRequest, MemberDevice};
    use nook_auth2::MemberLabel;
    use nook_event_log::{KeyringEventRejection, KeyringQuarantineReason};
    use std::error::Error;

    struct Device {
        app: AppKey,
        signer: SigningIdentity,
    }

    impl Device {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                app: AppKey::generate(),
                signer: SigningIdentity::generate()?.0,
            })
        }

        fn keys(&self) -> KeyringMemberKeys {
            KeyringMemberKeys {
                app_id: self.app.app_id().clone(),
                encryption_public_key: self.app.public_key(),
                signing_public_key: (&self.signer).into(),
                label: MemberLabel::from("Phone".to_owned()),
            }
        }
    }

    struct ProviderLog {
        founder: Device,
        log: KeyringControlLog,
        at: IsoTimestamp,
    }

    impl ProviderLog {
        fn founded() -> anyhow::Result<Self> {
            let founder = Device::new()?;
            let at = IsoTimestamp::from_trusted("2026-10-27T09:00:00Z".to_owned());
            let keyring_id = KeyringId::generate()?;
            let log = KeyringControlLog::from(keyring_id.clone())
                .insert(KeyringEvent::genesis(KeyringGenesisRequest {
                    keyring_id: &keyring_id,
                    founder: founder.keys(),
                    signing: KeyringEventSigning {
                        signing_key: founder.signer.signing_key(),
                        created_at: &at,
                    },
                })?)?
                .log;
            Ok(Self { founder, log, at })
        }

        fn events(&self) -> anyhow::Result<Vec<EventStorageBytes>> {
            Ok(self
                .log
                .storage_bytes()?
                .into_iter()
                .map(|(_, bytes)| bytes)
                .collect())
        }

        fn ask(&self, device: &Device) -> anyhow::Result<KeyringJoinRequestPlan> {
            Ok(ProviderKeyringJoinRequest {
                keyring_id: self.log.keyring_id(),
                events: &self.events()?,
                member: &device.keys(),
                signing: &device.signer,
                created_at: &self.at,
            }
            .plan()?)
        }

        fn put(&mut self, write: &AppliedKeyringWrite) -> anyhow::Result<()> {
            let event = KeyringEvent::parse_storage_bytes(write.bytes())?;
            assert_eq!(&event.id()?, write.event_id());
            self.log = self.log.clone().insert(event)?.log;
            Ok(())
        }
    }

    #[test]
    fn a_locked_browser_asks_once_and_its_request_waits_for_a_member() -> anyhow::Result<()> {
        let mut provider = ProviderLog::founded()?;
        let asking = Device::new()?;

        let KeyringJoinRequestPlan::Write(write) = provider.ask(&asking)? else {
            anyhow::bail!("a browser outside the keyring must write its request");
        };
        assert_eq!(
            write.publication().approved(),
            &provider.log.event_ids().into_iter().collect()
        );
        assert!(
            !write
                .publication()
                .approved()
                .contains(write.publication().event_id())
        );
        provider.put(write.publication())?;
        let state = KeyringControlState::project(&provider.log)?;
        let pending = state
            .pending_join(asking.app.app_id())
            .ok_or_else(|| anyhow::anyhow!("the request must be pending"))?;
        assert_eq!(pending.member, asking.keys());
        // The request opens nothing: the asking key is no member yet.
        assert!(state.member(asking.app.app_id()).is_none());
        assert_eq!(state.members.len(), 1);

        // Asking again reports the unanswered request instead of a second one.
        assert_eq!(
            provider.ask(&asking)?,
            KeyringJoinRequestPlan::AlreadyPending(PendingKeyringJoin {
                applicant: asking.app.app_id().clone(),
                requested_at: write.requested_at,
                event_id: write.publication.event_id,
            })
        );
        Ok(())
    }

    #[test]
    fn a_member_or_a_missing_log_cannot_ask_to_join() -> anyhow::Result<()> {
        let provider = ProviderLog::founded()?;
        assert!(provider.ask(&provider.founder).is_err());

        let asking = Device::new()?;
        let missing = ProviderKeyringJoinRequest {
            keyring_id: provider.log.keyring_id(),
            events: &[],
            member: &asking.keys(),
            signing: &asking.signer,
            created_at: &provider.at,
        }
        .plan();
        assert!(missing.is_err());
        Ok(())
    }

    #[test]
    fn an_outsiders_self_approval_retains_the_quarantine_reason() -> anyhow::Result<()> {
        let provider = ProviderLog::founded()?;
        let outsider = Device::new()?;
        let event = provider.log.build_append(
            vec![KeyringControlOperation::MemberApproved {
                member: outsider.keys(),
                vault_deks: Vec::new(),
                device: MemberDevice::Own,
            }],
            &KeyringEventSigning {
                signing_key: outsider.signer.signing_key(),
                created_at: &provider.at,
            },
        )?;
        let Err(VaultError::Event(EventError::KeyringControlInvalid(refusal))) =
            AppliedKeyringWrite::try_from(SignedJoin {
                log: provider.log,
                event,
                publisher: JoinPublisher::Member(outsider.app.app_id()),
            })
        else {
            anyhow::bail!("a non-member cannot publish its own approval");
        };
        assert!(matches!(
            refusal,
            KeyringControlError::AdditionQuarantined(_)
        ));
        assert!(matches!(
            refusal
                .source()
                .and_then(|cause| cause.downcast_ref::<KeyringQuarantineReason>()),
            Some(KeyringQuarantineReason::Policy(
                KeyringEventRejection::NonMember(_)
            ))
        ));
        Ok(())
    }

    #[test]
    fn a_request_signed_by_another_key_is_refused() -> anyhow::Result<()> {
        let provider = ProviderLog::founded()?;
        let asking = Device::new()?;
        let impostor = Device::new()?;
        let forged = ProviderKeyringJoinRequest {
            keyring_id: provider.log.keyring_id(),
            events: &provider.events()?,
            member: &asking.keys(),
            signing: &impostor.signer,
            created_at: &provider.at,
        }
        .plan();
        assert!(forged.is_err());
        Ok(())
    }
}
