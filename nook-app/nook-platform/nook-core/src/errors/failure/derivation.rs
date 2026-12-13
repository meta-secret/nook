//! Exhaustive derivations of a [`NookFailure`](super::NookFailure) from each
//! domain error. A wrapping variant derives from the error it wraps, so a
//! failure names the innermost reason; every other variant keeps its exact
//! kind. A new variant fails compilation until its derivation is named.

mod crypto;
mod event;
mod multi_device;
mod records;
mod secret_entry;
mod vault;

#[cfg(test)]
mod tests {
    use super::super::{CryptoFailure, InviteRefusal, NookFailure, Refusal, VaultFailure};
    use crate::{
        AgeCryptoError, AgeCryptoErrorKind, DatabaseError, EventError, EventErrorKind, EventId,
        MultiDeviceError, SecretPayloadError, SessionError, SessionErrorKind, ValidationError,
        ValidationKind, VaultCryptoError, VaultEpochError, VaultError, VaultFormatError,
        VaultFormatErrorKind, VaultSyncError,
    };

    use nook_app_common::{ObjectId, ObjectVersion, VersionError};
    use nook_event_log::EventQuarantineReason;

    #[test]
    fn a_wrapped_error_derives_its_innermost_reason() -> anyhow::Result<()> {
        let quarantined = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        for (error, failure) in [
            (
                VaultError::Database(DatabaseError::SecretPayload(
                    SecretPayloadError::Validation(ValidationError::UnknownVaultApplication {
                        application: "private-app-name".to_owned(),
                    }),
                )),
                NookFailure::Validation(ValidationKind::UnknownVaultApplication),
            ),
            (
                VaultError::VaultSync(VaultSyncError::VaultFormat(
                    VaultFormatError::YamlMissingSections,
                )),
                NookFailure::Vault(VaultFailure::VaultFormat(
                    VaultFormatErrorKind::YamlMissingSections,
                )),
            ),
            (
                VaultError::VaultSync(VaultSyncError::VaultFormat(
                    VersionError::CurrentTooOld {
                        family: ObjectId::StoredVaultYaml,
                        current: ObjectVersion::new(2),
                        payload: ObjectVersion::new(3),
                    }
                    .into(),
                )),
                NookFailure::Vault(VaultFailure::VaultFormat(VaultFormatErrorKind::Version)),
            ),
            (
                VaultError::VaultEpoch(VaultEpochError::VaultCrypto(VaultCryptoError::Age(
                    AgeCryptoError::Decrypt("no matching keys".to_owned()),
                ))),
                NookFailure::Crypto(CryptoFailure::Age(AgeCryptoErrorKind::Decrypt)),
            ),
            (
                VaultError::Event(EventError::Validation(ValidationError::GithubPatEmpty)),
                NookFailure::Validation(ValidationKind::GithubPatEmpty),
            ),
            (
                VaultError::Event(EventError::LocalAppendQuarantined {
                    event_id: quarantined,
                    reason: EventQuarantineReason::AncestorRejected,
                }),
                NookFailure::Vault(VaultFailure::Event(EventErrorKind::LocalAppendQuarantined)),
            ),
            (
                VaultError::Session(SessionError::EmptyProjectionCache),
                NookFailure::Vault(VaultFailure::Session(
                    SessionErrorKind::EmptyProjectionCache,
                )),
            ),
        ] {
            assert_eq!(NookFailure::from(&error), failure, "{error:?}");
        }
        Ok(())
    }

    #[test]
    fn membership_refusals_a_person_acts_on_become_refusals() {
        for (error, failure) in [
            (
                MultiDeviceError::AppKeyBelongsToAnotherIdentity {
                    identity_id: "idn_private".to_owned(),
                },
                NookFailure::Refusal(Refusal::Invite(InviteRefusal::KeyInUse)),
            ),
            (
                MultiDeviceError::SentinelCeremonyRequired,
                NookFailure::Refusal(Refusal::SentinelCeremonyRequired),
            ),
            (
                MultiDeviceError::Validation(ValidationError::S3BucketInvalid),
                NookFailure::Validation(ValidationKind::S3BucketInvalid),
            ),
        ] {
            assert_eq!(NookFailure::from(&VaultError::MultiDevice(error)), failure);
        }
    }
}
