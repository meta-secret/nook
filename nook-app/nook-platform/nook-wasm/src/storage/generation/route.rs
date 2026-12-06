//! Select the persisted source and execute its physical migration path under
//! the caller's browser Web Lock. Only the final candidate is ever staged.
use super::{
    ALL_STORES, COMMITTED_LOCATOR, CONTROL, GenerationDatabase, GenerationState, JsCast, JsString,
    MigrationChoice, NookDatabase, NookError, SOURCE_DATABASE, SimpleGeneration,
    SimpleVaultMigrationStatus, TransactionMode, VaultGenerationFormat, VaultGenerationImage,
    VaultGenerationStore,
};
use nook_core::{VaultGenerationMigrationError, VaultMigrationPlan};

pub(super) struct GenerationRoute<'a, F> {
    plan: VaultMigrationPlan<'a, F>,
    locator_key: &'static str,
    source_database: &'static str,
    managed_source: bool,
}

impl GenerationRoute<'static, VaultGenerationFormat> {
    pub(super) fn between(
        source: VaultGenerationFormat,
        target: VaultGenerationFormat,
    ) -> Result<Self, NookError> {
        Ok(Self {
            plan: source
                .migration_to(target)
                .map_err(|_| SimpleGeneration::failure())?,
            locator_key: GenerationDatabase::for_format(target).locator_key()?,
            source_database: GenerationDatabase::for_format(source).name(),
            managed_source: source != VaultGenerationFormat::Baseline,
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
            let db =
                NookDatabase::open_named_database(GenerationDatabase::for_format(format)).await?;
            match SimpleGeneration::durable_state(&db).await? {
                GenerationState::Active | GenerationState::Retained(_) => return Ok((format, db)),
                GenerationState::Staged if Self::recover_staged(format, &db).await? => {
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
    ) -> Result<bool, NookError> {
        // The first two-format writer had only one possible source.
        let fallback = (target == VaultGenerationFormat::Isolated)
            .then_some(GenerationDatabase::Baseline.name());
        Self::recover_bound(db, fallback, async move |name| {
            let origin = target
                .lineage()
                .formats()
                .iter()
                .copied()
                .find(|format| {
                    *format != target && GenerationDatabase::for_format(*format).name() == name
                })
                .ok_or_else(SimpleGeneration::failure)?;
            let source = match origin {
                VaultGenerationFormat::Baseline => SimpleGeneration::baseline_reader().await?,
                VaultGenerationFormat::Isolated => {
                    NookDatabase::open_named_database(GenerationDatabase::for_format(origin))
                        .await?
                }
            };
            Ok((Self::between(origin, target)?, source))
        })
        .await
    }
}

impl<F: Eq + Copy> GenerationRoute<'_, F> {
    async fn recover_bound(
        db: &NookDatabase,
        fallback: Option<&str>,
        resolve: impl AsyncFnOnce(String) -> Result<(Self, NookDatabase), NookError>,
    ) -> Result<bool, NookError> {
        let name = Self::stage_origin(db)
            .await?
            .or_else(|| fallback.map(str::to_owned))
            .ok_or_else(SimpleGeneration::failure)?;
        let (route, source) = resolve(name).await?;
        route.recover_from(&source, db).await
    }

    async fn stage_origin(db: &NookDatabase) -> Result<Option<String>, NookError> {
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
        match source_name {
            Some(value) => value
                .as_string()
                .map(Some)
                .ok_or_else(SimpleGeneration::failure),
            None => Ok(None),
        }
    }

    fn locator_store(&self) -> &'static str {
        if self.managed_source {
            CONTROL
        } else {
            "projections"
        }
    }

    async fn recover_from(
        &self,
        source: &NookDatabase,
        target: &NookDatabase,
    ) -> Result<bool, NookError> {
        if let Some(locator) = self.locator(source).await? {
            SimpleGeneration::activate(target, &locator).await?;
            return Ok(true);
        }
        if SimpleGeneration::snapshot(source).await?.is_empty()
            && !SimpleGeneration::snapshot(target).await?.is_empty()
        {
            return Err(SimpleGeneration::failure());
        }
        Ok(false)
    }

    pub(super) async fn decide(
        &self,
        source: &NookDatabase,
        target: &NookDatabase,
        target_state: GenerationState,
        choice: MigrationChoice,
    ) -> Result<SimpleVaultMigrationStatus, NookError> {
        if let Some(locator) = self.locator(source).await? {
            // A locator copied as opaque projection data by a historical writer
            // cannot authorize a stage originating in a different database.
            let origin = Self::stage_origin(target).await?;
            let matches = origin.as_deref().map_or_else(
                || {
                    self.locator_key == COMMITTED_LOCATOR
                        && self.source_database == GenerationDatabase::Baseline.name()
                },
                |name| name == self.source_database,
            );
            if target_state != GenerationState::Staged || !matches {
                return Err(SimpleGeneration::failure());
            }
            SimpleGeneration::activate(target, &locator).await?;
            return Ok(SimpleVaultMigrationStatus::Ready);
        }
        let original = SimpleGeneration::snapshot(source).await?;
        if original.is_empty()
            && target_state == GenerationState::Staged
            && !SimpleGeneration::snapshot(target).await?.is_empty()
        {
            // An explicit erase in the old release can remove the source after
            // staging. Never replace this surviving candidate with an empty copy.
            return Err(SimpleGeneration::failure());
        }
        match self.plan.validate_source(&original) {
            Ok(()) => {}
            Err(VaultGenerationMigrationError::ProtectionRequired) => {
                return Ok(SimpleVaultMigrationStatus::DeviceProtectionRequired);
            }
            Err(VaultGenerationMigrationError::PendingOutbox) => {
                return Ok(SimpleVaultMigrationStatus::PendingOutbox);
            }
            Err(_) => return Err(SimpleGeneration::failure()),
        }
        if !original.is_empty() && matches!(choice, MigrationChoice::Inspect) {
            return Ok(SimpleVaultMigrationStatus::MigrationRequired);
        }
        self.transfer(source, target, &original).await?;
        Ok(SimpleVaultMigrationStatus::Ready)
    }

    pub(super) async fn locator(
        &self,
        database: &NookDatabase,
    ) -> Result<Option<nook_core::Sha256Hex>, NookError> {
        let tx = database
            .transaction(&[self.locator_store()], TransactionMode::ReadOnly)
            .map_err(SimpleGeneration::database_error)?;
        let value = tx
            .store(self.locator_store())
            .map_err(SimpleGeneration::database_error)?
            .get(JsString::from(self.locator_key).into())
            .await
            .map_err(SimpleGeneration::database_error)?;
        let locator = value
            .map(|value| {
                let text = value
                    .dyn_into::<JsString>()
                    .map_err(|_| SimpleGeneration::failure())?;
                nook_core::Sha256Hex::parse(&SimpleGeneration::text(&text)?)
                    .map_err(|_| SimpleGeneration::failure())
            })
            .transpose()?;
        SimpleGeneration::finish(tx).await?;
        Ok(locator)
    }

    pub(super) async fn transfer(
        &self,
        source: &NookDatabase,
        target: &NookDatabase,
        original: &VaultGenerationImage,
    ) -> Result<(), NookError> {
        // The native lock prevents two new releases from replacing each
        // other's stages. Old writers are fenced separately by publish_source.
        let locator = self.seal(target, original).await?;
        self.publish_source(source, original, &locator).await?;
        // Loss of power after publish_source is recovered from this exact
        // committed locator. No normal writer may open a merely staged target.
        SimpleGeneration::activate(target, &locator).await
    }

    pub(super) async fn seal(
        &self,
        target: &NookDatabase,
        original: &VaultGenerationImage,
    ) -> Result<nook_core::Sha256Hex, NookError> {
        let converted = self
            .plan
            .execute(original)
            .map_err(|_| SimpleGeneration::failure())?;
        let candidate = converted.as_ref().unwrap_or(original);
        SimpleGeneration::stage(target, candidate, self.source_database).await?;
        let reopened = SimpleGeneration::snapshot(target).await?;
        candidate
            .verify(&reopened)
            .map_err(|_| SimpleGeneration::failure())?;
        Ok(reopened.fingerprint())
    }

    pub(super) async fn publish_source(
        &self,
        source: &NookDatabase,
        original: &VaultGenerationImage,
        locator: &nook_core::Sha256Hex,
    ) -> Result<(), NookError> {
        // All reads and the single publication write are native requests in
        // one transaction over the entire source. No cross-database await.
        let product_stores = VaultGenerationStore::ALL.map(VaultGenerationStore::as_str);
        let stores: &[&str] = if self.managed_source {
            &ALL_STORES
        } else {
            &product_stores
        };
        let tx = source
            .transaction(stores, TransactionMode::ReadWrite)
            .map_err(SimpleGeneration::database_error)?;
        let result = async {
            original
                .verify(&SimpleGeneration::read(&tx).await?)
                .map_err(|_| SimpleGeneration::failure())?;
            if self.managed_source {
                if !matches!(
                    SimpleGeneration::state(&tx).await?,
                    GenerationState::Active | GenerationState::Retained(_)
                ) {
                    return Err(SimpleGeneration::failure());
                }
                // Managed locators live in CONTROL and do not change the product image.
                let retained = format!("retained:{}", original.fingerprint().as_str());
                SimpleGeneration::set_state(&tx, &retained).await?;
            }
            tx.store(self.locator_store())
                .map_err(SimpleGeneration::database_error)?
                .add(
                    &JsString::from(locator.as_str()),
                    Some(&JsString::from(self.locator_key)),
                )
                .await
                .map_err(SimpleGeneration::database_error)?;
            Ok(())
        }
        .await;
        SimpleGeneration::finish_write(tx, result).await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::generation::browser_tests::BrowserFixture;
    use nook_core::{
        VaultGenerationMigrationError as Error, VaultGenerationValue, VaultMigrationStep,
    };
    use std::collections::BTreeMap;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Copy, Clone, PartialEq, Eq)]
    enum Format {
        One,
        Two,
        Three,
        Four,
        Five,
    }
    use Format::{Five, Four, One, Three, Two};

    struct Fixture;

    impl Fixture {
        const HISTORY: [Format; 5] = [One, Two, Three, Four, Five];
        const STEPS: [VaultMigrationStep<Format>; 4] = [
            VaultMigrationStep::new(
                One,
                Two,
                Self::admit::<1>,
                Self::append::<1>,
                Self::verify::<1>,
            ),
            VaultMigrationStep::new(
                Two,
                Three,
                Self::admit::<2>,
                Self::append::<2>,
                Self::verify::<2>,
            ),
            VaultMigrationStep::new(
                Three,
                Four,
                Self::admit::<3>,
                Self::append::<3>,
                Self::verify::<3>,
            ),
            VaultMigrationStep::new(
                Four,
                Five,
                Self::admit::<4>,
                Self::append::<4>,
                Self::verify::<4>,
            ),
        ];

        fn route(
            steps: &[VaultMigrationStep<Format>],
            source: Format,
            target: Format,
        ) -> Result<GenerationRoute<'_, Format>, NookError> {
            Ok(GenerationRoute {
                plan: VaultMigrationPlan::new(&Self::HISTORY, steps, source, target)
                    .map_err(|_| SimpleGeneration::failure())?,
                source_database: if source == One {
                    "fixture-one"
                } else {
                    "fixture-managed"
                },
                managed_source: source != One,
                locator_key: if target == Five {
                    "fixture-five-commit"
                } else {
                    "fixture-two-commit"
                },
            })
        }
        fn text(image: &VaultGenerationImage) -> Result<&str, Error> {
            match image.rows(VaultGenerationStore::Vault).next() {
                Some(("order", VaultGenerationValue::Text(text))) => Ok(text),
                _ => Err(Error::InvalidRecord),
            }
        }
        fn admit<const N: usize>(image: &VaultGenerationImage) -> Result<(), Error> {
            if Self::text(image)?.len() == N {
                Ok(())
            } else {
                Err(Error::InvalidRecord)
            }
        }
        fn append<const N: usize>(
            image: &VaultGenerationImage,
        ) -> Result<Option<VaultGenerationImage>, Error> {
            let mut stores = BTreeMap::new();
            for store in VaultGenerationStore::ALL {
                let mut rows: Vec<_> = image
                    .rows(store)
                    .map(|(k, v)| (k.to_owned(), v.clone()))
                    .collect();
                if store == VaultGenerationStore::Vault {
                    let (_, value) = rows.first_mut().ok_or(Error::InvalidRecord)?;
                    *value = VaultGenerationValue::Text(format!("{}{N}", Self::text(image)?));
                }
                stores.insert(store, rows);
            }
            VaultGenerationImage::from_stores(stores).map(Some)
        }
        fn verify<const N: usize>(
            before: &VaultGenerationImage,
            after: &VaultGenerationImage,
        ) -> Result<(), Error> {
            if format!("{}{N}", Self::text(before)?) == Self::text(after)? {
                Ok(())
            } else {
                Err(Error::ImageMismatch)
            }
        }
        fn reject(
            _before: &VaultGenerationImage,
            _after: &VaultGenerationImage,
        ) -> Result<(), Error> {
            Err(Error::ImageMismatch)
        }
    }

    #[wasm_bindgen_test]
    async fn four_edges_one_consent_only_activates_verified_final_image() -> anyhow::Result<()> {
        let source = BrowserFixture::database().await?;
        let target = BrowserFixture::database().await?;
        BrowserFixture::put(&source, "order", "A").await?;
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
        let steps = Fixture::STEPS;
        let route = Fixture::route(&steps, One, Five)?;
        assert!(
            route
                .decide(
                    &source,
                    &target,
                    GenerationState::Empty,
                    MigrationChoice::Inspect
                )
                .await?
                == SimpleVaultMigrationStatus::MigrationRequired
        );
        assert!(SimpleGeneration::durable_state(&target).await? == GenerationState::Empty);
        let mut rejected = Fixture::STEPS;
        rejected[2] = VaultMigrationStep::new(
            Three,
            Four,
            Fixture::admit::<3>,
            Fixture::append::<3>,
            Fixture::reject,
        );
        assert!(
            Fixture::route(&rejected, One, Five)?
                .decide(
                    &source,
                    &target,
                    GenerationState::Empty,
                    MigrationChoice::Upgrade
                )
                .await
                .is_err()
        );
        assert!(SimpleGeneration::durable_state(&target).await? == GenerationState::Empty);
        assert!(route.locator(&source).await?.is_none());
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&source).await?)?,
            "A"
        );
        assert!(
            route
                .decide(
                    &source,
                    &target,
                    GenerationState::Empty,
                    MigrationChoice::Upgrade
                )
                .await?
                == SimpleVaultMigrationStatus::Ready
        );
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&target).await?)?,
            "A1234"
        );
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&source).await?)?,
            "A"
        );
        for db in [&source, &target] {
            let image = SimpleGeneration::snapshot(db).await?;
            image.validate_migration()?; // Verifies the archived writer's event signature and ID.
            assert!(matches!(image.rows(VaultGenerationStore::Events).next(),
                Some((EVENT, VaultGenerationValue::Text(value))) if value == SIGNED));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn committed_four_edge_stage_recovers_from_its_original_after_intermediate_becomes_active()
    -> anyhow::Result<()> {
        let original = BrowserFixture::database().await?;
        let intermediate = BrowserFixture::database().await?;
        let final_db = BrowserFixture::database().await?;
        BrowserFixture::put(&original, "order", "A").await?;
        let steps = Fixture::STEPS;
        let route = Fixture::route(&steps, One, Five)?;
        let source_image = SimpleGeneration::snapshot(&original).await?;
        let locator = route.seal(&final_db, &source_image).await?;
        route
            .publish_source(&original, &source_image, &locator)
            .await?;
        // Another release creates its own valid writable intermediate, with different data.
        BrowserFixture::put(&original, "order", "B").await?;
        Fixture::route(&steps, One, Two)?
            .transfer(
                &original,
                &intermediate,
                &SimpleGeneration::snapshot(&original).await?,
            )
            .await?;
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&intermediate).await?)?,
            "B1"
        );
        let resolved = GenerationRoute::recover_bound(&final_db, None, async |source_name| {
            if source_name == "fixture-one" {
                Ok((Fixture::route(&steps, One, Five)?, original.clone()))
            } else {
                Ok((Fixture::route(&steps, Two, Five)?, intermediate.clone()))
            }
        })
        .await?;
        assert!(resolved);
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&final_db).await?)?,
            "A1234"
        );
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&original).await?)?,
            "B"
        );
        // A later independent upgrade from the intermediate seals its own retained image.
        let later = BrowserFixture::database().await?;
        let intermediate_image = SimpleGeneration::snapshot(&intermediate).await?;
        Fixture::route(&steps, Two, Five)?
            .transfer(&intermediate, &later, &intermediate_image)
            .await?;
        assert!(
            SimpleGeneration::durable_state(&intermediate).await?
                == GenerationState::Retained(Some(intermediate_image.fingerprint()))
        );
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&later).await?)?,
            "B1234"
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn unmarked_managed_predecessor_with_surviving_rows_refuses_fallback()
    -> anyhow::Result<()> {
        let db = BrowserFixture::database().await?;
        assert!(SimpleGeneration::durable_state(&db).await? == GenerationState::Empty);
        BrowserFixture::put(&db, "order", "recent-edits").await?;
        assert!(SimpleGeneration::durable_state(&db).await.is_err());
        assert_eq!(
            Fixture::text(&SimpleGeneration::snapshot(&db).await?)?,
            "recent-edits"
        );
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
            .seal(&target, &SimpleGeneration::snapshot(&source).await?)
            .await?;
        assert!(!route.recover_from(&source, &target).await?);
        assert!(
            route
                .decide(
                    &source,
                    &target,
                    GenerationState::Staged,
                    MigrationChoice::Inspect
                )
                .await?
                == SimpleVaultMigrationStatus::Ready
        );
        Ok(())
    }
}
