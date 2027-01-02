//! Select the local auth row once. A diagnostic never authorizes vault access.

use super::{
    ProjectionDiagnosticInput, VaultAccessDiagnosticRequest, VaultKeyAccessDiagnosticStatus,
};
use crate::{
    AppKey, AuthEnvelopes, AuthKeyId, MultiDeviceError, RecordTypeDeclarationV1, SecretId,
    StoredRecordPayload, StoredSecretRecord, SymmetricKey, VaultError, VaultMetaRecord,
    VaultResult,
};
use nook_auth2::AuthRecordKey;
use std::collections::BTreeSet;
use thiserror::Error;

pub(super) struct DiagnosticAccess<'a> {
    pub(super) auth_id: AuthKeyId,
    pub(super) ids: BTreeSet<AuthKeyId>,
    pub(super) resolved: ResolvedAccess,
    pub(super) other_records: Vec<&'a StoredSecretRecord>,
}

pub(super) enum ResolvedAccess {
    UnsupportedEpoch,
    JoinPending,
    AuthRowMissing,
    DeviceIdentityMismatch,
    Local(Result<SymmetricKey, EnvelopeFailure>),
}

#[derive(Debug, Error)]
pub(super) enum EnvelopeFailure {
    #[error("Malformed auth envelope")]
    Malformed(#[source] MultiDeviceError),
    #[error("Unable to open the secrets key envelope")]
    Secrets(#[source] MultiDeviceError),
    #[error("Unable to open the members key envelope")]
    Members(#[source] MultiDeviceError),
}

impl From<&ResolvedAccess> for VaultKeyAccessDiagnosticStatus {
    fn from(access: &ResolvedAccess) -> Self {
        match access {
            ResolvedAccess::UnsupportedEpoch => Self::UnsupportedEpoch,
            ResolvedAccess::JoinPending => Self::JoinPending,
            ResolvedAccess::AuthRowMissing => Self::AuthRowMissing,
            ResolvedAccess::DeviceIdentityMismatch => Self::DeviceIdentityMismatch,
            ResolvedAccess::Local(Err(EnvelopeFailure::Malformed(_))) => Self::CorruptCiphertext,
            ResolvedAccess::Local(Err(
                EnvelopeFailure::Secrets(_) | EnvelopeFailure::Members(_),
            )) => Self::EnvelopeDecryptFailed,
            ResolvedAccess::Local(Ok(_)) => Self::EnrolledDecryptable,
        }
    }
}

enum LocalEnrollment {
    Pending,
    NoRequest,
}

struct LocalEnvelopes<'a> {
    identity: &'a AppKey,
    enrollment: LocalEnrollment,
    rows: Vec<&'a StoredRecordPayload>,
}

impl<'a> TryFrom<&VaultAccessDiagnosticRequest<'a>> for DiagnosticAccess<'a> {
    type Error = VaultError;

    fn try_from(request: &VaultAccessDiagnosticRequest<'a>) -> VaultResult<Self> {
        let auth_id = request.identity.auth_id();
        let join_key = SecretId::from(request.identity.app_id());
        let mut ids = BTreeSet::new();
        let mut local = LocalEnvelopes {
            identity: request.identity,
            enrollment: LocalEnrollment::NoRequest,
            rows: Vec::new(),
        };
        let mut other_records = Vec::new();
        for record in request.records {
            // A declared secret must pass normal user-row validation, even if
            // its untrusted key happens to be in the auth namespace.
            if let RecordTypeDeclarationV1::Secret(_) = record.secret_type {
                other_records.push(record);
                continue;
            }
            match record.key.classify_auth_record(&auth_id) {
                AuthRecordKey::OtherRecord if record.key == join_key => {
                    local.enrollment = LocalEnrollment::try_from(record)?;
                }
                AuthRecordKey::OtherRecord => other_records.push(record),
                AuthRecordKey::MalformedAuth(error) => return Err(error.into()),
                AuthRecordKey::Local(id) => {
                    local.rows.push(&record.value);
                    ids.insert(id);
                }
                AuthRecordKey::Foreign(id) => {
                    AuthEnvelopes::try_from(&record.value)?;
                    ids.insert(id);
                }
            }
        }
        let resolved = match request.projection {
            ProjectionDiagnosticInput::Available(projection) if projection.unresolved_schema => {
                ResolvedAccess::UnsupportedEpoch
            }
            ProjectionDiagnosticInput::Available(_) | ProjectionDiagnosticInput::Unavailable => {
                local.resolve(&ids)?
            }
        };
        Ok(Self {
            auth_id,
            ids,
            resolved,
            other_records,
        })
    }
}

impl TryFrom<&StoredSecretRecord> for LocalEnrollment {
    type Error = MultiDeviceError;

    fn try_from(record: &StoredSecretRecord) -> Result<Self, Self::Error> {
        match VaultMetaRecord::try_from(record)? {
            VaultMetaRecord::Join(..) => Ok(Self::Pending),
            VaultMetaRecord::Auth(..)
            | VaultMetaRecord::Member(..)
            | VaultMetaRecord::SentinelShare(..)
            | VaultMetaRecord::Secret(..) => Ok(Self::NoRequest),
        }
    }
}

impl LocalEnvelopes<'_> {
    fn resolve(self, ids: &BTreeSet<AuthKeyId>) -> VaultResult<ResolvedAccess> {
        if let LocalEnrollment::Pending = self.enrollment {
            for payload in self.rows {
                AuthEnvelopes::try_from(payload)?;
            }
            return Ok(ResolvedAccess::JoinPending);
        }
        let Some((&first, rows)) = self.rows.split_first() else {
            return Ok(match ids.is_empty() {
                true => ResolvedAccess::AuthRowMissing,
                false => ResolvedAccess::DeviceIdentityMismatch,
            });
        };
        let envelopes = match AuthEnvelopes::try_from(first) {
            Ok(envelopes) => envelopes,
            Err(error @ MultiDeviceError::AuthEnvelopeJson(_)) => {
                let failure = EnvelopeFailure::Malformed(error);
                return Ok(ResolvedAccess::Local(Err(failure)));
            }
            Err(error) => return Err(error.into()),
        };
        // Diagnose the first match. A duplicate must still be well formed.
        for &duplicate in rows {
            AuthEnvelopes::try_from(duplicate)?;
        }
        Ok(ResolvedAccess::Local(self.open(&envelopes)))
    }

    fn open(&self, envelopes: &AuthEnvelopes) -> Result<SymmetricKey, EnvelopeFailure> {
        let key = self
            .identity
            .decrypt_envelope(&envelopes.secrets_key)
            .map_err(EnvelopeFailure::Secrets)?;
        self.identity
            .decrypt_envelope(&envelopes.members_key)
            .map_err(EnvelopeFailure::Members)?;
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VaultKeys;
    use std::error::Error;

    #[test]
    fn both_envelopes_must_open_for_the_selected_identity() -> anyhow::Result<()> {
        enum ForeignEnvelope {
            Members,
            Secrets,
        }
        struct MixedEnvelopes {
            foreign: ForeignEnvelope,
            envelopes: AuthEnvelopes,
        }

        let identity = AppKey::generate();
        let other = AppKey::generate();
        let keys = VaultKeys::generate()?;
        let local = identity.auth_record(&keys.secrets_key, &keys.members_key)?;
        let remote = other.auth_record(&keys.secrets_key, &keys.members_key)?;
        let local_keys = AuthEnvelopes::try_from(&local.value)?;
        let foreign_keys = AuthEnvelopes::try_from(&remote.value)?;
        for MixedEnvelopes { foreign, envelopes } in [
            MixedEnvelopes {
                foreign: ForeignEnvelope::Members,
                envelopes: AuthEnvelopes {
                    secrets_key: local_keys.secrets_key,
                    members_key: foreign_keys.members_key,
                },
            },
            MixedEnvelopes {
                foreign: ForeignEnvelope::Secrets,
                envelopes: AuthEnvelopes {
                    secrets_key: foreign_keys.secrets_key,
                    members_key: local_keys.members_key,
                },
            },
        ] {
            let row =
                StoredSecretRecord::try_from(VaultMetaRecord::Auth(identity.auth_id(), envelopes))?;
            let rows = [row, local.clone()];
            let evaluated = VaultAccessDiagnosticRequest {
                records: &rows,
                identity: &identity,
                projection: ProjectionDiagnosticInput::Unavailable,
                events: &[],
            }
            .evaluate()?;
            let ResolvedAccess::Local(Err(failure)) = &evaluated.access.resolved else {
                anyhow::bail!("misaddressed envelope did not fail to open");
            };
            match foreign {
                ForeignEnvelope::Members => assert!(matches!(failure, EnvelopeFailure::Members(_))),
                ForeignEnvelope::Secrets => assert!(matches!(failure, EnvelopeFailure::Secrets(_))),
            }
            assert!(
                failure
                    .source()
                    .is_some_and(<dyn Error>::is::<MultiDeviceError>)
            );
            let report = evaluated.report()?;
            assert_eq!(
                report.key_access.status,
                VaultKeyAccessDiagnosticStatus::EnvelopeDecryptFailed
            );
            assert_eq!(report.auth_key_ids, vec![identity.auth_id()]);
        }
        Ok(())
    }

    #[test]
    fn deduplication_never_hides_a_corrupt_duplicate_after_a_valid_envelope() -> VaultResult<()> {
        let identity = AppKey::generate();
        let keys = VaultKeys::generate()?;
        let local = identity.auth_record(&keys.secrets_key, &keys.members_key)?;
        let duplicate = StoredSecretRecord {
            key: SecretId::from(identity.auth_id()),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from("malformed envelope".to_owned()),
        };
        let result = VaultAccessDiagnosticRequest {
            records: &[local, duplicate],
            identity: &identity,
            projection: ProjectionDiagnosticInput::Unavailable,
            events: &[],
        }
        .diagnose();
        assert!(matches!(
            result,
            Err(VaultError::MultiDevice(MultiDeviceError::AuthEnvelopeJson(
                _
            )))
        ));
        Ok(())
    }
}
