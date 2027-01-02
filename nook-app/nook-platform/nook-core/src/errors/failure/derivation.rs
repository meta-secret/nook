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

    use crate::{SecretPayloadErrorKind, SeedPhraseError, VaultYamlError};
    use age::DecryptError;
    use nook_event_log::EventQuarantineReason;
    use strum::ParseError;

    #[test]
    fn mnemonic_rejections_keep_the_original_failure_category() {
        assert_eq!(
            NookFailure::from(&SecretPayloadError::InvalidSeedPhrase(
                SeedPhraseError::Empty
            )),
            NookFailure::Validation(ValidationKind::Bip39Empty)
        );
        assert_eq!(
            NookFailure::from(&SecretPayloadError::InvalidSeedPhrase(
                SeedPhraseError::Yaml(VaultYamlError::Malformed)
            )),
            NookFailure::Vault(VaultFailure::SecretPayload(
                SecretPayloadErrorKind::InvalidSeedPhrase
            ))
        );
    }

    #[test]
    fn a_wrapped_error_derives_its_innermost_reason() -> anyhow::Result<()> {
        let quarantined = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        for (error, failure) in [
            (
                VaultError::Database(DatabaseError::SecretPayload(
                    SecretPayloadError::Validation(ValidationError::UnknownVaultApplication(
                        ParseError::VariantNotFound,
                    )),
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
                VaultError::VaultEpoch(VaultEpochError::VaultCrypto(VaultCryptoError::Age(
                    AgeCryptoError::Decrypt(DecryptError::NoMatchingKeys),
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
    fn provider_time_failures_keep_the_parser_and_the_validation_kind() -> anyhow::Result<()> {
        use crate::ProviderValidationError;
        use std::error::Error;
        use time::OffsetDateTime;
        use time::error::Parse;
        use time::format_description::well_known::Rfc3339;

        let Err(parser) = OffsetDateTime::parse("private timestamp", &Rfc3339) else {
            anyhow::bail!("invalid provider timestamp was accepted");
        };
        let error = VaultError::from(ProviderValidationError::Timestamp(parser));
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Validation(ValidationKind::IsoTimestampInvalid)
        );
        assert!(
            error
                .source()
                .and_then(Error::source)
                .is_some_and(|cause| cause.is::<Parse>())
        );
        assert!(!format!("{error} {error:?}").contains("private timestamp"));
        Ok(())
    }

    #[test]
    fn membership_refusals_a_person_acts_on_become_refusals() {
        for (error, failure) in [
            (
                MultiDeviceError::AppKeyBelongsToAnotherKeyring,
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
