use super::super::fixture::{SignedFrontier, SignedVault};
use super::super::{PendingKeyringReconciliation, PendingKeyringReconciliationProgress};
use super::{Checkpoint, ReconciliationAdmission, ResolvedKeyringPersistence};
use crate::storage::keyring::KEYRING_DIRECTORY_KEY;
use crate::{IdbPutStringRequest, NookDatabase, NookError, StoredStringRecord};
use nook_core::KeyringVaultEventId;
use wasm_bindgen_test::wasm_bindgen_test;

struct PersistenceFixture {
    vault: SignedVault,
    committed: SignedFrontier,
    marker: String,
}

impl PersistenceFixture {
    async fn install() -> Result<Self, NookError> {
        let vault = SignedVault::new().await?;
        let committed = vault.committed_rotation().await?;
        let StoredStringRecord::Stored(marker) = vault.marker().await? else {
            return Err(NookError::invariant("expected a committed journal"));
        };
        Ok(Self {
            vault,
            committed,
            marker,
        })
    }

    async fn resolved(&self) -> Result<ResolvedKeyringPersistence<'_>, NookError> {
        let ReconciliationAdmission::Resolved(resolved) = self
            .vault
            .reconciliation(&self.committed)
            .resolve(Checkpoint::Current)
            .await?
        else {
            return Err(NookError::invariant(
                "a single checkpoint must not need a merge",
            ));
        };
        Ok(resolved)
    }

    async fn assert_marker(&self) -> Result<(), NookError> {
        assert_eq!(
            self.vault.marker().await?,
            StoredStringRecord::Stored(self.marker.clone())
        );
        Ok(())
    }

    async fn replace_marker(&self, marker: &str) -> Result<(), NookError> {
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: &self.vault.journal().key(),
            value: marker,
        })
        .await
    }
}

#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
#[wasm_bindgen_test]
async fn keyring_is_durable_before_exact_marker_completion() -> Result<(), NookError> {
    let fixture = PersistenceFixture::install().await?;
    let persisted = fixture.resolved().await?.persist().await?;
    fixture.assert_marker().await?;
    fixture.vault.assert_bound(&fixture.committed).await?;
    persisted.complete().await?;
    assert!(matches!(
        fixture.vault.marker().await?,
        StoredStringRecord::MissingKey
    ));
    NookDatabase::clear_vault_db().await
}

#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
#[wasm_bindgen_test]
async fn invalid_journal_or_directory_preserves_both_records() -> Result<(), NookError> {
    let fixture = PersistenceFixture::install().await?;
    let before = NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?;
    let mut forged = PendingKeyringReconciliation::decode(&fixture.marker)?;
    forged.previous_checkpoint = KeyringVaultEventId::try_from(&fixture.committed.checkpoint)?;
    let forged = forged.encode()?;
    fixture.replace_marker(&forged).await?;
    assert!(
        fixture
            .vault
            .reconciliation(&fixture.committed)
            .reconcile()
            .await
            .is_err()
    );
    assert_eq!(
        fixture.vault.marker().await?,
        StoredStringRecord::Stored(forged)
    );
    assert_eq!(
        NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?,
        before
    );
    fixture.replace_marker(&fixture.marker).await?;
    NookDatabase::idb_put_string(IdbPutStringRequest {
        key: KEYRING_DIRECTORY_KEY,
        value: "{malformed",
    })
    .await?;
    assert!(matches!(
        fixture
            .vault
            .reconciliation(&fixture.committed)
            .reconcile()
            .await,
        Err(NookError::IndexedDb(_))
    ));
    fixture.assert_marker().await?;
    assert_eq!(
        NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?,
        StoredStringRecord::Stored("{malformed".to_owned())
    );
    NookDatabase::clear_vault_db().await
}

#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
#[wasm_bindgen_test]
async fn dropping_continuations_never_cleans_the_marker() -> Result<(), NookError> {
    let fixture = PersistenceFixture::install().await?;
    let before = NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?;
    {
        let _resolved = fixture.resolved().await?;
    }
    {
        let _unpolled_persistence = fixture.resolved().await?.persist();
    }
    fixture.assert_marker().await?;
    assert_eq!(
        NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?,
        before
    );
    {
        let _persisted = fixture.resolved().await?.persist().await?;
    }
    fixture.assert_marker().await?;
    {
        let _unpolled_completion = fixture.resolved().await?.persist().await?.complete();
    }
    fixture.assert_marker().await?;
    fixture.vault.assert_bound(&fixture.committed).await?;
    NookDatabase::clear_vault_db().await
}

#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
#[wasm_bindgen_test]
async fn cleanup_preserves_a_successor_marker() -> Result<(), NookError> {
    let fixture = PersistenceFixture::install().await?;
    let persisted = fixture.resolved().await?.persist().await?;
    let successor = PendingKeyringReconciliation {
        store_id: fixture.vault.store_id.clone(),
        previous_key_epoch: KeyringVaultEventId::try_from(&fixture.committed.key_epoch)?,
        previous_checkpoint: KeyringVaultEventId::try_from(&fixture.committed.checkpoint)?,
        progress: PendingKeyringReconciliationProgress::Prepared {
            plan_envelope: fixture.vault.app_key.seal_utf8("successor")?,
        },
    };
    let successor_raw = successor.encode()?;
    fixture.replace_marker(&successor_raw).await?;
    persisted.complete().await?;
    assert_eq!(
        fixture.vault.marker().await?,
        StoredStringRecord::Stored(successor_raw)
    );
    NookDatabase::clear_vault_db().await
}

#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
    )
)]
#[wasm_bindgen_test]
async fn stale_tab_cannot_prepare_rotation_or_merge_after_signed_rotation() -> Result<(), NookError>
{
    let vault = SignedVault::new().await?;
    let stale = vault.genesis().await?;
    let current = vault.rotate(&stale).await?;
    let persistence =
        crate::storage::event_db::VaultEventPersistence::new((&vault.store_id).into());
    assert!(
        persistence
            .strict_epoch_heads(&stale.key_epoch)
            .await
            .is_err()
    );
    assert_eq!(
        persistence.strict_epoch_heads(&current.key_epoch).await?,
        vec![current.checkpoint.clone()]
    );

    vault.fork(&current).await?;
    let heads = persistence.strict_epoch_heads(&current.key_epoch).await?;
    assert_eq!(heads.len(), 2);
    assert!(
        persistence
            .strict_epoch_heads(&stale.key_epoch)
            .await
            .is_err()
    );
    assert!(vault.reconciliation(&stale).reconcile().await.is_err());
    assert!(matches!(vault.reconciliation(&current).reconcile().await?,
        super::KeyringReconciliationProgress::MergeRequired { parents } if parents == heads));
    assert_eq!(
        persistence.strict_epoch_heads(&current.key_epoch).await?,
        heads
    );
    NookDatabase::clear_vault_db().await
}
