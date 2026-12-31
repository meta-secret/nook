use std::collections::BTreeSet;
use std::{fmt, mem};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::{AppKey, VaultKeys, VaultMetaRecord};
use crate::auth::slip39;
use crate::errors::{MultiDeviceError, MultiDeviceResult};
use crate::{
    AgeArmoredCiphertext, AppId, DevicePublicKey, SentinelParticipantCount, SentinelRecordCount,
    SentinelShareIndex, SentinelThreshold, StoredSecretRecord,
};

mod quorum;
use quorum::SentinelVaultKeyDerivation;
pub use quorum::{SentinelKeyReconstruction, SentinelShareOpening};

pub const SENTINEL_SHARE_RECORD_PREFIX: &str = "sentinel_share:";

impl AppId {
    #[must_use]
    pub fn sentinel_share_record_key(device_id: &AppId) -> String {
        format!("{SENTINEL_SHARE_RECORD_PREFIX}{device_id}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SentinelShareEnvelope {
    pub version: SentinelShareVersion,
    pub threshold: SentinelThreshold,
    pub required_participants: SentinelParticipantCount,
    pub share_index: SentinelShareIndex,
    pub ciphertext: AgeArmoredCiphertext,
}

#[derive(Serialize, Deserialize)]
struct SentinelSharePlaintext {
    version: SentinelShareVersion,
    threshold: SentinelThreshold,
    required_participants: SentinelParticipantCount,
    share_index: SentinelShareIndex,
    share: Zeroizing<String>,
}

/// Internal opened Sentinel share used only inside the Rust-owned unlock protocol.
///
/// This type contains plaintext share material. Browser/WASM APIs must wrap it
/// in a signed, session-bound encrypted [`crate::SentinelUnlockResponse`] and must
/// never serialize it directly to JavaScript.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenedSentinelShare {
    pub version: SentinelShareVersion,
    pub threshold: SentinelThreshold,
    pub required_participants: SentinelParticipantCount,
    pub share_index: SentinelShareIndex,
    /// SLIP-0039 mnemonic.
    pub share: Zeroizing<String>,
    pub device_id: String,
}

impl fmt::Debug for OpenedSentinelShare {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("OpenedSentinelShare([REDACTED])")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, tsify::Tsify)]
#[serde(try_from = "u32")]
pub struct SentinelShareVersion(u32);

impl SentinelShareVersion {
    pub const CURRENT: Self = Self(2);
}

impl From<SentinelShareVersion> for u32 {
    fn from(value: SentinelShareVersion) -> Self {
        value.0
    }
}

impl TryFrom<u32> for SentinelShareVersion {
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
            2 => Ok(Self::CURRENT),
            _ => Err(crate::UnsupportedProtocolVersion::SentinelShare),
        }
    }
}

/// Participants in a new Sentinel root ceremony.
pub struct CreateSentinelRootShareRecordsRequest<'a> {
    pub participants: &'a [AppKey],
    pub threshold: SentinelThreshold,
}

/// Named values required by SentinelShareEnvelope::create_sentinel_root_share_records_for_recipients.
pub struct CreateSentinelRootShareRecordsForRecipientsRequest<'a> {
    pub recipients: &'a [(AppId, DevicePublicKey)],
    pub threshold: SentinelThreshold,
}

impl SentinelShareEnvelope {
    pub fn parse_sentinel_share_envelope(value: &str) -> MultiDeviceResult<SentinelShareEnvelope> {
        serde_json::from_str(value).map_err(MultiDeviceError::SentinelShareJson)
    }
}

impl SentinelShareEnvelope {
    /// Generate the vault keys and issue the matching SLIP-0039 shares atomically.
    pub fn create_sentinel_root_share_records(
        request: CreateSentinelRootShareRecordsRequest<'_>,
    ) -> MultiDeviceResult<(VaultKeys, Vec<StoredSecretRecord>)> {
        let recipients = request
            .participants
            .iter()
            .map(|participant| (participant.app_id().clone(), participant.public_key()))
            .collect::<Vec<_>>();
        Self::create_sentinel_root_share_records_for_recipients(
            CreateSentinelRootShareRecordsForRecipientsRequest {
                recipients: &recipients,
                threshold: request.threshold,
            },
        )
    }

    pub fn create_sentinel_root_share_records_for_recipients(
        request: CreateSentinelRootShareRecordsForRecipientsRequest<'_>,
    ) -> MultiDeviceResult<(VaultKeys, Vec<StoredSecretRecord>)> {
        let CreateSentinelRootShareRecordsForRecipientsRequest {
            recipients,
            threshold,
        } = request;
        let required_participants = SentinelParticipantCount::from(
            u8::try_from(recipients.len())
                .map_err(|_| MultiDeviceError::InvalidSentinelThreshold)?,
        );
        if !threshold.is_valid_for(required_participants) {
            return Err(MultiDeviceError::InvalidSentinelThreshold);
        }
        let mut participants = BTreeSet::new();
        for (device_id, public_key) in recipients {
            if public_key.try_app_id()? != *device_id {
                return Err(MultiDeviceError::InvalidSentinelGenesisPayload);
            }
            if !participants.insert(device_id) {
                return Err(MultiDeviceError::DuplicateSentinelGenesisParticipant {
                    device_id: device_id.to_string(),
                });
            }
        }
        let mut root = Zeroizing::new([0_u8; 32]);
        getrandom::fill(root.as_mut_slice())
            .map_err(|error| MultiDeviceError::GenerateKey(error.to_string()))?;
        let keys = SentinelVaultKeyDerivation::from(&root).derive()?;
        let mut shares = slip39::SentinelSecretSplitRequest::new(
            &root,
            threshold.into(),
            required_participants.into(),
        )
        .issue()?;
        drop(root);
        let records = recipients
            .iter()
            .zip(shares.iter_mut())
            .enumerate()
            .map(|(offset, ((device_id, public_key), share))| {
                let share_index = SentinelShareIndex::from(
                    u8::try_from(offset + 1)
                        .map_err(|_| MultiDeviceError::InvalidSentinelThreshold)?,
                );
                let plaintext = SentinelSharePlaintext {
                    version: SentinelShareVersion::CURRENT,
                    threshold,
                    required_participants,
                    share_index,
                    share: Zeroizing::new(mem::take(share)),
                };
                let json = Zeroizing::new(
                    serde_json::to_vec(&plaintext)
                        .map_err(|_| MultiDeviceError::SentinelSharePayload)?,
                );
                let envelope = SentinelShareEnvelope {
                    version: SentinelShareVersion::CURRENT,
                    threshold,
                    required_participants,
                    share_index,
                    ciphertext: public_key.seal_bytes(&json)?,
                };
                StoredSecretRecord::try_from(VaultMetaRecord::SentinelShare(
                    device_id.clone(),
                    envelope,
                ))
            })
            .collect::<MultiDeviceResult<Vec<_>>>()?;
        Ok((keys, records))
    }
}

impl SentinelShareEnvelope {
    pub fn count_sentinel_share_records(
        records: &[StoredSecretRecord],
    ) -> MultiDeviceResult<SentinelRecordCount> {
        let mut count = 0;
        for record in records {
            if matches!(
                VaultMetaRecord::try_from(record)?,
                VaultMetaRecord::SentinelShare(..)
            ) {
                count += 1;
            }
        }
        Ok(count.into())
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use super::super::{AppKey, ConnectAccessStatus, VaultRecordView};
    use super::*;
    use crate::{AssessConnectAccessRequest, DeviceIsEnrolledRequest, VaultMetaState};

    type SentinelShareFixture = (VaultKeys, [AppKey; 3], Vec<StoredSecretRecord>);

    fn sentinel_share_fixture() -> anyhow::Result<SentinelShareFixture> {
        let identities = [
            AppKey::generate()?,
            AppKey::generate()?,
            AppKey::generate()?,
        ];
        let (keys, records) = SentinelShareEnvelope::create_sentinel_root_share_records(
            CreateSentinelRootShareRecordsRequest {
                participants: &identities,
                threshold: 2.into(),
            },
        )?;
        Ok((keys, identities, records))
    }

    #[test]
    fn sentinel_share_version_preserves_supported_scalars_and_rejects_others() -> anyhow::Result<()>
    {
        let version: SentinelShareVersion = serde_json::from_str("2")?;
        assert_eq!(version, SentinelShareVersion::CURRENT);
        assert_eq!(
            SentinelShareVersion::try_from(1),
            Err(crate::UnsupportedProtocolVersion::SentinelShare)
        );
        assert_eq!(serde_json::to_string(&version)?, "2");
        for raw in ["0", "1", "3", "4294967296"] {
            assert!(serde_json::from_str::<SentinelShareVersion>(raw).is_err());
        }
        Ok(())
    }

    #[test]
    fn issuance_requires_distinct_recipients_bound_to_their_public_keys() -> anyhow::Result<()> {
        let first = AppKey::generate()?;
        let second = AppKey::generate()?;
        let third = AppKey::generate()?;
        assert!(matches!(
            SentinelShareEnvelope::create_sentinel_root_share_records(
                CreateSentinelRootShareRecordsRequest {
                    participants: &[first.clone(), second.clone(), first.clone()],
                    threshold: 2.into(),
                },
            ),
            Err(MultiDeviceError::DuplicateSentinelGenesisParticipant { .. })
        ));
        let recipients = [
            (first.app_id().clone(), second.public_key()),
            (second.app_id().clone(), first.public_key()),
            (third.app_id().clone(), third.public_key()),
        ];
        assert!(matches!(
            SentinelShareEnvelope::create_sentinel_root_share_records_for_recipients(
                CreateSentinelRootShareRecordsForRecipientsRequest {
                    recipients: &recipients,
                    threshold: 2.into(),
                },
            ),
            Err(MultiDeviceError::InvalidSentinelGenesisPayload)
        ));
        Ok(())
    }

    #[test]
    fn sentinel_threshold_shares_reconstruct_keys_without_full_device_envelopes()
    -> anyhow::Result<()> {
        let (keys, [first, second, third], records) = sentinel_share_fixture()?;

        assert_eq!(records.len(), 3);
        for record in &records {
            assert!(matches!(
                VaultMetaRecord::try_from(record)?,
                VaultMetaRecord::SentinelShare(..)
            ));
            assert!(!matches!(
                VaultMetaRecord::try_from(record)?,
                VaultMetaRecord::Auth(..)
            ));
        }
        assert!(
            VaultRecordView::from(records.as_slice())
                .secrets_key(&first)
                .is_err()
        );
        assert!(
            SentinelKeyReconstruction::from_identities(&records, slice::from_ref(&first))
                .reconstruct()
                .is_err()
        );

        let reconstructed =
            SentinelKeyReconstruction::from_identities(&records, &[first.clone(), second.clone()])
                .reconstruct()?;
        assert_eq!(reconstructed, keys);

        let alternate =
            SentinelKeyReconstruction::from_identities(&records, &[second, third]).reconstruct()?;
        assert_eq!(alternate, keys);
        Ok(())
    }

    #[test]
    fn opened_sentinel_shares_reconstruct_without_peer_identities() -> anyhow::Result<()> {
        let (keys, [first, second, third], records) = sentinel_share_fixture()?;

        let opened_first = SentinelShareOpening::new(&records, &first).open()?;
        let opened_second = SentinelShareOpening::new(&records, &second).open()?;
        assert_eq!(
            format!("{opened_first:?}"),
            "OpenedSentinelShare([REDACTED])"
        );
        assert_eq!(opened_first.device_id, first.app_id().as_str());
        assert_eq!(u8::from(opened_second.threshold), 2);

        assert!(
            SentinelKeyReconstruction::from_opened(&records, slice::from_ref(&opened_first))
                .reconstruct()
                .is_err()
        );

        let reconstructed =
            SentinelKeyReconstruction::from_opened(&records, &[opened_first, opened_second])
                .reconstruct()?;
        assert_eq!(reconstructed, keys);

        // Share-row enrollment counts as Ready without an auth envelope.
        assert!(VaultMetaState::device_is_enrolled(
            DeviceIsEnrolledRequest {
                records: &records,
                identity: &first
            }
        )?);
        assert_eq!(
            VaultMetaState::assess_connect_access(AssessConnectAccessRequest {
                records: &records,
                identity: &third
            })?,
            ConnectAccessStatus::Ready
        );
        assert!(
            VaultRecordView::from(records.as_slice())
                .secrets_key(&first)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn quorum_admission_validates_all_opened_contributions_before_reconstructing()
    -> anyhow::Result<()> {
        let (keys, [first, second, third], records) = sentinel_share_fixture()?;
        let opened_first = SentinelShareOpening::new(&records, &first).open()?;
        let opened_second = SentinelShareOpening::new(&records, &second).open()?;
        let mut malformed_third = SentinelShareOpening::new(&records, &third).open()?;
        malformed_third.share.push('!');

        let rejected = SentinelKeyReconstruction::from_opened(
            &records,
            &[opened_first.clone(), opened_second.clone(), malformed_third],
        )
        .reconstruct();
        assert!(matches!(
            rejected,
            Err(MultiDeviceError::InvalidSentinelShareEncoding)
        ));

        let reconstructed = SentinelKeyReconstruction::from_opened(
            &records,
            &[
                opened_first,
                opened_second,
                SentinelShareOpening::new(&records, &third).open()?,
            ],
        )
        .reconstruct()?;
        assert_eq!(reconstructed, keys);
        Ok(())
    }
}
