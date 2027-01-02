//! Select the persisted source and execute its physical migration path under
//! the caller's browser Web Lock. Only the final candidate is ever staged.
use super::{
    ALL_STORES, CONTROL, GenerationConnection, GenerationDatabase, GenerationState, JsCast,
    JsString, MigrationChoice, NookDatabase, NookError, SOURCE_DATABASE, SimpleGeneration,
    SimpleVaultMigrationStatus, Transaction, TransactionMode, VaultGenerationFormat,
    VaultGenerationImage,
};
use crate::storage::StorageError;
use nook_core::{VaultGenerationFormatV1, VaultGenerationMigrationError, VaultMigrationPlan};

mod cutover;
pub(super) use cutover::GenerationCopy;

impl GenerationConnection<'_> {
    pub(super) async fn record_source(self, tx: &Transaction) -> Result<(), NookError> {
        tx.store(CONTROL)
            .map_err(SimpleGeneration::database_error)?
            .put(
                &JsString::from(self.name),
                Some(&JsString::from(SOURCE_DATABASE)),
            )
            .await
            .map_err(SimpleGeneration::database_error)?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
impl<'a> From<&'a str> for GenerationConnection<'a> {
    fn from(name: &'a str) -> Self {
        Self {
            database: GenerationDatabase::BaselineInspection,
            name,
        }
    }
}

impl PartialEq<JsString> for GenerationConnection<'_> {
    fn eq(&self, other: &JsString) -> bool {
        other == self.name
    }
}

impl PartialEq<str> for GenerationConnection<'_> {
    fn eq(&self, other: &str) -> bool {
        self.name == other
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceLayout {
    Baseline,
    Managed,
}

impl From<VaultGenerationFormatV1> for SourceLayout {
    fn from(origin: VaultGenerationFormatV1) -> Self {
        match origin {
            VaultGenerationFormatV1::Baseline => Self::Baseline,
            VaultGenerationFormatV1::Isolated => Self::Managed,
        }
    }
}

impl SourceLayout {
    fn require_origin(self, origin: VaultGenerationFormat) -> Result<(), NookError> {
        match Self::from(origin) {
            layout if layout == self => Ok(()),
            _ => Err(SimpleGeneration::failure()),
        }
    }

    fn locator_store(self) -> &'static str {
        match self {
            Self::Baseline => "projections",
            Self::Managed => CONTROL,
        }
    }
}

pub(super) enum StageRecovery {
    Activated,
    Uncommitted,
}

pub(super) enum MigrationTarget<'a> {
    Empty(&'a NookDatabase),
    Staged(&'a NookDatabase),
}

pub(super) struct MigrationDecision<'a> {
    pub(super) source: &'a NookDatabase,
    pub(super) destination: MigrationTarget<'a>,
    pub(super) choice: MigrationChoice,
}

struct BoundStage<'a> {
    source: &'a NookDatabase,
    target: &'a NookDatabase,
}

pub(super) struct GenerationRoute {
    plan: VaultMigrationPlan,
    locator_key: &'static str,
    layout: SourceLayout,
}

impl GenerationRoute {
    pub(super) fn between(
        source: VaultGenerationFormat,
        target: VaultGenerationFormat,
    ) -> Result<Self, NookError> {
        Ok(Self {
            plan: source
                .migration_to(target)
                .map_err(StorageError::Migration)?,
            locator_key: GenerationDatabase::from(target).locator_key()?,
            layout: source.into(),
        })
    }

    /// Prefer the most recent persisted working predecessor. Recover a sealed
    /// intermediate only if its original source committed the exact locator.
    pub(super) async fn source_for(
        target: VaultGenerationFormat,
    ) -> Result<(VaultGenerationFormat, NookDatabase), NookError> {
        let history = target.lineage();
        let (end, predecessors) = history
            .formats()
            .split_last()
            .ok_or_else(SimpleGeneration::failure)?;
        if *end != target || predecessors.first() != Some(&VaultGenerationFormat::Baseline) {
            return Err(SimpleGeneration::failure());
        }
        // A later managed source may have survived explicit erasure of the original.
        for &format in predecessors.iter().rev() {
            if format == VaultGenerationFormat::Baseline {
                return Ok((format, SimpleGeneration::baseline_reader().await?));
            }
            let db = GenerationConnection::from(GenerationDatabase::from(format))
                .open()
                .await?;
            match SimpleGeneration::durable_state(&db).await? {
                GenerationState::Active | GenerationState::Retained(_) => return Ok((format, db)),
                GenerationState::Staged
                    if matches!(
                        Self::recover_staged(format, &db).await?,
                        StageRecovery::Activated
                    ) =>
                {
                    return Ok((format, db));
                }
                GenerationState::Staged | GenerationState::Empty => {}
                GenerationState::Retired => return Err(SimpleGeneration::failure()),
            }
        }
        Err(SimpleGeneration::failure())
    }

    /// A crash may be followed by a different predecessor becoming active. A
    /// durable stage stays bound to its original source, regardless of age.
    pub(super) async fn recover_staged(
        target: VaultGenerationFormat,
        db: &NookDatabase,
    ) -> Result<StageRecovery, NookError> {
        Self::recover_bound(db, async move |source| {
            let origin = target
                .lineage()
                .formats()
                .iter()
                .copied()
                .find(|format| *format != target && *format == source)
                .ok_or_else(SimpleGeneration::failure)?;
            let source = match origin {
                VaultGenerationFormat::Baseline => SimpleGeneration::baseline_reader().await?,
                VaultGenerationFormat::Isolated => {
                    GenerationConnection::from(GenerationDatabase::from(origin))
                        .open()
                        .await?
                }
            };
            Ok((Self::between(origin, target)?, source))
        })
        .await
    }
}

impl GenerationRoute {
    async fn recover_bound(
        db: &NookDatabase,
        resolve: impl AsyncFnOnce(VaultGenerationFormat) -> Result<(Self, NookDatabase), NookError>,
    ) -> Result<StageRecovery, NookError> {
        let origin = Self::stage_origin(db).await?;
        let (route, source) = resolve(origin).await?;
        route.recover_from(&source, db).await
    }

    async fn stage_origin(db: &NookDatabase) -> Result<VaultGenerationFormat, NookError> {
        let tx = db
            .transaction(&[CONTROL], TransactionMode::ReadOnly)
            .map_err(SimpleGeneration::database_error)?;
        let source_name = tx
            .store(CONTROL)
            .map_err(SimpleGeneration::database_error)?
            .get(JsString::from(SOURCE_DATABASE).into())
            .await
            .map_err(SimpleGeneration::database_error)?;
        SimpleGeneration::finish(tx).await?;
        let name = source_name
            .and_then(|value| value.as_string())
            .ok_or_else(SimpleGeneration::failure)?;
        [
            VaultGenerationFormat::Baseline,
            VaultGenerationFormat::Isolated,
        ]
        .into_iter()
        .find(|format| GenerationConnection::from(GenerationDatabase::from(*format)) == *name)
        .ok_or_else(SimpleGeneration::failure)
    }

    async fn recover_from(
        &self,
        source: &NookDatabase,
        target: &NookDatabase,
    ) -> Result<StageRecovery, NookError> {
        if let Some(committed) = self.committed(BoundStage { source, target }).await? {
            committed.activate().await?;
            return Ok(StageRecovery::Activated);
        }
        if SimpleGeneration::snapshot(source).await?.is_empty()
            && !SimpleGeneration::snapshot(target).await?.is_empty()
        {
            return Err(SimpleGeneration::failure());
        }
        Ok(StageRecovery::Uncommitted)
    }

    pub(super) async fn decide(
        &self,
        request: MigrationDecision<'_>,
    ) -> Result<SimpleVaultMigrationStatus, NookError> {
        let MigrationDecision {
            source,
            destination,
            choice,
        } = request;
        let target = match destination {
            MigrationTarget::Staged(target) => {
                if let Some(committed) = self.committed(BoundStage { source, target }).await? {
                    committed.activate().await?;
                    return Ok(SimpleVaultMigrationStatus::Ready);
                }
                target
            }
            MigrationTarget::Empty(target) => {
                if self.locator(source).await?.is_some() {
                    return Err(SimpleGeneration::failure());
                }
                target
            }
        };
        let original = SimpleGeneration::snapshot(source).await?;
        if original.is_empty()
            && matches!(destination, MigrationTarget::Staged(_))
            && !SimpleGeneration::snapshot(target).await?.is_empty()
        {
            // An explicit erase in the old release can remove the source after
            // staging. Never replace this surviving candidate with an empty copy.
            return Err(SimpleGeneration::failure());
        }
        match self.plan.validate_source(&original) {
            Ok(()) => {}
            Err(VaultGenerationMigrationError::PendingOutbox) => {
                return Ok(SimpleVaultMigrationStatus::PendingOutbox);
            }
            Err(source) => return Err(StorageError::Migration(source).into()),
        }
        SimpleGeneration::validate_pending_rows(&original)?;
        if !original.is_empty() && matches!(choice, MigrationChoice::Inspect) {
            return Ok(SimpleVaultMigrationStatus::MigrationRequired);
        }
        self.transfer(GenerationCopy {
            source,
            target,
            original: &original,
        })
        .await?;
        Ok(SimpleVaultMigrationStatus::Ready)
    }

    pub(super) async fn locator(
        &self,
        database: &NookDatabase,
    ) -> Result<Option<nook_core::Sha256Hex>, NookError> {
        let tx = database
            .transaction(&[self.layout.locator_store()], TransactionMode::ReadOnly)
            .map_err(SimpleGeneration::database_error)?;
        let value = tx
            .store(self.layout.locator_store())
            .map_err(SimpleGeneration::database_error)?
            .get(JsString::from(self.locator_key).into())
            .await
            .map_err(SimpleGeneration::database_error)?;
        let locator = value
            .map(|value| {
                let text = value
                    .dyn_into::<JsString>()
                    .map_err(|_value| StorageError::GenerationLocator)?;
                nook_core::Sha256Hex::parse(&SimpleGeneration::text(&text)?)
                    .map_err(|source| NookError::Storage(StorageError::GenerationSeal(source)))
            })
            .transpose()?;
        SimpleGeneration::finish(tx).await?;
        Ok(locator)
    }

    async fn verify_candidate(
        &self,
        copy: &GenerationCopy<'_>,
    ) -> Result<nook_core::Sha256Hex, NookError> {
        let original = copy.original;
        let converted = self
            .plan
            .execute(original)
            .map_err(StorageError::Migration)?;
        match &converted {
            candidate
                if GenerationDatabase::from(candidate.destination()).locator_key()?
                    == self.locator_key =>
            {
                self.layout.require_origin(candidate.source())?;
            }
            _ => return Err(SimpleGeneration::failure()),
        }
        SimpleGeneration::stage(copy.target, &converted).await?;
        let reopened = SimpleGeneration::snapshot(copy.target).await?;
        converted
            .candidate()
            .verify(&reopened)
            .map_err(StorageError::Migration)?;
        Ok(reopened.fingerprint())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::generation::browser_tests::BrowserFixture;
    use nook_core::{
        VaultGenerationMigrationError as Error, VaultGenerationStore, VaultGenerationValue,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    struct Fixture;

    impl Fixture {
        fn text(image: &VaultGenerationImage) -> Result<&str, Error> {
            match image.rows(VaultGenerationStore::Vault).next() {
                Some(("active_vault_id", VaultGenerationValue::Text(text))) => Ok(text),
                _ => Err(Error::InvalidRecord),
            }
        }
    }

    #[wasm_bindgen_test]
    async fn stage_without_recorded_source_is_not_recovered() -> anyhow::Result<()> {
        let target = BrowserFixture::database().await?;
        assert!(GenerationRoute::stage_origin(&target).await.is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn only_a_valid_baseline_can_stage_its_signed_history() -> anyhow::Result<()> {
        let source = BrowserFixture::database().await?;
        let target = BrowserFixture::database().await?;
        BrowserFixture::put(&source, "active_vault_id", "A").await?;
        const SIGNED: &str =
            include_str!("../../../../nook-core/fixtures/generation/v3.0.1-signed-genesis.yaml");
        const EVENT: &str =
            "event:store_requestvlt1:sha256u:4qqou7VpmiFgS3pZvRqFNfS7M6nHIh9N5Je-rDX84Xo";
        let write = source.transaction(&["events"], TransactionMode::ReadWrite)?;
        write
            .store("events")?
            .add(&JsString::from(SIGNED), Some(&JsString::from(EVENT)))
            .await?;
        SimpleGeneration::finish(write).await?;
        let route = BrowserFixture::route()?;
        const VAULT: &str = "vault:store_SMypl8K0w9Y";
        const FLAT: &str =
            include_str!("../../../../nook-core/fixtures/generation/v3.6.0-projection.yaml");
        BrowserFixture::put(&source, VAULT, "unsupported projection").await?;
        let unsupported = SimpleGeneration::snapshot(&source).await?;
        assert!(
            route
                .decide(MigrationDecision {
                    source: &source,
                    destination: MigrationTarget::Empty(&target),
                    choice: MigrationChoice::Upgrade
                })
                .await
                .is_err()
        );
        assert!(SimpleGeneration::durable_state(&target).await? == GenerationState::Empty);
        assert!(route.locator(&source).await?.is_none());
        unsupported.verify(&SimpleGeneration::snapshot(&source).await?)?;

        BrowserFixture::put(&source, VAULT, FLAT).await?;
        assert_eq!(
            route
                .decide(MigrationDecision {
                    source: &source,
                    destination: MigrationTarget::Empty(&target),
                    choice: MigrationChoice::Inspect
                })
                .await?,
            SimpleVaultMigrationStatus::MigrationRequired
        );
        assert!(matches!(
            SimpleGeneration::durable_state(&target).await?,
            GenerationState::Empty
        ));
        assert_eq!(
            route
                .decide(MigrationDecision {
                    source: &source,
                    destination: MigrationTarget::Empty(&target),
                    choice: MigrationChoice::Upgrade
                })
                .await?,
            SimpleVaultMigrationStatus::Ready
        );
        let original = SimpleGeneration::snapshot(&source).await?;
        let migrated = SimpleGeneration::snapshot(&target).await?;
        assert!(
            original
                .rows(VaultGenerationStore::Vault)
                .any(|(key, row)| key == VAULT
                    && matches!(row, VaultGenerationValue::Text(value) if value == FLAT))
        );
        migrated.validate_migration()?;
        for image in [&original, &migrated] {
            assert!(matches!(image.rows(VaultGenerationStore::Events).next(),
                Some((EVENT, VaultGenerationValue::Text(value))) if value == SIGNED));
        }
        assert_eq!(route.locator(&source).await?, Some(migrated.fingerprint()));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn recovery_uses_the_committed_source_even_after_later_edits() -> anyhow::Result<()> {
        let original = BrowserFixture::database().await?;
        let target = BrowserFixture::database().await?;
        BrowserFixture::put(&original, "active_vault_id", "A").await?;
        let route = BrowserFixture::route()?;
        let snapshot = SimpleGeneration::snapshot(&original).await?;
        route
            .seal(GenerationCopy {
                source: &original,
                target: &target,
                original: &snapshot,
            })
            .await?
            .publish()
            .await?;
        BrowserFixture::put(&original, "active_vault_id", "B").await?;
        let resolved = GenerationRoute::recover_bound(&target, async |source| match source {
            VaultGenerationFormat::Baseline => Ok((BrowserFixture::route()?, original.clone())),
            VaultGenerationFormat::Isolated => Err(SimpleGeneration::failure()),
        })
        .await?;
        assert!(matches!(resolved, StageRecovery::Activated));
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&target).await?)?,
            "A"
        );
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&original).await?)?,
            "B"
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn unmarked_managed_predecessor_with_surviving_rows_refuses_fallback()
    -> anyhow::Result<()> {
        let db = BrowserFixture::database().await?;
        assert!(SimpleGeneration::durable_state(&db).await? == GenerationState::Empty);
        BrowserFixture::put(&db, "active_vault_id", "recent-edits").await?;
        assert!(SimpleGeneration::durable_state(&db).await.is_err());
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&db).await?)?,
            "recent-edits"
        );
        Ok(())
    }

    #[derive(serde::Serialize)]
    struct ReleasedKeyStore {
        version: u32,
        entries: Vec<ReleasedEntry>,
    }

    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct ReleasedEntry {
        identity_id: nook_core::KeyringId,
        app_id: nook_core::AppId,
        wrapped_app_key: nook_core::WrappedDeviceIdentity,
        signing_seed_envelope: nook_core::AgeArmoredCiphertext,
    }

    #[wasm_bindgen_test]
    async fn historical_passkey_store_is_only_rewritten_in_the_verified_copy() -> anyhow::Result<()>
    {
        use crate::storage::keyring::{KEYRING_DIRECTORY_KEY, LOCAL_KEY_STORE_KEY};
        use nook_core::{
            AppKey, DeviceIdentityProtection, DeviceKeyProtectionSetup, KeyringCreation,
            KeyringDirectory, MemberLabelState, PasskeyProtectionInput, WebAuthnCredentialId,
            WebAuthnPrfOutput,
        };
        let app = AppKey::generate();
        let keyring = KeyringDirectory::empty()
            .create_keyring(KeyringCreation {
                label: "Protected",
                app_key: &app,
                member_label: MemberLabelState::Unnamed,
            })
            .map_err(|rejection| rejection.cause)?;
        let setup = DeviceKeyProtectionSetup::generate()?;
        let wrapped = DeviceIdentityProtection::from(&app.secret_string()).with_passkey(
            &PasskeyProtectionInput {
                credential_id: &WebAuthnCredentialId::try_from(vec![7; 32])?,
                user_handle: setup.user_handle(),
                prf_input: setup.prf_input(),
                prf_output: &WebAuthnPrfOutput::try_from(vec![9; 32])?,
            },
        )?;
        let released = serde_json::to_string(&ReleasedKeyStore {
            version: 1,
            entries: vec![ReleasedEntry {
                identity_id: keyring.keyring_id,
                app_id: app.app_id().clone(),
                wrapped_app_key: wrapped,
                signing_seed_envelope: app.seal_utf8(&"11".repeat(32))?,
            }],
        })?;
        let source = BrowserFixture::database().await?;
        let target = BrowserFixture::database().await?;
        BrowserFixture::put(&source, KEYRING_DIRECTORY_KEY, &keyring.directory.encode()?).await?;
        BrowserFixture::put(&source, LOCAL_KEY_STORE_KEY, &released).await?;
        let route = GenerationRoute::between(
            VaultGenerationFormat::Baseline,
            VaultGenerationFormat::Isolated,
        )?;
        for (choice, expected) in [
            (
                MigrationChoice::Inspect,
                SimpleVaultMigrationStatus::MigrationRequired,
            ),
            (MigrationChoice::Upgrade, SimpleVaultMigrationStatus::Ready),
        ] {
            assert_eq!(
                route
                    .decide(MigrationDecision {
                        source: &source,
                        destination: MigrationTarget::Empty(&target),
                        choice
                    })
                    .await?,
                expected
            );
            let original = SimpleGeneration::snapshot(&source).await?;
            assert!(
                original
                    .rows(VaultGenerationStore::Vault)
                    .any(|(key, value)| key == LOCAL_KEY_STORE_KEY
                        && matches!(value, VaultGenerationValue::Text(raw) if raw == &released))
            );
        }
        let migrated = SimpleGeneration::snapshot(&target).await?;
        let (_, value) = migrated
            .rows(VaultGenerationStore::Vault)
            .find(|(key, _)| *key == LOCAL_KEY_STORE_KEY)
            .ok_or(Error::InvalidRecord)?;
        let store = value.read_key_store()?;
        let [entry] = store.entries() else {
            anyhow::bail!("missing migrated key");
        };
        let seed_matches =
            entry.open_signing_seed(&app)? == nook_core::SigningSeedHex::try_from("11".repeat(32))?;
        assert!(seed_matches);
        assert_eq!(route.locator(&source).await?, Some(migrated.fingerprint()));
        Ok(())
    }

    #[cfg(not(feature = "baseline-vault-generation"))]
    #[wasm_bindgen_test]
    async fn production_simple_waits_for_consent_before_copying_current_baseline_records()
    -> anyhow::Result<()> {
        let source = BrowserFixture::database().await?;
        let target = BrowserFixture::database().await?;
        let route = GenerationRoute::between(
            VaultGenerationFormat::Baseline,
            SimpleGeneration::native_format(),
        )?;
        BrowserFixture::put(
            &source,
            crate::storage::keyring::LOCAL_KEY_STORE_KEY,
            r#"{ "version": "V2", "data": {"entries":[]} }"#,
        )
        .await?;
        let original = SimpleGeneration::snapshot(&source).await?;
        assert!(matches!(
            route
                .decide(MigrationDecision {
                    source: &source,
                    destination: MigrationTarget::Empty(&target),
                    choice: MigrationChoice::Inspect
                })
                .await?,
            SimpleVaultMigrationStatus::MigrationRequired
        ));
        assert!(matches!(
            SimpleGeneration::durable_state(&target).await?,
            GenerationState::Empty
        ));
        original.verify(&SimpleGeneration::snapshot(&source).await?)?;
        assert!(matches!(
            route
                .decide(MigrationDecision {
                    source: &source,
                    destination: MigrationTarget::Empty(&target),
                    choice: MigrationChoice::Upgrade
                })
                .await?,
            SimpleVaultMigrationStatus::Ready
        ));
        original.verify(&SimpleGeneration::snapshot(&target).await?)?;
        assert_eq!(route.locator(&source).await?, Some(original.fingerprint()));
        Ok(())
    }

    #[cfg(not(feature = "baseline-vault-generation"))]
    #[wasm_bindgen_test]
    async fn fresh_simple_install_activates_an_empty_generation_without_consent()
    -> anyhow::Result<()> {
        let source = BrowserFixture::database().await?;
        let target = BrowserFixture::database().await?;
        let route = GenerationRoute::between(
            VaultGenerationFormat::Baseline,
            SimpleGeneration::native_format(),
        )?;
        assert!(matches!(
            route
                .decide(MigrationDecision {
                    source: &source,
                    destination: MigrationTarget::Empty(&target),
                    choice: MigrationChoice::Inspect
                })
                .await?,
            SimpleVaultMigrationStatus::Ready
        ));
        assert!(matches!(
            SimpleGeneration::durable_state(&target).await?,
            GenerationState::Active
        ));
        assert!(SimpleGeneration::snapshot(&target).await?.is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn interrupted_empty_first_open_can_resume() -> anyhow::Result<()> {
        let source = BrowserFixture::database().await?;
        let target = BrowserFixture::database().await?;
        let route = GenerationRoute::between(
            VaultGenerationFormat::Baseline,
            VaultGenerationFormat::Isolated,
        )?;
        route
            .seal(GenerationCopy {
                source: &source,
                target: &target,
                original: &SimpleGeneration::snapshot(&source).await?,
            })
            .await?;
        assert!(matches!(
            route.recover_from(&source, &target).await?,
            StageRecovery::Uncommitted
        ));
        assert_eq!(
            route
                .decide(MigrationDecision {
                    source: &source,
                    destination: MigrationTarget::Staged(&target),
                    choice: MigrationChoice::Inspect
                })
                .await?,
            SimpleVaultMigrationStatus::Ready
        );
        Ok(())
    }
}
