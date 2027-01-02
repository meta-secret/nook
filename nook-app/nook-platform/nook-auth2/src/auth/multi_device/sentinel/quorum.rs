#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::SentinelShareEnvelope;
use std::collections::BTreeSet;

use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use super::{OpenedSentinelShare, SentinelSharePlaintext};
use crate::auth::slip39;
use crate::errors::{MultiDeviceError, MultiDeviceResult};
use crate::{AppId, AppKey, StoredSecretRecord, SymmetricKey, VaultKeys};

const SENTINEL_SECRETS_KEY_INFO: &[u8] = b"nook/sentinel-genesis/v1/secrets-key";
const SENTINEL_MEMBERS_KEY_INFO: &[u8] = b"nook/sentinel-genesis/v1/members-key";

/// Borrowed stored records and identity awaiting one Sentinel share opening.
pub struct SentinelShareOpening<'a> {
    records: &'a [StoredSecretRecord],
    identity: &'a AppKey,
}

impl<'a> SentinelShareOpening<'a> {
    #[must_use]
    pub fn new(records: &'a [StoredSecretRecord], identity: &'a AppKey) -> Self {
        Self { records, identity }
    }

    /// Consume the opening request into one validated plaintext contribution.
    pub fn open(self) -> MultiDeviceResult<OpenedSentinelShare> {
        let record = self
            .records
            .iter()
            .find(|entry| {
                entry.key.as_str() == AppId::sentinel_share_record_key(self.identity.app_id())
            })
            .ok_or_else(|| MultiDeviceError::SentinelShareNotFound {
                device_id: self.identity.app_id().to_string(),
            })?;
        let envelope = SentinelShareEnvelope::parse_sentinel_share_envelope(record.value.as_str())?;
        let plaintext_json = self.identity.open_utf8(&envelope.ciphertext)?;
        let plaintext: SentinelSharePlaintext = serde_json::from_str(plaintext_json.as_str())
            .map_err(crate::JsonInputError::from)
            .map_err(crate::SentinelPayloadError::Json)
            .map_err(MultiDeviceError::SentinelSharePayload)?;
        if plaintext.version != envelope.version
            || plaintext.threshold != envelope.threshold
            || plaintext.required_participants != envelope.required_participants
            || plaintext.share_index != envelope.share_index
        {
            return Err(MultiDeviceError::InvalidSentinelShareEncoding(
                crate::SentinelShareError::Invalid,
            ));
        }
        // Opening checks only the transport encoding. Current SLIP-0039
        // checksum and digest validation remains inside quorum reconstruction.
        if plaintext.share.split_whitespace().count() != 33 {
            return Err(MultiDeviceError::InvalidSentinelShareEncoding(
                crate::SentinelShareError::Invalid,
            ));
        }
        Ok(OpenedSentinelShare {
            version: plaintext.version,
            threshold: plaintext.threshold,
            required_participants: plaintext.required_participants,
            share_index: plaintext.share_index,
            share: plaintext.share,
            device_id: self.identity.app_id().to_string(),
        })
    }
}

/// Borrowed opened contributions awaiting validation and consuming reconstruction.
pub struct SentinelKeyReconstruction<'a> {
    records: &'a [StoredSecretRecord],
    source: ReconstructionSource<'a>,
}

enum ReconstructionSource<'a> {
    Opened(&'a [OpenedSentinelShare]),
    Identities(&'a [AppKey]),
}

impl<'a> SentinelKeyReconstruction<'a> {
    #[must_use]
    pub fn from_opened(
        records: &'a [StoredSecretRecord],
        opened: &'a [OpenedSentinelShare],
    ) -> Self {
        Self {
            records,
            source: ReconstructionSource::Opened(opened),
        }
    }

    #[must_use]
    pub fn from_identities(records: &'a [StoredSecretRecord], identities: &'a [AppKey]) -> Self {
        Self {
            records,
            source: ReconstructionSource::Identities(identities),
        }
    }

    /// Validate all contributions, admit a private quorum, and consume it to recover keys.
    pub fn reconstruct(self) -> MultiDeviceResult<VaultKeys> {
        match self.source {
            ReconstructionSource::Opened(opened) => {
                AdmittedSentinelQuorum::admit(self.records, opened)?.reconstruct()
            }
            ReconstructionSource::Identities(identities) => {
                let opened = identities
                    .iter()
                    .map(|identity| SentinelShareOpening::new(self.records, identity).open())
                    .collect::<MultiDeviceResult<Vec<_>>>()?;
                AdmittedSentinelQuorum::admit(self.records, &opened)?.reconstruct()
            }
        }
    }
}

/// Private, non-Clone state retaining only contributions admitted against stored records.
struct AdmittedSentinelQuorum<'a> {
    slip39_mnemonics: Vec<&'a str>,
}

impl<'a> AdmittedSentinelQuorum<'a> {
    fn admit(
        records: &[StoredSecretRecord],
        opened: &'a [OpenedSentinelShare],
    ) -> MultiDeviceResult<Self> {
        let first = opened
            .first()
            .ok_or(MultiDeviceError::NotEnoughSentinelShares {
                threshold: 1.into(),
                available: 0.into(),
            })?;
        let threshold = first.threshold;
        let required_participants = first.required_participants;
        let mut seen_indexes = BTreeSet::new();
        let mut slip39_mnemonics = Vec::new();
        for contribution in opened {
            let device_id =
                AppId::parse(&contribution.device_id).map_err(MultiDeviceError::Validation)?;
            let record = records
                .iter()
                .find(|entry| entry.key.as_str() == AppId::sentinel_share_record_key(&device_id))
                .ok_or_else(|| MultiDeviceError::SentinelShareNotFound {
                    device_id: contribution.device_id.clone(),
                })?;
            let envelope =
                SentinelShareEnvelope::parse_sentinel_share_envelope(record.value.as_str())?;
            if contribution.version != envelope.version
                || contribution.threshold != envelope.threshold
                || contribution.required_participants != envelope.required_participants
                || contribution.share_index != envelope.share_index
            {
                return Err(MultiDeviceError::InvalidSentinelShareEncoding(
                    crate::SentinelShareError::Invalid,
                ));
            }
            if threshold != contribution.threshold
                || required_participants != contribution.required_participants
            {
                return Err(MultiDeviceError::InvalidSentinelThreshold(
                    crate::SentinelThresholdError::Policy,
                ));
            }
            if !seen_indexes.insert(contribution.share_index)
                || contribution.share.split_whitespace().count() != 33
            {
                return Err(MultiDeviceError::InvalidSentinelShareEncoding(
                    crate::SentinelShareError::Invalid,
                ));
            }
            slip39_mnemonics.push(contribution.share.as_str());
        }
        if opened.len() < usize::from(u8::from(threshold)) {
            return Err(MultiDeviceError::NotEnoughSentinelShares {
                threshold,
                available: opened.len().into(),
            });
        }
        Ok(Self { slip39_mnemonics })
    }

    fn reconstruct(self) -> MultiDeviceResult<VaultKeys> {
        let root =
            slip39::SentinelSecretRecoveryRequest::sentinel(&self.slip39_mnemonics).recover()?;
        SentinelVaultKeyDerivation::from(&root).derive()
    }
}

/// Borrowed Sentinel root awaiting domain-separated vault-key derivation.
pub(super) struct SentinelVaultKeyDerivation<'a> {
    root: &'a [u8; 32],
}

impl<'a> From<&'a Zeroizing<[u8; 32]>> for SentinelVaultKeyDerivation<'a> {
    fn from(root: &'a Zeroizing<[u8; 32]>) -> Self {
        Self { root }
    }
}

impl SentinelVaultKeyDerivation<'_> {
    pub(super) fn derive(self) -> MultiDeviceResult<VaultKeys> {
        let hkdf = Hkdf::<Sha256>::new(None, self.root);
        let mut secrets = Zeroizing::new([0_u8; 32]);
        let mut members = Zeroizing::new([0_u8; 32]);
        hkdf.expand(SENTINEL_SECRETS_KEY_INFO, secrets.as_mut_slice())
            .map_err(crate::SentinelShareError::SecretsKey)?;
        hkdf.expand(SENTINEL_MEMBERS_KEY_INFO, members.as_mut_slice())
            .map_err(crate::SentinelShareError::MembersKey)?;
        Ok(VaultKeys {
            secrets_key: SymmetricKey::try_from(hex::encode(secrets.as_slice()))
                .map_err(MultiDeviceError::Validation)?,
            members_key: SymmetricKey::try_from(hex::encode(members.as_slice()))
                .map_err(MultiDeviceError::Validation)?,
        })
    }
}
