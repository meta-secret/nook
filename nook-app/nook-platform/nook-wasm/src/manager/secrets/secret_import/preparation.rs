use super::NookVaultManager;
use crate::manager::search_catalog::extension_hint::{
    ImportedSearchCatalogHintSource, NookEncryptedSearchCatalogHint,
};
use crate::{NookError, NookImportResult};
use nook_core::{SecretImportUnsupportedRecordCount, VaultOperation, VaultType};

#[path = "source.rs"]
mod source;
use gloo_timers::future;
use nook_core::{
    AgeArmoredCiphertext, EncodedSearchCatalogHint, ImportedSearchCatalogRow,
    ImportedSearchCatalogRowSource, RecordTypeDeclarationV1, SecretValue, SymmetricKey,
};
pub(super) use source::SecretImportSource;
use source::{ImportedRecords, StartedImport};
use std::collections::{HashMap, HashSet};
use std::iter;
use std::time::Duration;

struct BrowserImportBatchOffset(usize);

impl BrowserImportBatchOffset {
    const ITEMS_PER_TASK: usize = 16;

    async fn yield_browser_task(self) {
        if let 0 = self.0 % Self::ITEMS_PER_TASK {
            future::sleep(Duration::ZERO).await;
        }
    }
}

type ImportVersions = HashMap<
    nook_core::SecretFingerprint,
    Vec<(nook_core::StoredSecretRecord, nook_core::SecretFingerprint)>,
>;
type ImportDedupState = Vec<(
    nook_core::StoredSecretRecord,
    nook_core::SecretFingerprint,
    nook_core::SecretFingerprint,
)>;

struct CoalescedSecretImport {
    items: Vec<SecretValue>,
    duplicates: usize,
}

struct ReconciledImport {
    writes: ImportWrites,
    skipped_duplicates: usize,
}

enum ImportWrites {
    Unchanged,
    Changes(Box<ImportedSecretBatch>),
}

struct ImportedSecretBatch {
    first: ImportedSecretChange,
    remaining: Vec<ImportedSecretChange>,
    catalog: ImportSearchCatalog,
}

enum ImportedSecretChange {
    Create {
        secret: nook_core::EncryptedSecretPayload,
    },
    Replace {
        old_id: nook_core::SecretId,
        new_secret: nook_core::EncryptedSecretPayload,
    },
}

struct ImportPreparation<'a> {
    secrets_key: &'a SymmetricKey,
    dedup_state: ImportDedupState,
    crypto: &'a nook_core::VaultCrypto,
    catalog: ImportSearchCatalog,
}

struct ImportItemReconciliation<'a> {
    value: SecretValue,
    existing_by_identity: &'a ImportVersions,
    seen_versions: &'a mut HashSet<nook_core::SecretFingerprint>,
    crypto: &'a nook_core::VaultCrypto,
    secrets_key: &'a SymmetricKey,
    catalog: &'a mut ImportSearchCatalog,
}

enum ImportSearchCatalog {
    Disabled,
    Collecting {
        rows: Vec<ImportedSearchCatalogRow>,
        remaining_bytes: usize,
    },
}

impl ImportSearchCatalog {
    const fn collecting() -> Self {
        Self::Collecting {
            rows: Vec::new(),
            remaining_bytes: EncodedSearchCatalogHint::MAX_BYTES,
        }
    }

    fn record(&mut self, source: ImportedSearchCatalogRowSource<'_>) {
        let Self::Collecting {
            rows,
            remaining_bytes,
        } = self
        else {
            return;
        };
        // The original armor accounts for the imported value's bytes without
        // serializing its new catalog row. Reserve space for digest and HMAC
        // fields. The sealed envelope also has its own exact byte limit.
        const ROW_OVERHEAD_BYTES: usize = 128;
        let cost = source
            .ciphertext
            .as_str()
            .len()
            .saturating_add(ROW_OVERHEAD_BYTES);
        let Some(remaining) = remaining_bytes.checked_sub(cost) else {
            *self = Self::Disabled;
            return;
        };
        *remaining_bytes = remaining;
        rows.push(ImportedSearchCatalogRow::from_encrypted_import(source));
    }
}

impl CoalescedSecretImport {
    fn group_import_fingerprints(
        dedup_state: Vec<(
            nook_core::StoredSecretRecord,
            nook_core::SecretFingerprint,
            nook_core::SecretFingerprint,
        )>,
        incoming_count: usize,
    ) -> ImportVersions {
        let mut by_identity = HashMap::with_capacity(dedup_state.len() + incoming_count);
        for (record, identity_fingerprint, fingerprint) in dedup_state {
            by_identity
                .entry(identity_fingerprint)
                .or_insert_with(Vec::new)
                .push((record, fingerprint));
        }
        by_identity
    }
}

enum ImportItemOutcome {
    Duplicate,
    Operation(ImportedSecretChange),
}

impl CoalescedSecretImport {
    fn new(
        items: Vec<nook_core::SecretValue>,
        secrets_key: &SymmetricKey,
    ) -> Result<Self, NookError> {
        let mut coalesced: Vec<nook_core::SecretValue> = Vec::with_capacity(items.len());
        let mut indexes: HashMap<nook_core::SecretFingerprint, usize> =
            HashMap::with_capacity(items.len());
        let mut duplicates = 0;
        for mut value in items {
            let fingerprint = value.import_fingerprint(secrets_key)?;
            if let Some(index) = indexes.get(&fingerprint).copied() {
                let Some(existing) = coalesced.get_mut(index) else {
                    return Err(NookError::Database(
                        "Secret import coalescing index was invalid.".to_owned(),
                    ));
                };
                let enriched = existing.reconcile_import(&value);
                existing.zeroize_plaintext();
                value.zeroize_plaintext();
                *existing = enriched?;
                duplicates += 1;
            } else {
                indexes.insert(fingerprint, coalesced.len());
                coalesced.push(value);
            }
        }
        Ok(Self {
            items: coalesced,
            duplicates,
        })
    }

    fn reconcile_import_item(
        request: ImportItemReconciliation<'_>,
    ) -> Result<ImportItemOutcome, NookError> {
        let ImportItemReconciliation {
            mut value,
            existing_by_identity,
            seen_versions,
            crypto,
            secrets_key,
            catalog,
        } = request;
        let identity_fingerprint = value.identity_fingerprint(secrets_key)?;
        let fingerprint = value.fingerprint(secrets_key)?;
        let versions = existing_by_identity
            .get(&identity_fingerprint)
            .map_or(&[][..], Vec::as_slice);
        let matched = match (&value, versions) {
            (SecretValue::Passkey(_), [only]) => Some(only),
            (SecretValue::Passkey(_), [_, _, ..]) => {
                value.zeroize_plaintext();
                return Err(NookError::Database(
                    "Multiple live records match the imported passkey.".to_owned(),
                ));
            }
            _ => versions
                .iter()
                .find(|(_, existing)| existing == &fingerprint),
        };
        if let Some((record, _)) = matched {
            let RecordTypeDeclarationV1::Secret(secret_type) = record.secret_type else {
                return Err(NookError::Database(format!(
                    "Secret {} is missing its type.",
                    record.key
                )));
            };
            let ciphertext = AgeArmoredCiphertext::parse(record.value.as_str())?;
            let mut plaintext = crypto.decrypt_value(&ciphertext)?;
            let mut existing = SecretValue::from_yaml_str(secret_type, plaintext.as_str())?;
            plaintext.zeroize_plaintext();
            let enriched = existing.reconcile_import(&value);
            value.zeroize_plaintext();
            let mut enriched = enriched.inspect_err(|_| existing.zeroize_plaintext())?;
            let outcome = if enriched == existing {
                ImportItemOutcome::Duplicate
            } else {
                let fingerprint = enriched.fingerprint(secrets_key)?;
                let mut yaml = enriched.to_yaml()?;
                let ciphertext = crypto.encrypt_value(yaml.as_str())?;
                yaml.zeroize_plaintext();
                let new_id = nook_core::SecretId::generate()?;
                catalog.record(ImportedSearchCatalogRowSource {
                    id: &new_id,
                    value: &enriched,
                    ciphertext: &ciphertext,
                });
                ImportItemOutcome::Operation(ImportedSecretChange::Replace {
                    old_id: record.key.clone(),
                    new_secret: nook_core::EncryptedSecretPayload::from_armored(
                        &new_id,
                        secret_type,
                        ciphertext.as_str(),
                        identity_fingerprint,
                        fingerprint,
                    ),
                })
            };
            existing.zeroize_plaintext();
            enriched.zeroize_plaintext();
            return Ok(outcome);
        }
        if !seen_versions.insert(fingerprint.clone()) {
            value.zeroize_plaintext();
            return Ok(ImportItemOutcome::Duplicate);
        }
        let mut yaml = value.to_yaml()?;
        let secret_type = value.secret_type();
        let ciphertext = crypto.encrypt_value(yaml.as_str())?;
        yaml.zeroize_plaintext();
        let id = match nook_core::SecretId::generate() {
            Ok(id) => id,
            Err(error) => {
                value.zeroize_plaintext();
                return Err(error.into());
            }
        };
        catalog.record(ImportedSearchCatalogRowSource {
            id: &id,
            value: &value,
            ciphertext: &ciphertext,
        });
        value.zeroize_plaintext();
        Ok(ImportItemOutcome::Operation(ImportedSecretChange::Create {
            secret: nook_core::EncryptedSecretPayload::from_armored(
                &id,
                secret_type,
                ciphertext.as_str(),
                identity_fingerprint,
                fingerprint,
            ),
        }))
    }

    async fn prepare(self, request: ImportPreparation<'_>) -> Result<ReconciledImport, NookError> {
        let ImportPreparation {
            secrets_key,
            dedup_state,
            crypto,
            mut catalog,
        } = request;
        let existing_by_identity = Self::group_import_fingerprints(dedup_state, self.items.len());
        let mut seen_versions = existing_by_identity
            .values()
            .flatten()
            .map(|(_, fingerprint)| fingerprint.clone())
            .collect::<HashSet<_>>();
        let mut skipped_duplicates = self.duplicates;
        let mut operations = Vec::with_capacity(self.items.len());

        for (index, value) in self.items.into_iter().enumerate() {
            // A browser task (rather than a resolved Promise) permits input and
            // painting while encrypted operations accumulate before one commit.
            BrowserImportBatchOffset(index).yield_browser_task().await;
            match Self::reconcile_import_item(ImportItemReconciliation {
                value,
                existing_by_identity: &existing_by_identity,
                seen_versions: &mut seen_versions,
                crypto,
                secrets_key,
                catalog: &mut catalog,
            })? {
                ImportItemOutcome::Duplicate => skipped_duplicates += 1,
                ImportItemOutcome::Operation(operation) => operations.push(operation),
            }
        }

        let mut changes = operations.into_iter();
        let writes = match changes.next() {
            None => ImportWrites::Unchanged,
            Some(first) => ImportWrites::Changes(Box::new(ImportedSecretBatch {
                first,
                remaining: changes.collect(),
                catalog,
            })),
        };
        Ok(ReconciledImport {
            writes,
            skipped_duplicates,
        })
    }
}

pub(super) struct IncomingImport {
    pub(super) items: Vec<SecretValue>,
    pub(super) source: SecretImportSource,
    pub(super) skipped_unsupported: SecretImportUnsupportedRecordCount,
}

pub(super) struct LoadedImport<'a> {
    started: StartedImport<'a>,
    skipped_unsupported: SecretImportUnsupportedRecordCount,
    coalesced: CoalescedSecretImport,
    dedup_state: ImportDedupState,
}

pub(super) struct PreparedSecretImport<'a> {
    started: StartedImport<'a>,
    skipped_unsupported: SecretImportUnsupportedRecordCount,
    reconciled: ReconciledImport,
}

impl IncomingImport {
    pub(super) async fn load(
        self,
        manager: &mut NookVaultManager,
    ) -> Result<LoadedImport<'_>, NookError> {
        let started = self.source.start(manager);
        started.manager.ensure_vault_crypto_from_cache().await?;
        if !started
            .manager
            .vault
            .architecture
            .can_create_secret_with_records(&started.manager.stored_records_snapshot())
        {
            return Err(NookError::Database(
                "Sentinel vault is not ready for secret import.".to_owned(),
            ));
        }
        let coalesced = CoalescedSecretImport::new(
            self.items,
            &started.manager.vault.crypto.keys()?.secrets_key,
        )?;
        let dedup_state = started.manager.live_secret_dedup_state().await?;
        Ok(LoadedImport {
            started,
            skipped_unsupported: self.skipped_unsupported,
            coalesced,
            dedup_state,
        })
    }
}

impl<'a> LoadedImport<'a> {
    pub(super) async fn prepare(self) -> Result<PreparedSecretImport<'a>, NookError> {
        let manager = &*self.started.manager;
        let crypto = manager.vault.crypto.get()?;
        let catalog = if manager.application.is_simple()
            && manager.vault.architecture.vault_type == VaultType::Simple
        {
            ImportSearchCatalog::collecting()
        } else {
            ImportSearchCatalog::Disabled
        };
        let reconciled = self
            .coalesced
            .prepare(ImportPreparation {
                dedup_state: self.dedup_state,
                secrets_key: &manager.vault.crypto.keys()?.secrets_key,
                crypto,
                catalog,
            })
            .await?;
        Ok(PreparedSecretImport {
            started: self.started,
            skipped_unsupported: self.skipped_unsupported,
            reconciled,
        })
    }
}

impl PreparedSecretImport<'_> {
    pub(super) async fn commit(self) -> Result<NookImportResult, NookError> {
        let imported = match self.reconciled.writes {
            ImportWrites::Unchanged => 0,
            ImportWrites::Changes(batch) => {
                let operations: Vec<_> = iter::once(batch.first)
                    .chain(batch.remaining)
                    .map(|change| match change {
                        ImportedSecretChange::Create { secret } => {
                            VaultOperation::SecretCreated { secret }
                        }
                        ImportedSecretChange::Replace { old_id, new_secret } => {
                            VaultOperation::SecretReplaced { old_id, new_secret }
                        }
                    })
                    .collect();
                let count = operations.len();
                let manager = &mut *self.started.manager;
                let committed_event = manager.append_vault_operations(operations).await?;
                match batch.catalog {
                    ImportSearchCatalog::Collecting { rows, .. } => {
                        manager
                            .create_imported_search_catalog_hint(ImportedSearchCatalogHintSource {
                                committed_event,
                                rows,
                            })
                            .await;
                    }
                    ImportSearchCatalog::Disabled => {
                        manager.vault.encrypted_search_catalog_hint =
                            NookEncryptedSearchCatalogHint::Absent;
                    }
                }
                count
            }
        };
        Ok(self.started.finish(&ImportedRecords {
            imported,
            skipped_unsupported: self.skipped_unsupported,
            skipped_duplicates: self.reconciled.skipped_duplicates,
        }))
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;
    use nook_core::{
        LoginSecret, PasskeyRegistrationRequest, PasskeyRelyingParty, PasskeySecret, PasskeyUser,
        PasskeyUserVerification, SecretFingerprint, SecretId, SecureNoteSecret,
        StoredRecordPayload, StoredSecretRecord, VaultCrypto,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    struct ImportFixture {
        key: SymmetricKey,
        crypto: VaultCrypto,
        record: StoredSecretRecord,
        identity: SecretFingerprint,
        version: SecretFingerprint,
    }

    impl ImportFixture {
        fn value(note: &str) -> SecretValue {
            SecretValue::SecureNote(SecureNoteSecret {
                title: "Recovery".to_owned(),
                note: note.to_owned(),
            })
        }

        fn new() -> anyhow::Result<Self> {
            Self::from_value(Self::value("same note\n\n## LastPass\n- group: Personal"))
        }

        fn from_value(mut value: SecretValue) -> anyhow::Result<Self> {
            let key = SymmetricKey::parse(&"ab".repeat(32))?;
            let crypto = VaultCrypto::new(&key)?;
            let identity = value.identity_fingerprint(&key)?;
            let version = value.fingerprint(&key)?;
            let mut yaml = value.to_yaml()?;
            let encrypted = crypto.encrypt_value(yaml.as_str())?;
            yaml.zeroize_plaintext();
            let record = StoredSecretRecord {
                key: nook_core::SecretId::generate()?,
                secret_type: RecordTypeDeclarationV1::Secret(value.secret_type()),
                value: StoredRecordPayload::from_age_armored(encrypted),
            };
            value.zeroize_plaintext();
            Ok(Self {
                key,
                crypto,
                record,
                identity,
                version,
            })
        }

        async fn prepare(&self, note: &str) -> Result<ReconciledImport, NookError> {
            self.prepare_values(vec![Self::value(note)]).await
        }

        async fn prepare_values(
            &self,
            values: Vec<SecretValue>,
        ) -> Result<ReconciledImport, NookError> {
            CoalescedSecretImport::new(values, &self.key)?
                .prepare(ImportPreparation {
                    dedup_state: vec![(
                        self.record.clone(),
                        self.identity.clone(),
                        self.version.clone(),
                    )],
                    secrets_key: &self.key,
                    crypto: &self.crypto,
                    catalog: ImportSearchCatalog::collecting(),
                })
                .await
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

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn reimported_passkeys_only_advance_the_existing_counter() -> anyhow::Result<()> {
        let mut local = ImportFixture::passkey()?;
        local.signature_count = 4.into();
        let fixture = ImportFixture::from_value(SecretValue::Passkey(local.clone()))?;
        let mut stale = local.clone();
        stale.signature_count = 1.into();
        let skipped = fixture
            .prepare_values(vec![SecretValue::Passkey(stale.clone())])
            .await?;
        assert_eq!(skipped.skipped_duplicates, 1);
        assert!(matches!(skipped.writes, ImportWrites::Unchanged));

        let mut newer = local.clone();
        newer.signature_count = 8.into();
        newer.backup_state = false;
        let prepared = fixture
            .prepare_values(vec![
                SecretValue::Passkey(newer),
                SecretValue::Passkey(stale),
            ])
            .await?;
        assert_eq!(prepared.skipped_duplicates, 1);
        let ImportWrites::Changes(batch) = prepared.writes else {
            anyhow::bail!("Expected one encrypted counter update");
        };
        assert!(batch.remaining.is_empty());
        let ImportedSecretChange::Replace { old_id, new_secret } = &batch.first else {
            anyhow::bail!("Expected one encrypted counter update");
        };
        assert_eq!(old_id, &fixture.record.key);
        local.signature_count = 8.into();
        let expected = SecretValue::Passkey(local);
        assert_eq!(new_secret.fingerprint, expected.fingerprint(&fixture.key)?);
        assert_eq!(new_secret.identity_fingerprint, fixture.identity);
        let ciphertext = AgeArmoredCiphertext::parse(new_secret.ciphertext.as_str())?;
        let mut plaintext = fixture.crypto.decrypt_value(&ciphertext)?;
        let mut stored = SecretValue::from_yaml_str(new_secret.secret_type, plaintext.as_str())?;
        plaintext.zeroize_plaintext();
        assert_eq!(stored, expected);
        stored.zeroize_plaintext();
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn conflicting_passkey_keys_fail_before_import_commit() -> anyhow::Result<()> {
        let local = ImportFixture::passkey()?;
        let mut conflict = ImportFixture::passkey()?;
        conflict.credential_id.clone_from(&local.credential_id);
        let local = SecretValue::Passkey(local);
        let conflict = SecretValue::Passkey(conflict);
        let fixture = ImportFixture::from_value(local.clone())?;
        assert!(CoalescedSecretImport::new(vec![local, conflict.clone()], &fixture.key).is_err());
        assert!(fixture.prepare_values(vec![conflict]).await.is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn ambiguous_saved_passkeys_never_select_an_arbitrary_record() -> anyhow::Result<()> {
        let value = SecretValue::Passkey(ImportFixture::passkey()?);
        let first = ImportFixture::from_value(value.clone())?;
        let second = ImportFixture::from_value(value.clone())?;
        let result = CoalescedSecretImport::new(vec![value], &first.key)?
            .prepare(ImportPreparation {
                dedup_state: vec![
                    (first.record, first.identity, first.version),
                    (second.record, second.identity, second.version),
                ],
                secrets_key: &first.key,
                crypto: &first.crypto,
                catalog: ImportSearchCatalog::collecting(),
            })
            .await;
        assert!(matches!(result, Err(NookError::Database(_))));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn encrypted_catalog_budget_skips_one_oversized_row_and_preserves_import()
    -> anyhow::Result<()> {
        let key = SymmetricKey::parse(&"ab".repeat(32))?;
        let crypto = VaultCrypto::new(&key)?;
        let value = SecretValue::SecureNote(SecureNoteSecret {
            title: "Synthetic large note".to_owned(),
            note: "a".repeat(EncodedSearchCatalogHint::MAX_BYTES),
        });
        let prepared = CoalescedSecretImport::new(vec![value], &key)?
            .prepare(ImportPreparation {
                dedup_state: Vec::new(),
                secrets_key: &key,
                crypto: &crypto,
                catalog: ImportSearchCatalog::collecting(),
            })
            .await?;
        let ImportWrites::Changes(batch) = prepared.writes else {
            anyhow::bail!("oversized hint must not suppress the secret");
        };
        assert!(matches!(batch.catalog, ImportSearchCatalog::Disabled));
        assert!(matches!(batch.first, ImportedSecretChange::Create { .. }));
        assert!(batch.remaining.is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn encrypted_catalog_budget_accepts_two_thousand_typical_logins_then_bounds_total()
    -> anyhow::Result<()> {
        const LOGIN_COUNT: usize = 2_000;
        let key = SymmetricKey::parse(&"ab".repeat(32))?;
        let crypto = VaultCrypto::new(&key)?;
        let value = SecretValue::Login(LoginSecret {
            website_url: "https://signin.example.test/app/login".to_owned(),
            username: "user-0001@example.test".to_owned(),
            password: "synthetic-placeholder".to_owned(),
            notes: "Imported login with a representative note.".to_owned(),
        });
        let mut yaml = value.to_yaml()?;
        let ciphertext = crypto.encrypt_value(yaml.as_str())?;
        yaml.zeroize_plaintext();
        let mut catalog = ImportSearchCatalog::collecting();
        for index in 0..LOGIN_COUNT {
            let id = SecretId::parse(&format!("secret_budget{index:05}"))?;
            catalog.record(ImportedSearchCatalogRowSource {
                id: &id,
                value: &value,
                ciphertext: &ciphertext,
            });
        }
        let ImportSearchCatalog::Collecting {
            rows,
            remaining_bytes,
        } = &mut catalog
        else {
            anyhow::bail!("representative bulk login import exceeded the catalog budget");
        };
        assert_eq!(rows.len(), LOGIN_COUNT);
        // Reduce the remaining budget to exactly one observed row to exercise
        // the aggregate limit without allocating thousands more fixture rows.
        *remaining_bytes = (EncodedSearchCatalogHint::MAX_BYTES - *remaining_bytes) / LOGIN_COUNT;
        let id = SecretId::parse("secret_budgetextra")?;
        let source = ImportedSearchCatalogRowSource {
            id: &id,
            value: &value,
            ciphertext: &ciphertext,
        };
        catalog.record(source);
        assert!(matches!(
            &catalog,
            ImportSearchCatalog::Collecting {
                remaining_bytes: 0,
                ..
            }
        ));
        catalog.record(source);
        assert!(matches!(&catalog, ImportSearchCatalog::Disabled));
        catalog.record(source);
        assert!(matches!(&catalog, ImportSearchCatalog::Disabled));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn metadata_enrichment_prepares_an_encrypted_replacement() -> anyhow::Result<()> {
        let fixture = ImportFixture::new()?;
        let prepared = fixture
            .prepare("same note\n\n## Proton Pass\n- vault: Personal")
            .await?;
        assert_eq!(prepared.skipped_duplicates, 0);
        let ImportWrites::Changes(batch) = prepared.writes else {
            anyhow::bail!("Expected exactly one replacement");
        };
        assert!(batch.remaining.is_empty());
        let ImportedSecretChange::Replace { old_id, new_secret } = &batch.first else {
            anyhow::bail!("Expected exactly one replacement");
        };
        assert_eq!(old_id, &fixture.record.key);
        assert_ne!(old_id, &new_secret.id);
        let ciphertext = AgeArmoredCiphertext::parse(new_secret.ciphertext.as_str())?;
        let mut plaintext = fixture.crypto.decrypt_value(&ciphertext)?;
        let mut value = SecretValue::from_yaml_str(new_secret.secret_type, plaintext.as_str())?;
        plaintext.zeroize_plaintext();
        let SecretValue::SecureNote(note) = &value else {
            anyhow::bail!("Replacement changed secret type");
        };
        assert!(note.note.contains("## LastPass"));
        assert!(note.note.contains("## Proton Pass"));
        value.zeroize_plaintext();
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn malformed_existing_record_rejects_preparation() -> anyhow::Result<()> {
        let mut fixture = ImportFixture::new()?;
        fixture.record.secret_type = RecordTypeDeclarationV1::Undeclared;
        let original = fixture.record.clone();
        match fixture
            .prepare("same note\n\n## LastPass\n- group: Personal")
            .await
        {
            Err(NookError::Database(message)) => {
                assert_eq!(
                    message,
                    format!("Secret {} is missing its type.", original.key)
                );
            }
            Err(error) => return Err(error.into()),
            Ok(_) => anyhow::bail!("Malformed existing record produced a prepared import"),
        }
        assert_eq!(fixture.record, original);
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn same_batch_provider_notes_are_coalesced_without_losing_metadata() -> anyhow::Result<()> {
        let items = vec![
            SecretValue::SecureNote(nook_core::SecureNoteSecret {
                title: "Recovery".to_owned(),
                note: "same note\n\n## LastPass\n- group: Personal".to_owned(),
            }),
            SecretValue::SecureNote(nook_core::SecureNoteSecret {
                title: "Recovery".to_owned(),
                note: "same note\n\n## Proton Pass\n- vault: Personal".to_owned(),
            }),
        ];

        let key = SymmetricKey::parse(&"ab".repeat(32))?;
        let CoalescedSecretImport { items, duplicates } = CoalescedSecretImport::new(items, &key)?;
        assert_eq!(duplicates, 1);
        assert_eq!(items.len(), 1);
        let Some(SecretValue::SecureNote(note)) = items.first() else {
            return Err(anyhow::anyhow!(
                "coalesced import item must be a secure note"
            ));
        };
        assert!(note.note.contains("## LastPass"));
        assert!(note.note.contains("## Proton Pass"));
        Ok(())
    }
}
