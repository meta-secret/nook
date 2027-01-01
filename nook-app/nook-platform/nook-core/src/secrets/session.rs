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
use crate::vault_wire::DecodedSecretPayload;
use crate::{
    AuthenticatorSecret, BackupCodeApplication, BackupCodeInput, SecretPayloadYaml,
    ValidationError, VaultSecretSession,
};
use nook_auth2::SecretMutationId;
use std::cmp::Ordering;
use zeroize::{Zeroize, Zeroizing};

use crate::errors::{
    SecretPayloadError, SecretPayloadResult, SessionError, SessionResult, VaultResult,
};
use crate::{
    BackupCodeAttachMode, Database, SecretId, SecretType, SecretValue, StoredRecordPayload,
    VaultCrypto, VaultMetaState,
};

/// Replacement payload admitted by a plaintext or encrypted session.
pub struct ReplaceSecretInput<'a> {
    pub old_id: &'a str,
    pub new_id: &'a str,
    pub secret_type: SecretType,
    pub data_yaml: &'a SecretPayloadYaml,
}

/// The recovery codes and mode selected in the review dialog.
pub struct BackupCodeReview<'a> {
    pub codes: BackupCodeInput<'a>,
    pub mode: BackupCodeAttachMode,
}

/// The review is normalized and checked before ID parsing or decryption.
pub struct ReviewedBackupAttachment {
    codes: Zeroizing<Vec<String>>,
    mode: BackupCodeAttachMode,
}

impl TryFrom<BackupCodeReview<'_>> for ReviewedBackupAttachment {
    type Error = ValidationError;

    fn try_from(input: BackupCodeReview<'_>) -> Result<Self, Self::Error> {
        Ok(Self {
            codes: Zeroizing::new(input.codes.normalize()?),
            mode: input.mode,
        })
    }
}

/// A successful selection keeps the original user ID and encrypted row together.
struct ReviewedSource {
    id: SecretId,
    ciphertext: StoredRecordPayload,
}

pub struct SelectedAuthenticator {
    source: ReviewedSource,
    authenticator: AuthenticatorSecret,
}

pub enum BackupSourceSelection {
    Authenticator(SelectedAuthenticator),
    Other,
}

impl ReplacementProjection<'_> {
    pub fn select_authenticator(self, id: SecretId) -> VaultResult<BackupSourceSelection> {
        let id = SecretId::try_from(SecretMutationId::from(id))?;
        let record = VaultSecretSession::new(&self.live.secrets, self.crypto).decrypt(&id)?;
        let SecretValue::Authenticator(authenticator) = record.data else {
            return Ok(BackupSourceSelection::Other);
        };
        let (_, ciphertext) = self
            .live
            .secrets
            .get(&id)
            .ok_or_else(|| SessionError::SecretNotFound { id: id.clone() })?;
        Ok(BackupSourceSelection::Authenticator(
            SelectedAuthenticator {
                source: ReviewedSource {
                    id,
                    ciphertext: ciphertext.clone(),
                },
                authenticator,
            },
        ))
    }
}

impl ReviewedBackupAttachment {
    /// Bind both sequences and the review policy to one authenticator document.
    ///
    /// ```compile_fail,E0308
    /// use nook_core::{LoginSecret, ReviewedBackupAttachment};
    /// fn attach_to_login(review: ReviewedBackupAttachment, login: LoginSecret) {
    ///     let _ = review.attach(login);
    /// }
    /// ```
    pub fn attach(
        self,
        selected: SelectedAuthenticator,
    ) -> SecretPayloadResult<ReviewedAuthenticatorPayload> {
        let SelectedAuthenticator {
            source,
            mut authenticator,
        } = selected;
        let attached = BackupCodeApplication {
            existing: &authenticator.backup_codes,
            incoming: &self.codes,
            mode: self.mode,
        }
        .apply()?;
        authenticator.backup_codes.zeroize();
        authenticator.backup_codes = attached;
        let authenticator = authenticator.normalize()?;
        let intended = Zeroizing::new(authenticator.backup_codes.clone());
        let data = SecretPayloadYaml::try_from(&SecretValue::Authenticator(authenticator))?;
        Ok(ReviewedAuthenticatorPayload {
            source,
            data,
            intended,
            review: self,
        })
    }
}

/// A caller cannot supply a different YAML document, intended sequence or policy.
pub struct ReviewedAuthenticatorPayload {
    source: ReviewedSource,
    data: SecretPayloadYaml,
    intended: Zeroizing<Vec<String>>,
    review: ReviewedBackupAttachment,
}

mod event;
pub use event::{
    AdmittedSecretAddition, FingerprintedSecretAddition, FingerprintedSecretReplacement,
    ReplacementProjection, SecretAdditionInput, SecretReplacementContent, SecretReplacementInput,
};

enum AddressedEdit {
    Ordinary {
        secret_type: SecretType,
        data: SecretPayloadYaml,
    },
    Reviewed(ReviewedAuthenticatorPayload),
}

struct AddressedReplacement {
    ids: ReplacementIds,
    edit: AddressedEdit,
}

/// Both IDs have passed strict user-record parsing.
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
        ReplacementIds::try_from(input)?.admit_ordinary(ReplacementPayload {
            declared: input.secret_type,
            yaml: input.data_yaml,
        })
    }
}

struct ReplacementPayload<'a> {
    declared: SecretType,
    yaml: &'a SecretPayloadYaml,
}

impl ReplacementIds {
    fn admit_ordinary(self, payload: ReplacementPayload<'_>) -> SessionResult<OrdinaryEdit<'_>> {
        match self.source.cmp(&self.destination) {
            Ordering::Equal => Err(SessionError::ReplacementIdUnchanged),
            Ordering::Less | Ordering::Greater => {
                payload.yaml.require_content()?;
                Ok(OrdinaryEdit { ids: self, payload })
            }
        }
    }
}

impl<'a> TryFrom<ReplacementPayload<'a>> for DecodedSecretPayload<'a> {
    type Error = SecretPayloadError;

    fn try_from(payload: ReplacementPayload<'a>) -> SecretPayloadResult<Self> {
        payload.yaml.decode_as(payload.declared)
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

        let DecodedSecretPayload { original, value } = DecodedSecretPayload::try_from(payload)?;
        let kind = SecretType::from(&value);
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
        self.prepare_ordinary(OrdinaryEdit::try_from(input)?)
    }

    fn prepare_ordinary(
        self,
        edit: OrdinaryEdit<'_>,
    ) -> SessionResult<PreparedEncryptedSecretReplacement<'a>> {
        let OrdinaryEdit { ids, payload } = edit;
        let slot = self.reserve(ids)?;
        let decoded = DecodedSecretPayload::try_from(payload)?;
        let kind = SecretType::from(&decoded.value);
        drop(decoded.value);
        let encrypted = decoded.original.encrypt(slot.session.crypto)?;
        Ok(PreparedEncryptedSecretReplacement {
            slot,
            kind,
            encrypted,
        })
    }

    /// Consume the same document used for fingerprinting and stage it for the durable append.
    fn prepare_replacement(
        self,
        input: AddressedReplacement,
    ) -> VaultResult<PreparedEncryptedSecretReplacement<'a>> {
        let AddressedReplacement { ids, edit } = input;
        match edit {
            AddressedEdit::Ordinary { secret_type, data } => {
                let admitted = ids.admit_ordinary(ReplacementPayload {
                    declared: secret_type,
                    yaml: &data,
                })?;
                Ok(self.prepare_ordinary(admitted)?)
            }
            AddressedEdit::Reviewed(change) => Ok(self
                .reserve(ids)?
                .stage_authenticator(&change)?
                .verify()?
                .into()),
        }
    }
}

impl<'a> ReplacementSlot<'a> {
    /// Reviewed edits check both live rows before admitting even the payload.
    fn stage_authenticator<'review>(
        self,
        change: &'review ReviewedAuthenticatorPayload,
    ) -> SessionResult<ProjectedAuthenticator<'a, 'review>> {
        // Re-check after reservation. A different source, including a replacement
        // at the same ID while the manager awaited storage, cannot consume this review.
        match self.session.state.secrets.get(&self.ids.source) {
            Some((SecretType::Authenticator, encrypted))
                if self.ids.source == change.source.id
                    && encrypted == &change.source.ciphertext => {}
            _ => return Err(ValidationError::AuthenticatorBackupCodesInvalid.into()),
        }
        change.data.require_content()?;
        let decoded = change.data.decode_as(SecretType::Authenticator)?;
        drop(decoded.value);
        let encrypted = decoded.original.encrypt(self.session.crypto)?;
        let mut projection = VaultMetaState::default();
        projection.secrets.insert(
            self.ids.destination.clone(),
            (SecretType::Authenticator, encrypted),
        );
        Ok(ProjectedAuthenticator {
            slot: self,
            projection,
            intended: change.intended.as_slice().into(),
            reviewed: change.review.codes.as_slice().into(),
            mode: change.review.mode,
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
struct VerifiedAuthenticatorReplacement<'a> {
    slot: ReplacementSlot<'a>,
    encrypted: StoredRecordPayload,
}

impl<'a> From<VerifiedAuthenticatorReplacement<'a>> for PreparedEncryptedSecretReplacement<'a> {
    fn from(verified: VerifiedAuthenticatorReplacement<'a>) -> Self {
        Self {
            slot: verified.slot,
            kind: SecretType::Authenticator,
            encrypted: verified.encrypted,
        }
    }
}

/// An admitted encrypted candidate holds the live projection exclusively until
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

    use super::{
        AddressedReplacement, AdmittedSecretAddition, BackupCodeReview, BackupSourceSelection,
        EncryptedSecretSession, ReplaceSecretInput, ReplacementProjection,
        ReviewedAuthenticatorPayload, ReviewedBackupAttachment, ReviewedSource,
        SecretAdditionInput, SecretReplacementContent, SecretReplacementInput,
    };
    use crate::{
        BackupCodeAttachMode, SecretPayloadYaml, SecretType, SecretValue, SessionError,
        VaultCrypto, VaultMetaState,
    };
    use crate::{SecretId, VaultOperation};

    #[test]
    fn verified_authenticator_replace_rolls_back_mismatch_and_commits_exact_codes()
    -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let old_id = SecretId::from_vault_record("secret_AuThOld0001");
        let new_id = SecretId::from_vault_record("secret_AuThNew0001");
        let mut authenticator = AuthenticatorSecret::try_from(
            "otpauth://totp/Nook:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Nook",
        )?;
        authenticator.backup_codes = vec!["old-code".to_owned()];
        let addition = AdmittedSecretAddition::try_from(SecretAdditionInput {
            id: old_id.clone().into(),
            secret_type: SecretType::Authenticator,
            data: SecretPayloadYaml::try_from(&SecretValue::Authenticator(authenticator))?,
        })?;
        let original = addition.fingerprint(&keys.secrets_key)?.seal(&crypto)?;
        let mut state = VaultMetaState::default();
        state.secrets.insert(
            original.id.clone(),
            (
                original.secret_type,
                crate::StoredSecretRecord::from(&original).value,
            ),
        );

        let intended = ["reviewed-code".to_owned()];
        let reviewed_change =
            |live: &VaultMetaState| -> anyhow::Result<ReviewedAuthenticatorPayload> {
                let review = ReviewedBackupAttachment::try_from(BackupCodeReview {
                    codes: intended.as_slice().into(),
                    mode: BackupCodeAttachMode::Replace,
                })?;
                let BackupSourceSelection::Authenticator(selected) = (ReplacementProjection {
                    live,
                    crypto: &crypto,
                })
                .select_authenticator(old_id.clone())?
                else {
                    anyhow::bail!("expected the original authenticator")
                };
                Ok(review.attach(selected)?)
            };
        let mut change = reviewed_change(&state)?;
        // Inject corruption behind the public boundary to exercise the final read-back guard.
        change.review.codes = zeroize::Zeroizing::new(vec!["wrong-code".to_owned()]);
        let replacement = |payload| SecretReplacementInput {
            new_id: new_id.clone().into(),
            content: SecretReplacementContent::ReviewedAuthenticator(payload),
        };
        let before = state.secrets.clone();
        assert!(matches!(
            EncryptedSecretSession {
                state: &mut state,
                crypto: &crypto
            }
            .prepare_replacement(AddressedReplacement::try_from(replacement(change))?),
            Err(VaultError::Session(SessionError::Validation(
                ValidationError::AuthenticatorBackupCodesInvalid
            )))
        ));
        assert_eq!(state.secrets, before);

        let operation = replacement(reviewed_change(&state)?)
            .fingerprint(&keys.secrets_key)?
            .stage(&ReplacementProjection {
                live: &state,
                crypto: &crypto,
            })?;
        let VaultOperation::SecretReplaced {
            old_id: replaced,
            new_secret,
        } = operation
        else {
            anyhow::bail!("expected a replacement event");
        };
        assert_eq!(state.secrets, before);
        assert_eq!(replaced, old_id);
        assert_eq!(new_secret.id, new_id);
        state.secrets.remove(&replaced);
        state.secrets.insert(
            new_secret.id.clone(),
            (
                new_secret.secret_type,
                crate::StoredSecretRecord::from(&new_secret).value,
            ),
        );
        let projected = VaultSecretSession::new(&state.secrets, &crypto).decrypt(&new_id)?;
        let SecretValue::Authenticator(projected_authenticator) = projected.data else {
            anyhow::bail!("expected projected authenticator")
        };
        assert!(
            projected_authenticator.backup_codes.eq(&intended),
            "persisted backup codes differ from the reviewed sequence"
        );
        assert!(!state.secrets.contains_key(&old_id));
        Ok(())
    }

    struct ReplacementFixture {
        state: VaultMetaState,
        crypto: VaultCrypto,
        yaml: SecretPayloadYaml,
    }

    impl ReplacementFixture {
        const OLD: &'static str = "secret_SMypl8K0w9Y";
        const NEW: &'static str = "secret_TMypl8K0w9Y";
        const OTHER: &'static str = "secret_UMypl8K0w9Y";

        fn new() -> anyhow::Result<Self> {
            let keys = VaultKeys::generate()?;
            let crypto = VaultCrypto::new(&keys.secrets_key)?;
            let original =
                SecretPayloadYaml::try_from(&SecretValue::Login(Self::login("original-only")))?;
            let yaml =
                SecretPayloadYaml::try_from(&SecretValue::Login(Self::login("replacement-only")))?;
            let mut state = VaultMetaState::default();
            for id in [Self::OLD, Self::OTHER] {
                state.secrets.insert(
                    SecretId::parse(id)?,
                    (
                        SecretType::Login,
                        original
                            .decode_as(SecretType::Login)?
                            .original
                            .encrypt(&crypto)?,
                    ),
                );
            }
            Ok(Self {
                state,
                crypto,
                yaml,
            })
        }

        fn malformed_review(&self, source: &str) -> anyhow::Result<AddressedReplacement> {
            // Simulate a damaged internal document to check row-error precedence.
            let (_, ciphertext) = self
                .state
                .secrets
                .get(&SecretId::parse(Self::OLD)?)
                .ok_or_else(|| anyhow::anyhow!("source fixture missing"))?;
            let content =
                SecretReplacementContent::ReviewedAuthenticator(ReviewedAuthenticatorPayload {
                    source: ReviewedSource {
                        id: SecretId::parse(source)?,
                        ciphertext: ciphertext.clone(),
                    },
                    data: SecretPayloadYaml::from(String::new()),
                    intended: zeroize::Zeroizing::new(Vec::new()),
                    review: ReviewedBackupAttachment {
                        codes: zeroize::Zeroizing::new(Vec::new()),
                        mode: BackupCodeAttachMode::Replace,
                    },
                });
            Ok(AddressedReplacement::try_from(SecretReplacementInput {
                new_id: SecretId::parse(Self::OLD)?.into(),
                content,
            })?)
        }

        fn login(password: &str) -> LoginSecret {
            LoginSecret {
                website_url: "https://example.com".into(),
                username: "alice".into(),
                password: password.into(),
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
            SecretValue::Login(ReplacementFixture::login("replacement-only"))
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
            data_yaml: &SecretPayloadYaml::from(String::new()),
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
        let request = fixture.malformed_review(ReplacementFixture::OLD)?;
        let result = EncryptedSecretSession {
            state: &mut fixture.state,
            crypto: &fixture.crypto,
        }
        .prepare_replacement(request);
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
        let request = fixture.malformed_review(ReplacementFixture::NEW)?;
        let result = EncryptedSecretSession {
            state: &mut fixture.state,
            crypto: &fixture.crypto,
        }
        .prepare_replacement(request);
        let Err(VaultError::Session(SessionError::SecretNotFound { id })) = result else {
            anyhow::bail!("reviewed admission must look up the source first");
        };
        assert_eq!(id, SecretId::parse(ReplacementFixture::NEW)?);
        assert_eq!(fixture.state.secrets, before);
        Ok(())
    }

    #[test]
    fn changed_authenticator_cannot_consume_an_earlier_review() -> anyhow::Result<()> {
        let mut fixture = ReplacementFixture::new()?;
        let id = SecretId::parse(ReplacementFixture::OLD)?;
        let seal = |uri: &str| -> anyhow::Result<_> {
            let yaml = SecretPayloadYaml::try_from(&SecretValue::Authenticator(
                AuthenticatorSecret::try_from(uri)?,
            ))?;
            let ciphertext = yaml
                .decode_as(SecretType::Authenticator)?
                .original
                .encrypt(&fixture.crypto)?;
            Ok((SecretType::Authenticator, ciphertext))
        };
        fixture.state.secrets.insert(
            id.clone(),
            seal("otpauth://totp/Nook:old?secret=JBSWY3DPEHPK3PXP&issuer=Nook")?,
        );
        let BackupSourceSelection::Authenticator(source) = (ReplacementProjection {
            live: &fixture.state,
            crypto: &fixture.crypto,
        })
        .select_authenticator(id.clone())?
        else {
            anyhow::bail!("expected the selected authenticator")
        };
        let review = ReviewedBackupAttachment::try_from(BackupCodeReview {
            codes: ["new-code".to_owned()].as_slice().into(),
            mode: BackupCodeAttachMode::Replace,
        })?;
        let input = AddressedReplacement::try_from(SecretReplacementInput {
            new_id: SecretId::parse(ReplacementFixture::NEW)?.into(),
            content: SecretReplacementContent::ReviewedAuthenticator(review.attach(source)?),
        })?;

        fixture.state.secrets.insert(
            id,
            seal("otpauth://totp/Nook:changed?secret=JBSWY3DPEHPK3PXP&issuer=Nook")?,
        );
        let before = fixture.state.secrets.clone();
        assert!(matches!(
            EncryptedSecretSession {
                state: &mut fixture.state,
                crypto: &fixture.crypto
            }
            .prepare_replacement(input),
            Err(VaultError::Session(SessionError::Validation(
                ValidationError::AuthenticatorBackupCodesInvalid
            )))
        ));
        assert_eq!(fixture.state.secrets, before);
        Ok(())
    }

    #[test]
    fn non_authenticator_projection_cannot_admit_reviewed_replacement() -> anyhow::Result<()> {
        let fixture = ReplacementFixture::new()?;
        let source = ReplacementProjection {
            live: &fixture.state,
            crypto: &fixture.crypto,
        }
        .select_authenticator(SecretId::parse(ReplacementFixture::OLD)?)?;
        assert!(matches!(source, BackupSourceSelection::Other));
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
            data_yaml: &SecretPayloadYaml::from("[".to_owned()),
        });
        assert!(
            result.is_err(),
            "malformed YAML must not produce an admitted candidate"
        );
        assert_eq!(fixture.state.secrets, before);
        Ok(())
    }
}
