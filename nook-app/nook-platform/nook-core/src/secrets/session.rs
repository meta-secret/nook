//! In-memory session mutations shared by WASM and integration tests.

#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use crate::authenticator::{
    BackupCodePersistenceVerification, IntendedBackupCodes, ReviewedBackupCodes,
};
use crate::database::SecretPresence;
use crate::{ValidationError, VaultSecretSession};
use std::cmp::Ordering;

use crate::errors::{SessionError, SessionResult, VaultResult};
use crate::{
    BackupCodeAttachMode, Database, SecretId, SecretType, SecretValue, StoredRecordPayload,
    VaultCrypto, VaultMetaState,
};

/// Replacement payload admitted by a plaintext or encrypted session.
pub struct ReplaceSecretInput<'a> {
    pub old_id: &'a str,
    pub new_id: &'a str,
    pub secret_type: SecretType,
    pub data_yaml: &'a str,
}

pub struct VerifiedAuthenticatorReplacementInput<'a> {
    pub replacement: ReplaceSecretInput<'a>,
    pub intended_backup_codes: IntendedBackupCodes<'a>,
    pub reviewed_backup_codes: ReviewedBackupCodes<'a>,
    pub mode: BackupCodeAttachMode,
}

/// Both IDs have passed strict user-record parsing, in source-first order.
struct ReplacementIds {
    source: SecretId,
    destination: SecretId,
}

impl TryFrom<&ReplaceSecretInput<'_>> for ReplacementIds {
    type Error = ValidationError;

    fn try_from(input: &ReplaceSecretInput<'_>) -> Result<Self, Self::Error> {
        Ok(Self {
            source: SecretId::parse(input.old_id)?,
            destination: SecretId::parse(input.new_id)?,
        })
    }
}

/// Ordinary edits reject identity reuse and missing data before looking up either row.
struct OrdinaryEdit<'a> {
    ids: ReplacementIds,
    payload: ReplacementPayload<'a>,
}

impl<'a> TryFrom<&ReplaceSecretInput<'a>> for OrdinaryEdit<'a> {
    type Error = SessionError;

    fn try_from(input: &ReplaceSecretInput<'a>) -> SessionResult<Self> {
        let ids = ReplacementIds::try_from(input)?;
        match ids.source.cmp(&ids.destination) {
            Ordering::Equal => Err(SessionError::ReplacementIdUnchanged),
            Ordering::Less | Ordering::Greater => Ok(Self {
                ids,
                payload: ReplacementPayload::try_from(input)?,
            }),
        }
    }
}

struct ReplacementPayload<'a> {
    declared: SecretType,
    yaml: &'a str,
}

impl<'a> TryFrom<&ReplaceSecretInput<'a>> for ReplacementPayload<'a> {
    type Error = SessionError;

    fn try_from(input: &ReplaceSecretInput<'a>) -> SessionResult<Self> {
        SecretValue::validate_secret_data(input.data_yaml)?;
        Ok(Self {
            declared: input.secret_type,
            yaml: input.data_yaml,
        })
    }
}

/// Keep the original bytes paired with the value they actually decoded to.
/// Normalization during admission must never rewrite the encrypted document.
struct DecodedReplacement<'a> {
    original: AdmittedPayload<'a>,
    value: SecretValue,
}

impl<'a> TryFrom<ReplacementPayload<'a>> for DecodedReplacement<'a> {
    type Error = SessionError;

    fn try_from(original: ReplacementPayload<'a>) -> SessionResult<Self> {
        let value = SecretValue::from_yaml_str(original.declared, original.yaml)?;
        Ok(Self {
            original: AdmittedPayload {
                yaml: original.yaml,
            },
            value,
        })
    }
}

/// Only a document whose declared type was actually decoded may be encrypted.
struct AdmittedPayload<'a> {
    yaml: &'a str,
}

impl AdmittedPayload<'_> {
    fn encrypt(self, crypto: &VaultCrypto) -> SessionResult<StoredRecordPayload> {
        let encrypted = crypto.encrypt_value(self.yaml)?;
        Ok(StoredRecordPayload::from_age_armored(encrypted))
    }
}

/// Borrowed plaintext and encrypted projections of the same live session.
pub struct PlaintextSecretSession<'a> {
    pub database: &'a mut Database,
    pub state: &'a mut VaultMetaState,
    pub crypto: &'a VaultCrypto,
}

impl PlaintextSecretSession<'_> {
    /// Replace the plaintext item before encrypting its replacement.
    ///
    /// Encryption failure retains the existing partial effects; persistence is caller-owned.
    pub fn replace(self, input: &ReplaceSecretInput<'_>) -> SessionResult<()> {
        let Self {
            database: db,
            state,
            crypto,
        } = self;
        let OrdinaryEdit { ids, payload } = OrdinaryEdit::try_from(input)?;
        let ReplacementIds {
            source,
            destination,
        } = ids;
        if let SecretPresence::Missing = db.presence(&source) {
            return Err(SessionError::SecretNotFound { id: source });
        }
        if let SecretPresence::Present = db.presence(&destination) {
            return Err(SessionError::SecretAlreadyExists { id: destination });
        }

        let DecodedReplacement { original, value } = DecodedReplacement::try_from(payload)?;
        let kind = value.secret_type();
        db.remove_and_zeroize(&source);
        db.insert(destination.clone(), value);
        state.secrets.remove(&source);
        let encrypted = original.encrypt(crypto)?;
        state.secrets.insert(destination, (kind, encrypted));
        Ok(())
    }
}

/// The live encrypted projection and the crypto context used to admit a replacement.
pub struct EncryptedSecretSession<'a> {
    pub state: &'a mut VaultMetaState,
    pub crypto: &'a VaultCrypto,
}

/// An exclusive session where the old row exists and the new slot is vacant.
struct ReplacementSlot<'a> {
    session: EncryptedSecretSession<'a>,
    ids: ReplacementIds,
}

impl<'a> EncryptedSecretSession<'a> {
    fn reserve(self, ids: ReplacementIds) -> SessionResult<ReplacementSlot<'a>> {
        let rows = &self.state.secrets;
        let Some(_) = rows.get(&ids.source) else {
            return Err(SessionError::SecretNotFound { id: ids.source });
        };
        let None = rows.get(&ids.destination) else {
            return Err(SessionError::SecretAlreadyExists {
                id: ids.destination,
            });
        };
        Ok(ReplacementSlot { session: self, ids })
    }

    pub fn prepare(
        self,
        input: &ReplaceSecretInput<'_>,
    ) -> SessionResult<PreparedEncryptedSecretReplacement<'a>> {
        let OrdinaryEdit { ids, payload } = OrdinaryEdit::try_from(input)?;
        let slot = self.reserve(ids)?;
        let decoded = DecodedReplacement::try_from(payload)?;
        let kind = decoded.value.secret_type();
        drop(decoded.value);
        let encrypted = decoded.original.encrypt(slot.session.crypto)?;
        Ok(PreparedEncryptedSecretReplacement {
            slot,
            kind,
            encrypted,
        })
    }

    /// Reviewed edits check the two live rows before admitting even the payload.
    pub fn prepare_verified(
        self,
        input: &VerifiedAuthenticatorReplacementInput<'_>,
    ) -> VaultResult<VerifiedAuthenticatorReplacement<'a>> {
        let ids = ReplacementIds::try_from(&input.replacement)?;
        let slot = self.reserve(ids)?;
        slot.stage_authenticator(input)?.verify()
    }
}

impl<'a> ReplacementSlot<'a> {
    fn stage_authenticator<'review>(
        self,
        input: &VerifiedAuthenticatorReplacementInput<'review>,
    ) -> SessionResult<ProjectedAuthenticator<'a, 'review>> {
        let payload = ReplacementPayload::try_from(&input.replacement)?;
        let decoded = DecodedReplacement::try_from(payload)?;
        let SecretValue::Authenticator(authenticator) = decoded.value else {
            return Err(ValidationError::AuthenticatorBackupCodesInvalid.into());
        };
        drop(authenticator);
        let encrypted = decoded.original.encrypt(self.session.crypto)?;
        let mut projection = VaultMetaState::default();
        projection.secrets.insert(
            self.ids.destination.clone(),
            (SecretType::Authenticator, encrypted),
        );
        Ok(ProjectedAuthenticator {
            slot: self,
            projection,
            intended: input.intended_backup_codes,
            reviewed: input.reviewed_backup_codes,
            mode: input.mode,
        })
    }

    fn install(self, replacement: EncryptedRow) {
        let ReplacementIds {
            source,
            destination,
        } = self.ids;
        let rows = &mut self.session.state.secrets;
        rows.remove(&source);
        rows.insert(destination, (replacement.kind, replacement.encrypted));
    }
}

struct EncryptedRow {
    kind: SecretType,
    encrypted: StoredRecordPayload,
}

/// An isolated encrypted projection has no commit operation.
struct ProjectedAuthenticator<'a, 'review> {
    slot: ReplacementSlot<'a>,
    projection: VaultMetaState,
    intended: IntendedBackupCodes<'review>,
    reviewed: ReviewedBackupCodes<'review>,
    mode: BackupCodeAttachMode,
}

impl<'a> ProjectedAuthenticator<'a, '_> {
    fn verify(mut self) -> VaultResult<VerifiedAuthenticatorReplacement<'a>> {
        let id = &self.slot.ids.destination;
        let session = VaultSecretSession::new(&self.projection.secrets, self.slot.session.crypto);
        let SecretValue::Authenticator(persisted) = session.decrypt(id)?.data else {
            return Err(
                SessionError::Validation(ValidationError::AuthenticatorBackupCodesInvalid).into(),
            );
        };
        BackupCodePersistenceVerification {
            persisted: &persisted.backup_codes,
            intended: self.intended,
            reviewed: self.reviewed,
            mode: self.mode,
        }
        .verify()
        .map_err(SessionError::from)?;
        drop(persisted);
        let (_, encrypted) = self
            .projection
            .secrets
            .remove(id)
            .ok_or_else(|| SessionError::SecretNotFound { id: id.clone() })?;
        Ok(VerifiedAuthenticatorReplacement {
            slot: self.slot,
            encrypted,
        })
    }
}

/// Only the ciphertext reopened and checked against both code sets can be published here.
pub struct VerifiedAuthenticatorReplacement<'a> {
    slot: ReplacementSlot<'a>,
    encrypted: StoredRecordPayload,
}

impl VerifiedAuthenticatorReplacement<'_> {
    pub fn commit(self) {
        self.slot.install(EncryptedRow {
            kind: SecretType::Authenticator,
            encrypted: self.encrypted,
        });
    }
}

/// An ordinary encrypted candidate holds the live projection exclusively until
/// commit or drop. Dropping it leaves the projection unchanged.
///
/// The type cannot be substituted after encrypting the admitted value.
///
/// ```compile_fail,E0451
/// use nook_core::{PreparedEncryptedSecretReplacement, SecretType};
/// fn retag(prepared: PreparedEncryptedSecretReplacement<'_>) {
///     let _ = PreparedEncryptedSecretReplacement { kind: SecretType::Login, ..prepared };
/// }
/// ```
///
/// ```compile_fail,E0599
/// use nook_core::PreparedEncryptedSecretReplacement;
/// let duplicate = |prepared: PreparedEncryptedSecretReplacement<'_>| prepared.clone();
/// ```
///
/// ```compile_fail,E0382
/// use nook_core::PreparedEncryptedSecretReplacement;
/// let twice = |prepared: PreparedEncryptedSecretReplacement<'_>| {
///     prepared.commit();
///     prepared.commit();
/// };
/// ```
/// ```compile_fail,E0499
/// use nook_core::{EncryptedSecretSession, ReplaceSecretInput, VaultCrypto, VaultMetaState, SessionError};
/// let invalid = |state: &mut VaultMetaState, crypto: &VaultCrypto, input: &ReplaceSecretInput<'_>| -> Result<(), SessionError> {
///     let prepared = EncryptedSecretSession { state, crypto }.prepare(input)?;
///     state.secrets.clear();
///     prepared.commit();
///     Ok(())
/// };
/// ```
pub struct PreparedEncryptedSecretReplacement<'a> {
    slot: ReplacementSlot<'a>,
    kind: SecretType,
    encrypted: StoredRecordPayload,
}

impl PreparedEncryptedSecretReplacement<'_> {
    pub fn commit(self) {
        self.slot.install(EncryptedRow {
            kind: self.kind,
            encrypted: self.encrypted,
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::{AuthenticatorSecret, ValidationError, VaultError};
    use crate::{LoginSecret, VaultKeys, VaultSecretSession};
    use zeroize::Zeroizing;

    use super::{
        EncryptedSecretSession, ReplaceSecretInput, VerifiedAuthenticatorReplacementInput,
    };
    use crate::SecretId;
    use crate::{
        BackupCodeAttachMode, SecretType, SecretValue, SessionError, StoredRecordPayload,
        VaultCrypto, VaultMetaState,
    };

    #[test]
    fn verified_authenticator_replace_rolls_back_mismatch_and_commits_exact_codes()
    -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let old_id = SecretId::from_vault_record("secret_AuThOld0001");
        let new_id = SecretId::from_vault_record("secret_AuThNew0001");
        let mut authenticator = AuthenticatorSecret::from_otpauth_uri(
            "otpauth://totp/Nook:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Nook",
        )?;
        authenticator.backup_codes = vec!["old-code".to_owned()];
        let old_yaml = Zeroizing::new(serde_yaml::to_string(&authenticator)?);
        let mut state = VaultMetaState::default();
        state.secrets.insert(
            old_id.clone(),
            (
                SecretType::Authenticator,
                StoredRecordPayload::from_age_armored(crypto.encrypt_value(&*old_yaml)?),
            ),
        );

        authenticator.backup_codes = vec!["reviewed-code".to_owned()];
        let replacement_yaml = Zeroizing::new(serde_yaml::to_string(&authenticator)?);
        drop(authenticator);
        let intended = vec!["reviewed-code".to_owned()];
        let wrong_reviewed = vec!["wrong-code".to_owned()];
        let mismatch = VerifiedAuthenticatorReplacementInput {
            replacement: ReplaceSecretInput {
                old_id: "secret_AuThOld0001",
                new_id: "secret_AuThNew0001",
                secret_type: SecretType::Authenticator,
                data_yaml: &replacement_yaml,
            },
            intended_backup_codes: intended.as_slice().into(),
            reviewed_backup_codes: wrong_reviewed.as_slice().into(),
            mode: BackupCodeAttachMode::Replace,
        };
        let before = state.secrets.clone();
        assert!(matches!(
            EncryptedSecretSession {
                state: &mut state,
                crypto: &crypto
            }
            .prepare_verified(&mismatch),
            Err(VaultError::Session(SessionError::Validation(
                ValidationError::AuthenticatorBackupCodesInvalid
            )))
        ));
        assert_eq!(state.secrets, before);

        let verified = VerifiedAuthenticatorReplacementInput {
            replacement: ReplaceSecretInput {
                old_id: "secret_AuThOld0001",
                new_id: "secret_AuThNew0001",
                secret_type: SecretType::Authenticator,
                data_yaml: &replacement_yaml,
            },
            intended_backup_codes: intended.as_slice().into(),
            reviewed_backup_codes: intended.as_slice().into(),
            mode: BackupCodeAttachMode::Replace,
        };
        EncryptedSecretSession {
            state: &mut state,
            crypto: &crypto,
        }
        .prepare_verified(&verified)?
        .commit();
        let projected = VaultSecretSession::new(&state.secrets, &crypto).decrypt(&new_id)?;
        let SecretValue::Authenticator(projected_authenticator) = projected.data else {
            anyhow::bail!("expected projected authenticator")
        };
        assert!(projected_authenticator.backup_codes == intended);
        assert!(!state.secrets.contains_key(&old_id));
        Ok(())
    }

    struct ReplacementFixture {
        state: VaultMetaState,
        crypto: VaultCrypto,
        yaml: Zeroizing<String>,
    }

    impl ReplacementFixture {
        const OLD: &'static str = "secret_SMypl8K0w9Y";
        const NEW: &'static str = "secret_TMypl8K0w9Y";
        const OTHER: &'static str = "secret_UMypl8K0w9Y";

        fn new() -> anyhow::Result<Self> {
            let keys = VaultKeys::generate()?;
            let crypto = VaultCrypto::new(&keys.secrets_key)?;
            let yaml = Zeroizing::new(serde_yaml::to_string(&Self::login())?);
            let mut state = VaultMetaState::default();
            for id in [Self::OLD, Self::OTHER] {
                state.secrets.insert(
                    SecretId::parse(id)?,
                    (
                        SecretType::Login,
                        StoredRecordPayload::from_age_armored(crypto.encrypt_value(&*yaml)?),
                    ),
                );
            }
            Ok(Self {
                state,
                crypto,
                yaml,
            })
        }

        fn login() -> LoginSecret {
            LoginSecret {
                website_url: "https://example.com".into(),
                username: "alice".into(),
                password: "fixture-only".into(),
                notes: String::new(),
            }
        }
    }

    #[test]
    fn dropping_admitted_ciphertext_preserves_the_exact_target() -> anyhow::Result<()> {
        let mut fixture = ReplacementFixture::new()?;
        let before = fixture.state.secrets.clone();
        {
            let prepared = EncryptedSecretSession {
                state: &mut fixture.state,
                crypto: &fixture.crypto,
            }
            .prepare(&ReplaceSecretInput {
                old_id: ReplacementFixture::OLD,
                new_id: ReplacementFixture::NEW,
                secret_type: SecretType::Login,
                data_yaml: &fixture.yaml,
            })?;
            assert_eq!(prepared.slot.session.state.secrets, before);
            drop(prepared);
        }
        assert_eq!(fixture.state.secrets, before);
        Ok(())
    }

    #[test]
    fn commit_installs_the_admitted_ciphertext_and_preserves_other_entries() -> anyhow::Result<()> {
        let mut fixture = ReplacementFixture::new()?;
        let other = SecretId::parse(ReplacementFixture::OTHER)?;
        let before = fixture.state.secrets.get(&other).cloned();
        let prepared = EncryptedSecretSession {
            state: &mut fixture.state,
            crypto: &fixture.crypto,
        }
        .prepare(&ReplaceSecretInput {
            old_id: ReplacementFixture::OLD,
            new_id: ReplacementFixture::NEW,
            secret_type: SecretType::Login,
            data_yaml: &fixture.yaml,
        })?;
        let admitted = (prepared.kind, prepared.encrypted.clone());
        prepared.commit();
        assert_eq!(
            fixture
                .state
                .secrets
                .get(&SecretId::parse(ReplacementFixture::NEW)?),
            Some(&admitted)
        );
        assert_eq!(fixture.state.secrets.get(&other), before.as_ref());
        let current = VaultSecretSession::new(&fixture.state.secrets, &fixture.crypto)
            .decrypt(&SecretId::parse(ReplacementFixture::NEW)?)?;
        assert_eq!(
            current.data,
            SecretValue::Login(ReplacementFixture::login())
        );
        assert!(
            !fixture
                .state
                .secrets
                .contains_key(&SecretId::parse(ReplacementFixture::OLD)?)
        );
        Ok(())
    }

    #[test]
    fn ordinary_admission_keeps_unchanged_id_before_yaml_validation() -> anyhow::Result<()> {
        let mut fixture = ReplacementFixture::new()?;
        let before = fixture.state.secrets.clone();
        let result = EncryptedSecretSession {
            state: &mut fixture.state,
            crypto: &fixture.crypto,
        }
        .prepare(&ReplaceSecretInput {
            old_id: ReplacementFixture::OLD,
            new_id: ReplacementFixture::OLD,
            secret_type: SecretType::Login,
            data_yaml: "",
        });
        let Err(SessionError::ReplacementIdUnchanged) = result else {
            anyhow::bail!("unchanged ID must precede payload validation");
        };
        assert_eq!(fixture.state.secrets, before);
        Ok(())
    }

    #[test]
    fn reviewed_admission_keeps_duplicate_before_unchanged_id_and_yaml() -> anyhow::Result<()> {
        let mut fixture = ReplacementFixture::new()?;
        let before = fixture.state.secrets.clone();
        let result = EncryptedSecretSession {
            state: &mut fixture.state,
            crypto: &fixture.crypto,
        }
        .prepare_verified(&VerifiedAuthenticatorReplacementInput {
            replacement: ReplaceSecretInput {
                old_id: ReplacementFixture::OLD,
                new_id: ReplacementFixture::OLD,
                secret_type: SecretType::Login,
                data_yaml: "",
            },
            intended_backup_codes: [].as_slice().into(),
            reviewed_backup_codes: [].as_slice().into(),
            mode: BackupCodeAttachMode::Replace,
        });
        let Err(VaultError::Session(SessionError::SecretAlreadyExists { id })) = result else {
            anyhow::bail!("reviewed admission must report the existing target first");
        };
        assert_eq!(id, SecretId::parse(ReplacementFixture::OLD)?);
        assert_eq!(fixture.state.secrets, before);
        Ok(())
    }

    #[test]
    fn reviewed_admission_keeps_missing_source_before_duplicate_target() -> anyhow::Result<()> {
        let mut fixture = ReplacementFixture::new()?;
        let before = fixture.state.secrets.clone();
        let result = EncryptedSecretSession {
            state: &mut fixture.state,
            crypto: &fixture.crypto,
        }
        .prepare_verified(&VerifiedAuthenticatorReplacementInput {
            replacement: ReplaceSecretInput {
                old_id: ReplacementFixture::NEW,
                new_id: ReplacementFixture::OLD,
                secret_type: SecretType::Login,
                data_yaml: "",
            },
            intended_backup_codes: [].as_slice().into(),
            reviewed_backup_codes: [].as_slice().into(),
            mode: BackupCodeAttachMode::Replace,
        });
        let Err(VaultError::Session(SessionError::SecretNotFound { id })) = result else {
            anyhow::bail!("reviewed admission must look up the source first");
        };
        assert_eq!(id, SecretId::parse(ReplacementFixture::NEW)?);
        assert_eq!(fixture.state.secrets, before);
        Ok(())
    }

    #[test]
    fn non_authenticator_projection_cannot_admit_reviewed_replacement() -> anyhow::Result<()> {
        let mut fixture = ReplacementFixture::new()?;
        let before = fixture.state.secrets.clone();
        let result = EncryptedSecretSession {
            state: &mut fixture.state,
            crypto: &fixture.crypto,
        }
        .prepare_verified(&VerifiedAuthenticatorReplacementInput {
            replacement: ReplaceSecretInput {
                old_id: ReplacementFixture::OLD,
                new_id: ReplacementFixture::NEW,
                secret_type: SecretType::Login,
                data_yaml: &fixture.yaml,
            },
            intended_backup_codes: [].as_slice().into(),
            reviewed_backup_codes: [].as_slice().into(),
            mode: BackupCodeAttachMode::Replace,
        });
        let Err(VaultError::Session(SessionError::Validation(
            ValidationError::AuthenticatorBackupCodesInvalid,
        ))) = result
        else {
            anyhow::bail!("a login cannot prove authenticator backup-code persistence");
        };
        assert_eq!(fixture.state.secrets, before);
        Ok(())
    }

    #[test]
    fn malformed_payload_rejection_preserves_ciphertext() -> anyhow::Result<()> {
        let mut fixture = ReplacementFixture::new()?;
        let before = fixture.state.secrets.clone();
        let result = EncryptedSecretSession {
            state: &mut fixture.state,
            crypto: &fixture.crypto,
        }
        .prepare(&ReplaceSecretInput {
            old_id: ReplacementFixture::OLD,
            new_id: ReplacementFixture::NEW,
            secret_type: SecretType::Login,
            data_yaml: "[",
        });
        assert!(
            result.is_err(),
            "malformed YAML must not produce an admitted candidate"
        );
        assert_eq!(fixture.state.secrets, before);
        Ok(())
    }
}
