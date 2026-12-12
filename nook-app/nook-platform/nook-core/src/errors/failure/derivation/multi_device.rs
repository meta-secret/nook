//! Keyring and device membership errors become vault failures, except the
//! two a person acts on: a key that already holds another keyring, and a
//! Sentinel vault that opens only through its ceremony.

use super::super::{InviteRefusal, NookFailure, Refusal, VaultFailure};
use crate::{MultiDeviceError, MultiDeviceErrorKind};

impl From<&MultiDeviceError> for NookFailure {
    fn from(error: &MultiDeviceError) -> Self {
        match error {
            MultiDeviceError::Validation(inner) => Self::from(inner),
            MultiDeviceError::VaultCrypto(inner) => Self::from(inner),
            MultiDeviceError::Age(inner) => Self::from(inner),
            MultiDeviceError::AppKeyBelongsToAnotherIdentity { .. } => {
                Self::Refusal(Refusal::Invite(InviteRefusal::KeyInUse))
            }
            MultiDeviceError::SentinelCeremonyRequired => {
                Self::Refusal(Refusal::SentinelCeremonyRequired)
            }
            MultiDeviceError::GenerateKey(_)
            | MultiDeviceError::GenerateId(_)
            | MultiDeviceError::InvalidRecipientPublicKey(_)
            | MultiDeviceError::AuthEnvelopeJson(_)
            | MultiDeviceError::AuthEnvelopeMissingKeys
            | MultiDeviceError::InvalidDeviceIdentity(_)
            | MultiDeviceError::IdentityLabelEmpty
            | MultiDeviceError::DuplicateIdentity { .. }
            | MultiDeviceError::IdentityNotFound { .. }
            | MultiDeviceError::IdentityEnrollmentRequired
            | MultiDeviceError::RetiredAppKey
            | MultiDeviceError::DuplicateVaultOwnership { .. }
            | MultiDeviceError::AppKeyRevokedFromIdentity { .. }
            | MultiDeviceError::AppKeyNotIdentityMember { .. }
            | MultiDeviceError::IdentityAlreadyInUse { .. }
            | MultiDeviceError::PasskeySignerNotListed { .. }
            | MultiDeviceError::ReplicatedIdentityAlreadyLocal { .. }
            | MultiDeviceError::StaleVaultDekEpoch { .. }
            | MultiDeviceError::DuplicateAppKeyOwnership { .. }
            | MultiDeviceError::InvalidIdentitySelection
            | MultiDeviceError::StagedIdentityConflict { .. }
            | MultiDeviceError::UnsealedProviderCredential
            | MultiDeviceError::JoinRequestJson(_)
            | MultiDeviceError::MemberEntrySerialize(_)
            | MultiDeviceError::MemberEntryJson(_)
            | MultiDeviceError::MemberRecordKeyMismatch { .. }
            | MultiDeviceError::InvalidMemberId
            | MultiDeviceError::DeviceNameTooLong
            | MultiDeviceError::CannotRemoveLastAccess
            | MultiDeviceError::DeviceNotFound
            | MultiDeviceError::AuthEnvelopesSerialize(_)
            | MultiDeviceError::JoinRequestSerialize(_)
            | MultiDeviceError::AuthEnvelopeNotFound { .. }
            | MultiDeviceError::SentinelShareNotFound { .. }
            | MultiDeviceError::InvalidSentinelThreshold
            | MultiDeviceError::InvalidSentinelGenesisSession
            | MultiDeviceError::InvalidSentinelGenesisSignature
            | MultiDeviceError::DuplicateSentinelGenesisParticipant { .. }
            | MultiDeviceError::SentinelGenesisRosterFull
            | MultiDeviceError::SentinelParticipantCountOverflow
            | MultiDeviceError::SentinelGenesisIncomplete { .. }
            | MultiDeviceError::SentinelGenesisDeliveryRecipientMismatch
            | MultiDeviceError::InvalidSentinelGenesisPayload
            | MultiDeviceError::InvalidCompressedPayload
            | MultiDeviceError::StandaloneSentinelGenesisAnnouncementRejected
            | MultiDeviceError::InvalidSentinelUnlockSession
            | MultiDeviceError::InvalidSentinelUnlockSignature
            | MultiDeviceError::InvalidSentinelUnlockPayload
            | MultiDeviceError::DuplicateSentinelUnlockParticipant { .. }
            | MultiDeviceError::SentinelUnlockRecipientMismatch
            | MultiDeviceError::NotEnoughSentinelShares { .. }
            | MultiDeviceError::SentinelShareJson(_)
            | MultiDeviceError::SentinelShareSerialize(_)
            | MultiDeviceError::SentinelSharePayload(_)
            | MultiDeviceError::InvalidSentinelShareEncoding
            | MultiDeviceError::SentinelRevocationUnsupported
            | MultiDeviceError::MemberRosterBuildFailed
            | MultiDeviceError::RecordMigration(_)
            | MultiDeviceError::MissingSecretType { .. } => {
                Self::Vault(VaultFailure::MultiDevice(MultiDeviceErrorKind::from(error)))
            }
        }
    }
}
