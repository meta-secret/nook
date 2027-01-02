use std::{
    fmt::{self, Display},
    num::TryFromIntError,
};

use aes_gcm::{Aes256Gcm, aead::KeyInit};
use pbkdf2::{pbkdf2_hmac, sha2::Sha256};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PasswordCharacterCount(pub(crate) usize);
impl PasswordCharacterCount {
    pub const RECOMMENDED_MINIMUM: Self = Self(8);
    pub const GENERATOR_MAXIMUM: Self = Self(128);
}
impl From<usize> for PasswordCharacterCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}
impl Display for PasswordCharacterCount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KeyringControlEpoch(pub(crate) u64);
impl KeyringControlEpoch {
    pub const INITIAL: Self = Self(1);

    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}
impl From<u64> for KeyringControlEpoch {
    fn from(value: u64) -> Self {
        Self(value)
    }
}
impl From<KeyringControlEpoch> for u64 {
    fn from(value: KeyringControlEpoch) -> Self {
        value.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MockPasskeyCredentialCount(pub(crate) usize);
impl From<usize> for MockPasskeyCredentialCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}
impl From<MockPasskeyCredentialCount> for usize {
    fn from(value: MockPasskeyCredentialCount) -> Self {
        value.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EnrollmentKeyDerivationIterations(u32);

pub(super) struct EnrollmentKeyDerivation<'a> {
    pub(super) password: &'a str,
    pub(super) salt: &'a [u8],
}

impl EnrollmentKeyDerivationIterations {
    pub(super) const CURRENT: Self = Self(210_000);

    /// Keep the wire count private and initialize the cipher before the
    /// derived bytes leave this scope.
    pub(super) fn cipher(self, input: EnrollmentKeyDerivation<'_>) -> Aes256Gcm {
        let Self(iterations) = self;
        let mut key = zeroize::Zeroizing::new([0u8; 32]);
        pbkdf2_hmac::<Sha256>(
            input.password.as_bytes(),
            input.salt,
            iterations,
            key.as_mut_slice(),
        );
        Aes256Gcm::new((&*key).into())
    }
}

impl From<u32> for EnrollmentKeyDerivationIterations {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, tsify::Tsify)]
#[serde(transparent)]
pub struct PasswordWorkFactor(pub(crate) u8);
impl From<u8> for PasswordWorkFactor {
    fn from(value: u8) -> Self {
        Self(value)
    }
}
impl From<PasswordWorkFactor> for u8 {
    fn from(value: PasswordWorkFactor) -> Self {
        value.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, tsify::Tsify)]
#[serde(transparent)]
pub struct SentinelParticipantCount(pub(crate) u8);
impl From<u8> for SentinelParticipantCount {
    fn from(value: u8) -> Self {
        Self(value)
    }
}
impl From<SentinelParticipantCount> for u8 {
    fn from(value: SentinelParticipantCount) -> Self {
        value.0
    }
}
impl Display for SentinelParticipantCount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SentinelRecordCount(pub(crate) usize);
impl From<usize> for SentinelRecordCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}
impl From<SentinelRecordCount> for usize {
    fn from(value: SentinelRecordCount) -> Self {
        value.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SentinelShareCount(pub(crate) usize);
impl From<usize> for SentinelShareCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}
impl From<SentinelShareCount> for usize {
    fn from(value: SentinelShareCount) -> Self {
        value.0
    }
}
impl Display for SentinelShareCount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, tsify::Tsify,
)]
#[serde(transparent)]
pub struct SentinelShareIndex(pub(crate) u8);
impl From<u8> for SentinelShareIndex {
    fn from(value: u8) -> Self {
        Self(value)
    }
}
impl From<SentinelShareIndex> for u8 {
    fn from(value: SentinelShareIndex) -> Self {
        value.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, tsify::Tsify)]
#[serde(transparent)]
pub struct SentinelThreshold(pub(crate) u8);
impl From<u8> for SentinelThreshold {
    fn from(value: u8) -> Self {
        Self(value)
    }
}
impl From<SentinelThreshold> for u8 {
    fn from(value: SentinelThreshold) -> Self {
        value.0
    }
}
impl Display for SentinelThreshold {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl SentinelParticipantCount {
    pub const MIN_QUORUM: Self = Self(2);
    pub const MAX_QUORUM: Self = Self(16);
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }
    pub const fn is_supported_quorum(self) -> bool {
        self.0 >= Self::MIN_QUORUM.0 && self.0 <= Self::MAX_QUORUM.0
    }
    pub const fn has_reached(self, required: Self) -> bool {
        self.0 >= required.0
    }
    pub const fn fits_within(self, required: Self) -> bool {
        self.0 <= required.0
    }
    pub fn matches_share_count(self, actual: SentinelShareCount) -> bool {
        usize::from(self.0) == actual.0
    }
    pub fn supported_quorums() -> Vec<Self> {
        (Self::MIN_QUORUM.0..=Self::MAX_QUORUM.0)
            .map(Self)
            .collect()
    }

    #[must_use]
    pub fn threshold_choices_for(quorum: SupportedSentinelQuorum) -> Vec<SentinelThreshold> {
        let Self(minimum) = Self::MIN_QUORUM;
        let Self(maximum) = Self::from(quorum);
        (minimum..=maximum).map(SentinelThreshold::from).collect()
    }
}
impl SentinelThreshold {
    pub const fn is_valid_for(self, participants: SentinelParticipantCount) -> bool {
        self.0 >= SentinelParticipantCount::MIN_QUORUM.0 && self.0 <= participants.0
    }
}

/// A participant count admitted by the Sentinel policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupportedSentinelQuorum(SentinelParticipantCount);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("Unsupported Sentinel participant count")]
pub struct UnsupportedSentinelQuorum;

impl TryFrom<SentinelParticipantCount> for SupportedSentinelQuorum {
    type Error = UnsupportedSentinelQuorum;

    fn try_from(participants: SentinelParticipantCount) -> Result<Self, Self::Error> {
        match participants.is_supported_quorum() {
            true => Ok(Self(participants)),
            false => Err(UnsupportedSentinelQuorum),
        }
    }
}

impl From<SupportedSentinelQuorum> for SentinelParticipantCount {
    fn from(SupportedSentinelQuorum(participants): SupportedSentinelQuorum) -> Self {
        participants
    }
}

impl SentinelShareIndex {
    pub const fn belongs_to(self, participants: SentinelParticipantCount) -> bool {
        self.0 != 0 && self.0 <= participants.0
    }
}
impl TryFrom<usize> for SentinelParticipantCount {
    type Error = TryFromIntError;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: converts a collection length into a participant count"
        )
    )]
    fn try_from(count: usize) -> Result<Self, Self::Error> {
        u8::try_from(count).map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_count_and_control_epoch_preserve_scalar_wires() -> anyhow::Result<()> {
        let count = PasswordCharacterCount::RECOMMENDED_MINIMUM;
        let epoch = KeyringControlEpoch::INITIAL.next();
        assert_eq!(serde_json::to_string(&count)?, "8");
        assert_eq!(serde_json::from_str::<PasswordCharacterCount>("8")?, count);
        assert_eq!(serde_json::to_string(&epoch)?, "2");
        assert_eq!(serde_json::from_str::<KeyringControlEpoch>("2")?, epoch);
        assert_eq!(KeyringControlEpoch::from(u64::MAX).next(), u64::MAX.into());
        Ok(())
    }

    #[test]
    fn only_supported_quorums_offer_thresholds_inclusive_of_both_limits() -> anyhow::Result<()> {
        for participants in [1, 17] {
            assert_eq!(
                SupportedSentinelQuorum::try_from(SentinelParticipantCount::from(participants)),
                Err(UnsupportedSentinelQuorum)
            );
        }
        let smallest = SupportedSentinelQuorum::try_from(SentinelParticipantCount::MIN_QUORUM)?;
        assert_eq!(
            SentinelParticipantCount::threshold_choices_for(smallest),
            vec![SentinelThreshold::from(2)]
        );
        let largest = SupportedSentinelQuorum::try_from(SentinelParticipantCount::MAX_QUORUM)?;
        assert_eq!(
            SentinelParticipantCount::threshold_choices_for(largest),
            (2..=16).map(SentinelThreshold::from).collect::<Vec<_>>()
        );
        Ok(())
    }
}
