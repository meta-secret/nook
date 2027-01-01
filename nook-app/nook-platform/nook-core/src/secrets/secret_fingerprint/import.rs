//! Accepted provider items are coalesced before opening any live vault records.
//! One borrowed session supplies both the HMAC key and the cipher for every step.

mod catalog;
mod matching;

use crate::{
    EncryptedSecretPayload, MultiDeviceError, SecretId, SecretPayloadError, SecretValue,
    ValidationError, VaultCryptoError, VaultOperation,
};
use catalog::ImportCatalogBuilder;
use matching::{ImportCandidate, ImportDecision};
use std::vec;
use zeroize::Zeroizing;

pub use catalog::{ImportCatalog, ImportCatalogMode};
pub use matching::{ImportProjection, LiveSecretIndex};

#[derive(Debug, thiserror::Error)]
pub enum SecretImportError {
    #[error(transparent)]
    Validation(#[from] ValidationError),
    #[error(transparent)]
    Crypto(#[from] VaultCryptoError),
    #[error(transparent)]
    Payload(#[from] SecretPayloadError),
    #[error(transparent)]
    GenerateId(#[from] MultiDeviceError),
    #[error("Secret import coalescing index was invalid.")]
    InvalidBatchPosition,
    #[error("Multiple live records match the imported passkey.")]
    AmbiguousPasskey,
    #[error("Secret {0} is missing its type.")]
    MissingType(SecretId),
    #[error("Stored secret does not match its import fingerprints.")]
    MismatchedRecord,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, derive_more::From, tsify::Tsify)]
#[tsify(type = "number")]
pub struct SecretImportDuplicateCount(usize);

impl serde::Serialize for SecretImportDuplicateCount {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(count) = self;
        serializer.serialize_u32(u32::try_from(*count).unwrap_or(u32::MAX))
    }
}

impl SecretImportDuplicateCount {
    /// Emit only the source labels and aggregate counts, after the commit.
    pub fn log_completion(
        self,
        action: &'static str,
        source: &'static str,
        imported: crate::SecretRecordCount,
        skipped_unsupported: crate::SecretImportUnsupportedRecordCount,
    ) {
        let Self(skipped_duplicates) = self;
        tracing::info!(
            target: "nook_wasm::manager::secrets::secret_import",
            scope = "wasm-secrets",
            action = action,
            import_source = source,
            imported = usize::from(imported),
            skipped_unsupported = usize::from(skipped_unsupported),
            skipped_duplicates = skipped_duplicates,
            "Secret import completed"
        );
    }

    #[must_use]
    fn including_duplicate(self) -> Self {
        let Self(count) = self;
        Self(count + 1)
    }
}

/// Own all the accepted plaintext before the first asynchronous vault access.
/// Cancellation or rejection also wipes the items that were never visited.
pub struct IncomingSecretImport(Vec<Zeroizing<SecretValue>>);

impl From<Vec<SecretValue>> for IncomingSecretImport {
    fn from(items: Vec<SecretValue>) -> Self {
        Self(items.into_iter().map(Zeroizing::new).collect())
    }
}

pub struct CoalescedSecretImport<'vault> {
    items: Vec<ImportCandidate<'vault>>,
    skipped_duplicates: SecretImportDuplicateCount,
}

pub struct ImportTarget {
    pub live: LiveSecretIndex,
    pub catalog: ImportCatalogMode,
}

/// No operations are released until the last candidate succeeds.
pub struct PendingSecretImport<'vault> {
    next: ImportCandidate<'vault>,
    items: vec::IntoIter<ImportCandidate<'vault>>,
    live: LiveSecretIndex,
    operations: Vec<VaultOperation>,
    catalog: ImportCatalogBuilder,
    skipped_duplicates: SecretImportDuplicateCount,
}

/// A pending item cannot release operations, even if earlier items succeeded.
///
/// ```compile_fail,E0277
/// use nook_core::{SecretImportChanges, SecretImportStep};
/// fn premature(step: SecretImportStep<'_>) {
///     if let SecretImportStep::Pending(pending) = step {
///         SecretImportChanges::from(*pending);
///     }
/// }
/// ```
pub enum SecretImportStep<'vault> {
    Pending(Box<PendingSecretImport<'vault>>),
    Complete(PreparedSecretImport),
}

/// Only completing the entire batch can prepare operations for publication.
///
/// ```compile_fail,E0451
/// use nook_core::PreparedSecretImport;
/// fn replace_operations(batch: PreparedSecretImport) -> PreparedSecretImport {
///     PreparedSecretImport { operations: vec![], ..batch }
/// }
/// ```
pub struct PreparedSecretImport {
    operations: Vec<VaultOperation>,
    catalog: ImportCatalogBuilder,
    skipped_duplicates: SecretImportDuplicateCount,
}

pub enum SecretImportChanges {
    Unchanged,
    Append {
        operations: Vec<VaultOperation>,
        catalog: ImportCatalog,
    },
}

impl<'vault> CoalescedSecretImport<'vault> {
    #[must_use]
    pub fn against(self, target: ImportTarget) -> SecretImportStep<'vault> {
        let operations = Vec::with_capacity(self.items.len());
        let mut items = self.items.into_iter();
        let catalog = target.catalog.into();
        let skipped_duplicates = self.skipped_duplicates;
        match items.next() {
            Some(next) => SecretImportStep::Pending(Box::new(PendingSecretImport {
                next,
                items,
                live: target.live,
                operations,
                catalog,
                skipped_duplicates,
            })),
            None => SecretImportStep::Complete(PreparedSecretImport {
                operations,
                catalog,
                skipped_duplicates,
            }),
        }
    }
}

impl<'vault> PendingSecretImport<'vault> {
    /// Process one item so a browser can yield between bounded groups of items.
    pub fn advance(mut self: Box<Self>) -> Result<SecretImportStep<'vault>, SecretImportError> {
        let classified = self.live.classify(self.next)?;
        self.live = classified.live;
        match classified.decision {
            ImportDecision::Duplicate => {
                self.skipped_duplicates = self.skipped_duplicates.including_duplicate();
            }
            ImportDecision::Create(creation) => {
                let encrypted = creation.encrypt(self.catalog)?;
                self.catalog = encrypted.catalog;
                self.operations.push(VaultOperation::SecretCreated {
                    secret: encrypted.secret,
                });
            }
            ImportDecision::Replace {
                old_id,
                replacement,
            } => {
                let encrypted = replacement.encrypt(self.catalog)?;
                self.catalog = encrypted.catalog;
                self.operations.push(VaultOperation::SecretReplaced {
                    old_id,
                    new_secret: encrypted.secret,
                });
            }
        }
        Ok(match self.items.next() {
            Some(next) => {
                self.next = next;
                SecretImportStep::Pending(self)
            }
            None => SecretImportStep::Complete(PreparedSecretImport {
                operations: self.operations,
                catalog: self.catalog,
                skipped_duplicates: self.skipped_duplicates,
            }),
        })
    }
}

struct EncryptedImport {
    secret: EncryptedSecretPayload,
    catalog: ImportCatalogBuilder,
}

impl PreparedSecretImport {
    #[must_use]
    pub fn skipped_duplicates(&self) -> SecretImportDuplicateCount {
        self.skipped_duplicates
    }
}

impl From<PreparedSecretImport> for SecretImportChanges {
    fn from(prepared: PreparedSecretImport) -> Self {
        match prepared.operations.as_slice() {
            [] => Self::Unchanged,
            [_, ..] => Self::Append {
                operations: prepared.operations,
                catalog: prepared.catalog.into(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault_session::DecryptedSecretYaml;
    use crate::{
        AgeArmoredCiphertext, ApiKeySecret, EncodedSearchCatalogHint, EventGraph, EventId,
        LoginSecret, PasskeyRegistrationRequest, PasskeyRelyingParty, PasskeySecret, PasskeyUser,
        PasskeyUserVerification, ProjectedSecret, ProjectedSecretLifecycle, ProjectedSecretOrigin,
        RecordTypeDeclarationV1, SecretFingerprint, SecretPayloadYaml, SecretType,
        SecureNoteSecret, StoredRecordPayload, StoredSecretRecord, VaultKeys, VaultProjection,
        VaultSessionCrypto,
    };

    struct ImportFixture {
        vault: VaultSessionCrypto,
    }

    struct ImportCase {
        items: Vec<SecretValue>,
        live: Vec<ProjectedSecret>,
    }

    impl ImportFixture {
        fn unlocked() -> anyhow::Result<Self> {
            Ok(Self {
                vault: VaultSessionCrypto::try_from(VaultKeys::generate()?)?,
            })
        }

        fn projected(payload: &EncryptedSecretPayload) -> anyhow::Result<ProjectedSecret> {
            Ok(ProjectedSecret {
                record: StoredSecretRecord::from(payload),
                identity_fingerprint: payload.identity_fingerprint.clone(),
                fingerprint: payload.fingerprint.clone(),
                created_by: EventId::from_sha256_hex(&"aa".repeat(32))?,
                lifecycle: ProjectedSecretLifecycle::Live,
                origin: ProjectedSecretOrigin::Created,
            })
        }

        fn stored(&self, value: &SecretValue) -> anyhow::Result<ProjectedSecret> {
            let key = &self.vault.keys().secrets_key;
            Self::projected(&EncryptedSecretPayload {
                id: SecretId::generate()?,
                secret_type: SecretType::from(value),
                ciphertext: self
                    .vault
                    .crypto()
                    .encrypt_value(SecretPayloadYaml::try_from(value)?)?
                    .into(),
                identity_fingerprint: value.identity_fingerprint(key)?.into(),
                fingerprint: value.fingerprint(key)?.into(),
            })
        }

        fn open(&self, payload: &EncryptedSecretPayload) -> anyhow::Result<SecretValue> {
            let armor = AgeArmoredCiphertext::try_from(&StoredSecretRecord::from(payload).value)?;
            let plaintext = self.vault.crypto().decrypt_value(&armor)?;
            let value = SecretValue::try_from(DecryptedSecretYaml {
                kind: payload.secret_type,
                plaintext,
            })?;
            let key = &self.vault.keys().secrets_key;
            assert_eq!(
                payload.identity_fingerprint,
                SecretFingerprint::from(value.identity_fingerprint(key)?)
            );
            assert_eq!(
                payload.fingerprint,
                SecretFingerprint::from(value.fingerprint(key)?)
            );
            Ok(value)
        }

        fn prepare(&self, case: ImportCase) -> Result<PreparedSecretImport, SecretImportError> {
            let mut projection = VaultProjection::default();
            for secret in case.live {
                projection.secrets.insert(secret.record.key.clone(), secret);
            }
            let batch = IncomingSecretImport::from(case.items).coalesce(&self.vault)?;
            let mut step = batch.against(ImportTarget {
                live: LiveSecretIndex::from(ImportProjection {
                    projection,
                    graph: &EventGraph::new(),
                }),
                catalog: ImportCatalogMode::Collect,
            });
            loop {
                match step {
                    SecretImportStep::Complete(prepared) => return Ok(prepared),
                    SecretImportStep::Pending(pending) => step = pending.advance()?,
                }
            }
        }

        fn login(password: &str) -> SecretValue {
            SecretValue::Login(LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: "alice".to_owned(),
                password: password.to_owned(),
                notes: "note\n\n## 1Password\n- Security.TOTP: abc".to_owned(),
            })
        }

        fn note(text: &str) -> SecretValue {
            SecretValue::SecureNote(SecureNoteSecret {
                title: "Recovery".to_owned(),
                note: text.to_owned(),
            })
        }

        fn passkey() -> anyhow::Result<PasskeySecret> {
            use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
            let request = PasskeyRegistrationRequest {
                origin: "https://example.com".to_owned(),
                challenge: URL_SAFE_NO_PAD.encode([3_u8; 32]),
                relying_party: PasskeyRelyingParty {
                    id: "example.com".to_owned(),
                    name: "Example".to_owned(),
                },
                user: PasskeyUser {
                    id: URL_SAFE_NO_PAD.encode([4_u8; 16]),
                    name: "alice".to_owned(),
                    display_name: "Alice".to_owned(),
                },
                algorithms: vec![-7],
                exclude_credentials: Vec::new(),
                resident_key_required: true,
                user_verification: PasskeyUserVerification::Required,
            };
            Ok(request.prepare(&[])?.generate()?.credential)
        }
    }

    #[test]
    fn matching_login_appends_provider_fields_once_and_preserves_local_credentials()
    -> anyhow::Result<()> {
        let fixture = ImportFixture::unlocked()?;
        let mut local = LoginSecret {
            website_url: " https://example.com ".to_owned(),
            username: " alice ".to_owned(),
            password: "secret".to_owned(),
            notes: "A\né\n\n## Bitwarden\n- field.PIN: 1234".to_owned(),
        };
        // A repeated CR before Unicode changes byte offsets during normalization.
        let mut incoming = ImportFixture::login("secret");
        let SecretValue::Login(login) = &mut incoming else {
            anyhow::bail!("Missing incoming login");
        };
        login.notes = "A\r\r\né\n\n## 1Password\n- Security.TOTP: abc".to_owned();
        let stored = fixture.stored(&SecretValue::Login(local.clone()))?;
        let id = stored.record.key.clone();
        let prepared = fixture.prepare(ImportCase {
            items: vec![incoming.clone()],
            live: vec![stored],
        })?;
        assert_eq!(prepared.skipped_duplicates(), 0.into());
        let SecretImportChanges::Append {
            operations,
            catalog: ImportCatalog::Rows(rows),
        } = SecretImportChanges::from(prepared)
        else {
            anyhow::bail!("Expected an encrypted import with catalog rows");
        };
        let [VaultOperation::SecretReplaced { old_id, new_secret }] = operations.as_slice() else {
            anyhow::bail!("Expected one login replacement");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(old_id, &id);
        assert_ne!(old_id, &new_secret.id);
        local
            .notes
            .push_str("\n\n## 1Password\n- Security.TOTP: abc");
        assert!(
            fixture.open(new_secret)?.eq(&SecretValue::Login(local)),
            "imported secret differed from the expected record"
        );
        let repeated = fixture.prepare(ImportCase {
            items: vec![incoming],
            live: vec![ImportFixture::projected(new_secret)?],
        })?;
        assert_eq!(repeated.skipped_duplicates(), 1.into());
        assert!(matches!(
            SecretImportChanges::from(repeated),
            SecretImportChanges::Unchanged
        ));
        Ok(())
    }

    #[test]
    fn batch_and_stored_note_matches_keep_the_title_and_provider_order() -> anyhow::Result<()> {
        let fixture = ImportFixture::unlocked()?;
        let mut note = SecureNoteSecret {
            title: " Recovery ".to_owned(),
            note: "same note\n\n## Bitwarden\n- field.folder: Personal".to_owned(),
        };
        let prepared = fixture.prepare(ImportCase {
            items: vec![
                ImportFixture::note("same note\n\n## LastPass\n- group: Personal"),
                ImportFixture::note("same note\n\n## Proton Pass\n- vault: Personal"),
            ],
            live: vec![fixture.stored(&SecretValue::SecureNote(note.clone()))?],
        })?;
        assert_eq!(prepared.skipped_duplicates(), 1.into());
        let SecretImportChanges::Append { operations, .. } = SecretImportChanges::from(prepared)
        else {
            anyhow::bail!("Missing enriched note");
        };
        let [VaultOperation::SecretReplaced { new_secret, .. }] = operations.as_slice() else {
            anyhow::bail!("Expected a single note replacement");
        };
        note.note
            .push_str("\n\n## LastPass\n- group: Personal\n\n## Proton Pass\n- vault: Personal");
        assert!(
            fixture.open(new_secret)?.eq(&SecretValue::SecureNote(note)),
            "imported secret differed from the expected record"
        );
        Ok(())
    }

    #[test]
    fn changed_password_and_new_item_create_in_source_order_while_api_key_duplicates_skip()
    -> anyhow::Result<()> {
        let fixture = ImportFixture::unlocked()?;
        let mut api = ApiKeySecret {
            website_url: "https://example.com".to_owned(),
            key: "synthetic".to_owned(),
            expires_at: "today".to_owned(),
        };
        let stored_key = fixture.stored(&SecretValue::ApiKey(api.clone()))?;
        api.expires_at = "tomorrow".to_owned();
        let previous = fixture.stored(&ImportFixture::login("old"))?;
        let prepared = fixture.prepare(ImportCase {
            items: vec![
                ImportFixture::login("new"),
                SecretValue::ApiKey(api.clone()),
                ImportFixture::note("recovery code"),
                SecretValue::ApiKey(api),
            ],
            live: vec![previous.clone(), stored_key],
        })?;
        assert_eq!(prepared.skipped_duplicates(), 2.into());
        let SecretImportChanges::Append {
            operations,
            catalog: ImportCatalog::Rows(rows),
        } = SecretImportChanges::from(prepared)
        else {
            anyhow::bail!("Expected two new encrypted records");
        };
        let [
            VaultOperation::SecretCreated { secret: changed },
            VaultOperation::SecretCreated { secret: new },
        ] = operations.as_slice()
        else {
            anyhow::bail!("Changed password should create another version");
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(changed.identity_fingerprint, previous.identity_fingerprint);
        assert_ne!(changed.fingerprint, previous.fingerprint);
        assert!(
            fixture.open(changed)?.eq(&ImportFixture::login("new")),
            "imported secret differed from the expected record"
        );
        assert!(
            fixture.open(new)?.eq(&ImportFixture::note("recovery code")),
            "imported secret differed from the expected record"
        );
        Ok(())
    }

    #[test]
    fn passkey_batch_selects_highest_counter_and_keeps_local_labels_and_flags() -> anyhow::Result<()>
    {
        let fixture = ImportFixture::unlocked()?;
        let mut local = ImportFixture::passkey()?;
        local.signature_count = 4.into();
        let stored = fixture.stored(&SecretValue::Passkey(local.clone()))?;
        let mut stale = local.clone();
        stale.signature_count = 1.into();
        let skipped = fixture.prepare(ImportCase {
            items: vec![SecretValue::Passkey(stale.clone())],
            live: vec![stored.clone()],
        })?;
        assert_eq!(skipped.skipped_duplicates(), 1.into());
        assert!(matches!(
            SecretImportChanges::from(skipped),
            SecretImportChanges::Unchanged
        ));
        let mut newer = local.clone();
        newer.signature_count = u32::MAX.into();
        newer.user_name = "renamed".to_owned();
        newer.backup_state = false;
        let prepared = fixture.prepare(ImportCase {
            items: vec![
                SecretValue::Passkey(stale.clone()),
                SecretValue::Passkey(newer),
                SecretValue::Passkey(stale),
            ],
            live: vec![stored.clone()],
        })?;
        assert_eq!(prepared.skipped_duplicates(), 2.into());
        let SecretImportChanges::Append { operations, .. } = SecretImportChanges::from(prepared)
        else {
            anyhow::bail!("Missing passkey update");
        };
        let [VaultOperation::SecretReplaced { old_id, new_secret }] = operations.as_slice() else {
            anyhow::bail!("Expected one encrypted counter update");
        };
        assert_eq!(old_id, &stored.record.key);
        assert_eq!(new_secret.identity_fingerprint, stored.identity_fingerprint);
        assert_ne!(new_secret.fingerprint, stored.fingerprint);
        local.signature_count = u32::MAX.into();
        assert!(
            fixture.open(new_secret)?.eq(&SecretValue::Passkey(local)),
            "imported secret differed from the expected record"
        );
        Ok(())
    }

    #[test]
    fn passkey_user_or_key_conflicts_abort_the_batch_and_stored_match() -> anyhow::Result<()> {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        let fixture = ImportFixture::unlocked()?;
        let local = ImportFixture::passkey()?;
        let mut wrong_handle = local.clone();
        wrong_handle.user_handle = URL_SAFE_NO_PAD.encode([9_u8; 16]);
        let mut wrong_key = ImportFixture::passkey()?;
        wrong_key.credential_id.clone_from(&local.credential_id);
        let local = SecretValue::Passkey(local);
        let stored = fixture.stored(&local)?;
        for conflict in [wrong_handle, wrong_key] {
            let imported = SecretValue::Passkey(conflict);
            let batch = IncomingSecretImport::from(vec![local.clone(), imported.clone()]);
            assert!(matches!(
                batch.coalesce(&fixture.vault),
                Err(SecretImportError::Payload(
                    SecretPayloadError::InvalidPasskey { .. }
                ))
            ));
            let result = fixture.prepare(ImportCase {
                items: vec![ImportFixture::note("first item"), imported],
                live: vec![stored.clone()],
            });
            assert!(matches!(
                result,
                Err(SecretImportError::Payload(
                    SecretPayloadError::InvalidPasskey { .. }
                ))
            ));
        }
        Ok(())
    }

    #[test]
    fn ambiguous_saved_passkeys_never_select_an_arbitrary_record() -> anyhow::Result<()> {
        let fixture = ImportFixture::unlocked()?;
        let item = SecretValue::Passkey(ImportFixture::passkey()?);
        let result = fixture.prepare(ImportCase {
            live: vec![fixture.stored(&item)?, fixture.stored(&item)?],
            items: vec![item],
        });
        assert!(matches!(result, Err(SecretImportError::AmbiguousPasskey)));
        Ok(())
    }

    #[test]
    fn stored_tags_must_describe_the_decrypted_item_before_it_can_be_enriched() -> anyhow::Result<()>
    {
        let fixture = ImportFixture::unlocked()?;
        let expected = ImportFixture::login("same");
        let stored = fixture.stored(&expected)?;
        let mut other_account = ImportFixture::login("same");
        let SecretValue::Login(login) = &mut other_account else {
            anyhow::bail!("Missing login");
        };
        login.username = "bob".to_owned();
        for different in [ImportFixture::login("changed"), other_account] {
            let mut mislabeled = stored.clone();
            mislabeled.record.value = fixture.stored(&different)?.record.value;
            let result = fixture.prepare(ImportCase {
                items: vec![expected.clone()],
                live: vec![mislabeled],
            });
            assert!(matches!(result, Err(SecretImportError::MismatchedRecord)));
        }
        Ok(())
    }

    #[test]
    fn a_malformed_match_aborts_even_after_an_earlier_creation() -> anyhow::Result<()> {
        let fixture = ImportFixture::unlocked()?;
        let item = ImportFixture::login("secret");
        let mut stored = fixture.stored(&item)?;
        let mut missing_type = stored.clone();
        missing_type.record.secret_type = RecordTypeDeclarationV1::Undeclared;
        let result = fixture.prepare(ImportCase {
            items: vec![ImportFixture::note("first item"), item.clone()],
            live: vec![missing_type],
        });
        assert!(
            matches!(result, Err(SecretImportError::MissingType(id)) if id == stored.record.key)
        );
        let other_vault = ImportFixture::unlocked()?;
        stored.record.value = other_vault.stored(&item)?.record.value;
        assert!(matches!(
            fixture.prepare(ImportCase {
                items: vec![item.clone()],
                live: vec![stored.clone()],
            }),
            Err(SecretImportError::Crypto(_))
        ));
        stored.record.value =
            StoredRecordPayload::from(fixture.vault.crypto().encrypt_value("malformed")?);
        assert!(matches!(
            fixture.prepare(ImportCase {
                items: vec![item],
                live: vec![stored],
            }),
            Err(SecretImportError::Payload(SecretPayloadError::InvalidLogin))
        ));
        Ok(())
    }

    #[test]
    fn an_oversized_row_disables_the_hint_and_keeps_the_import() -> anyhow::Result<()> {
        let fixture = ImportFixture::unlocked()?;
        let prepared = fixture.prepare(ImportCase {
            items: vec![SecretValue::SecureNote(SecureNoteSecret {
                title: "Large note".to_owned(),
                note: "a".repeat(EncodedSearchCatalogHint::MAX_BYTES),
            })],
            live: Vec::new(),
        })?;
        let SecretImportChanges::Append {
            operations,
            catalog: ImportCatalog::Disabled,
        } = SecretImportChanges::from(prepared)
        else {
            anyhow::bail!("Expected the encrypted import without its hint");
        };
        assert!(matches!(
            operations.as_slice(),
            [VaultOperation::SecretCreated { .. }]
        ));
        Ok(())
    }
}
