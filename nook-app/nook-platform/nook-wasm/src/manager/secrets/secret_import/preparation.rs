//! A browser task permits input and painting while core prepares one atomic import.

use crate::NookError;
use gloo_timers::future;
use nook_core::{
    CoalescedSecretImport, ImportTarget, PreparedSecretImport, SecretImportError, SecretImportStep,
};
use std::time::Duration;

impl From<SecretImportError> for NookError {
    fn from(error: SecretImportError) -> Self {
        match error {
            SecretImportError::Validation(cause) => Self::Validation(cause),
            SecretImportError::Crypto(cause) => Self::VaultCrypto(cause),
            SecretImportError::GenerateId(cause) => Self::MultiDevice(cause),
            SecretImportError::Payload(cause) => Self::SecretPayload(cause),
            SecretImportError::MissingType(_)
            | SecretImportError::AmbiguousPasskey
            | SecretImportError::InvalidBatchPosition
            | SecretImportError::MismatchedRecord => Self::SecretImport(error),
        }
    }
}

pub(super) struct BrowserImport<'vault> {
    pub(super) batch: CoalescedSecretImport<'vault>,
    pub(super) target: ImportTarget,
}

#[derive(Default)]
struct BrowserImportBatchOffset(usize);

impl BrowserImportBatchOffset {
    const ITEMS_PER_TASK: usize = 16;

    #[must_use]
    async fn before_next_item(self) -> Self {
        let Self(offset) = self;
        if let 0 = offset % Self::ITEMS_PER_TASK {
            future::sleep(Duration::ZERO).await;
        }
        Self(offset + 1)
    }
}

impl BrowserImport<'_> {
    pub(super) async fn prepare(self) -> Result<PreparedSecretImport, NookError> {
        let mut step = self.batch.against(self.target);
        let mut offset = BrowserImportBatchOffset::default();
        loop {
            let pending = match step {
                SecretImportStep::Complete(prepared) => return Ok(prepared),
                SecretImportStep::Pending(pending) => pending,
            };
            offset = offset.before_next_item().await;
            step = pending.advance()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::future::{Either, select};
    use nook_core::{
        EventGraph, ImportCatalogMode, ImportProjection, IncomingSecretImport, LiveSecretIndex,
        SecretId, SecretImportChanges, SecretValue, SecureNoteSecret, VaultKeys, VaultOperation,
        VaultProjection, VaultSessionCrypto,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn missing_stored_type_reports_the_record_id() -> anyhow::Result<()> {
        let id = SecretId::parse("secret_abcdefghijk")?;
        let error = NookError::from(SecretImportError::MissingType(id.clone()));
        assert_eq!(
            error.to_string(),
            "Database error: Secret secret_abcdefghijk is missing its type."
        );
        assert!(matches!(
            error,
            NookError::SecretImport(SecretImportError::MissingType(missing)) if missing == id
        ));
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
    async fn preparation_yields_to_a_task_before_finishing_the_encrypted_batch()
    -> anyhow::Result<()> {
        let vault = VaultSessionCrypto::try_from(VaultKeys::generate()?)?;
        let items = (0..33)
            .map(|index| {
                SecretValue::SecureNote(SecureNoteSecret {
                    title: "Recovery".to_owned(),
                    note: format!("unique note {index}"),
                })
            })
            .collect::<Vec<_>>();
        let preparation = BrowserImport {
            batch: IncomingSecretImport::from(items).coalesce(&vault)?,
            target: ImportTarget {
                live: LiveSecretIndex::from(ImportProjection {
                    projection: VaultProjection::default(),
                    graph: &EventGraph::new(),
                }),
                catalog: ImportCatalogMode::Disabled,
            },
        }
        .prepare();
        futures_util::pin_mut!(preparation);
        let task = future::sleep(Duration::ZERO);
        futures_util::pin_mut!(task);
        let prepared = match select(preparation, task).await {
            Either::Right(((), preparation)) => preparation.await?,
            Either::Left(_) => {
                anyhow::bail!("Import preparation blocked the scheduled browser task")
            }
        };
        assert_eq!(usize::from(prepared.skipped_duplicates()), 0);
        let SecretImportChanges::Append { operations, .. } = SecretImportChanges::from(prepared)
        else {
            anyhow::bail!("Missing prepared import");
        };
        assert_eq!(operations.len(), 33);
        assert!(
            operations
                .iter()
                .all(|operation| matches!(operation, VaultOperation::SecretCreated { .. }))
        );
        Ok(())
    }
}
