//! A reopened image must match its staged bytes before source publication.
//! Only a committed locator can authorize activation of that exact target.
use super::{
    ALL_STORES, GenerationRoute, GenerationState, JsString, NookDatabase, NookError,
    SimpleGeneration, SourceLayout, TransactionMode, VaultGenerationImage, VaultGenerationStore,
};

pub(in crate::storage::generation) struct GenerationCopy<'a> {
    pub(in crate::storage::generation) source: &'a NookDatabase,
    pub(in crate::storage::generation) target: &'a NookDatabase,
    pub(in crate::storage::generation) original: &'a VaultGenerationImage,
}

pub(in crate::storage::generation) struct VerifiedStage<'a> {
    copy: GenerationCopy<'a>,
    layout: SourceLayout,
    locator_key: &'static str,
    locator: nook_core::Sha256Hex,
}

pub(in crate::storage::generation) struct CommittedGeneration<'a> {
    target: &'a NookDatabase,
    locator: nook_core::Sha256Hex,
}

impl<F: Eq + Copy> GenerationRoute<'_, F> {
    pub(in crate::storage::generation) async fn transfer(
        &self,
        copy: GenerationCopy<'_>,
    ) -> Result<(), NookError> {
        self.seal(copy).await?.publish().await?.activate().await
    }

    pub(in crate::storage::generation) async fn seal<'a>(
        &self,
        copy: GenerationCopy<'a>,
    ) -> Result<VerifiedStage<'a>, NookError> {
        let locator = self.verify_candidate(&copy).await?;
        Ok(VerifiedStage {
            copy,
            layout: self.layout,
            locator_key: self.locator_key,
            locator,
        })
    }

    /// Restoring from disk still requires a locator in the original source.
    pub(super) async fn committed<'a>(
        &self,
        staged: super::BoundStage<'a>,
    ) -> Result<Option<CommittedGeneration<'a>>, NookError> {
        let Some(locator) = self.locator(staged.source).await? else {
            return Ok(None);
        };
        self.layout
            .require_origin(Self::stage_origin(staged.target).await?)?;
        Ok(Some(CommittedGeneration {
            target: staged.target,
            locator,
        }))
    }
}

impl<'a> VerifiedStage<'a> {
    pub(in crate::storage::generation) async fn publish(
        self,
    ) -> Result<CommittedGeneration<'a>, NookError> {
        let Self {
            copy:
                GenerationCopy {
                    source,
                    target,
                    original,
                },
            layout,
            locator_key,
            locator,
        } = self;
        // All reads and the single publication write are native requests in
        // one transaction over the entire source. No cross-database await.
        let product_stores = VaultGenerationStore::ALL.map(VaultGenerationStore::as_str);
        let stores: &[&str] = match layout {
            SourceLayout::Baseline => &product_stores,
            SourceLayout::Managed => &ALL_STORES,
        };
        let tx = source
            .transaction(stores, TransactionMode::ReadWrite)
            .map_err(SimpleGeneration::database_error)?;
        let result = async {
            original
                .verify(&SimpleGeneration::read(&tx).await?)
                .map_err(|_| SimpleGeneration::failure())?;
            match layout {
                SourceLayout::Baseline => {}
                SourceLayout::Managed => {
                    match SimpleGeneration::state(&tx).await? {
                        GenerationState::Active | GenerationState::Retained(_) => {}
                        GenerationState::Empty
                        | GenerationState::Staged
                        | GenerationState::Retired => return Err(SimpleGeneration::failure()),
                    }
                    // Managed locators live in CONTROL and do not change the product image.
                    let retained = GenerationState::Retained(original.fingerprint());
                    SimpleGeneration::set_state(&tx, &retained).await?;
                }
            }
            tx.store(layout.locator_store())
                .map_err(SimpleGeneration::database_error)?
                .add(
                    &serde_wasm_bindgen::to_value(&locator)
                        .map_err(|_| SimpleGeneration::failure())?,
                    Some(&JsString::from(locator_key)),
                )
                .await
                .map_err(SimpleGeneration::database_error)?;
            Ok(())
        }
        .await;
        SimpleGeneration::finish_write(tx, result).await?;
        Ok(CommittedGeneration { target, locator })
    }
}

impl CommittedGeneration<'_> {
    pub(super) async fn activate(self) -> Result<(), NookError> {
        let Self {
            target: database,
            locator,
        } = self;
        let tx = database
            .transaction(&ALL_STORES, TransactionMode::ReadWrite)
            .map_err(SimpleGeneration::database_error)?;
        let result = async {
            if SimpleGeneration::state(&tx).await? != GenerationState::Staged {
                return Err(SimpleGeneration::failure());
            }
            let reopened = SimpleGeneration::read(&tx).await?;
            SimpleGeneration::validate_image(&reopened)?;
            if reopened.fingerprint() != locator {
                return Err(SimpleGeneration::failure());
            }
            SimpleGeneration::set_state(&tx, &GenerationState::Active).await
        }
        .await;
        SimpleGeneration::finish_write(tx, result).await
    }
}
