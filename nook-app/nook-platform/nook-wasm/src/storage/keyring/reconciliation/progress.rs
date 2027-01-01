#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Serialized marker progression, separate from runtime continuations.
use super::super::marker::PendingMarker;
use super::NookError;
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use nook_core::{AgeArmoredCiphertext, KeyringVaultEventId, StoreId};

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PendingKeyringReconciliationV2 {
    pub(super) store_id: StoreId,
    pub(super) previous_key_epoch: KeyringVaultEventId,
    pub(super) previous_checkpoint: KeyringVaultEventId,
    pub(super) progress: PendingKeyringReconciliationProgress,
}

impl Versioned for PendingKeyringReconciliationV2 {
    type Family = PendingKeyringReconciliationVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

pub(crate) type PendingKeyringReconciliation = Current<PendingKeyringReconciliationVersions>;

pub(crate) enum PendingKeyringReconciliationVersions {
    V2(PendingKeyringReconciliationV2),
}

impl VersionFamily for PendingKeyringReconciliationVersions {
    type Current = PendingKeyringReconciliationV2;
    const ID: ObjectId = ObjectId::PendingKeyringReconciliation;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(value) = self;
        value
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum PendingKeyringReconciliationProgress {
    Prepared {
        plan_envelope: AgeArmoredCiphertext,
    },
    EpochCommitted {
        key_epoch: KeyringVaultEventId,
        plan_envelope: AgeArmoredCiphertext,
    },
    Committed {
        key_epoch: KeyringVaultEventId,
        checkpoint: KeyringVaultEventId,
    },
}

impl TryFrom<&str> for PendingKeyringReconciliationV2 {
    type Error = NookError;

    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        let stored = PendingMarker::Reconciliation
            .check_objects(raw)
            .and_then(|()| serde_json::from_str::<Self>(raw))
            .map_err(|_| {
                NookError::IndexedDb(
                    "Keyring reconciliation marker decode error: invalid record.".to_owned(),
                )
            })?;
        Ok(PendingKeyringReconciliationVersions::V2(stored).curr())
    }
}
impl PendingKeyringReconciliationV2 {
    pub(super) fn validate_for_storage(&self) -> Result<(), NookError> {
        match &self.progress {
            PendingKeyringReconciliationProgress::Prepared { plan_envelope }
            | PendingKeyringReconciliationProgress::EpochCommitted { plan_envelope, .. } => {
                if !AgeArmoredCiphertext::is_recipient_envelope(plan_envelope.as_str()) {
                    return Err(NookError::invariant(
                        "Invalid protected reconciliation plan",
                    ));
                }
            }
            PendingKeyringReconciliationProgress::Committed { .. } => {}
        }
        Ok(())
    }
}
impl TryFrom<&PendingKeyringReconciliationV2> for String {
    type Error = NookError;

    fn try_from(marker: &PendingKeyringReconciliationV2) -> Result<Self, Self::Error> {
        marker.validate_for_storage()?;
        serde_json::to_string(marker).map_err(|_| {
            NookError::IndexedDb("Keyring reconciliation marker encode error.".to_owned())
        })
    }
}
pub(super) enum ReconciliationUpdate {
    Epoch {
        key_epoch: KeyringVaultEventId,
    },
    Checkpoint {
        key_epoch: KeyringVaultEventId,
        checkpoint: KeyringVaultEventId,
    },
}
impl From<&ReconciliationUpdate> for &'static str {
    fn from(update: &ReconciliationUpdate) -> Self {
        match update {
            ReconciliationUpdate::Epoch { .. } => "epoch",
            ReconciliationUpdate::Checkpoint { .. } => "checkpoint",
        }
    }
}
impl ReconciliationUpdate {
    pub(super) fn apply(
        self,
        mut pending: PendingKeyringReconciliation,
    ) -> Result<PendingKeyringReconciliation, NookError> {
        match self {
            Self::Epoch {
                key_epoch: expected_key_epoch,
            } => {
                pending.progress = match pending.progress {
                    PendingKeyringReconciliationProgress::Prepared { plan_envelope } => {
                        PendingKeyringReconciliationProgress::EpochCommitted {
                            key_epoch: expected_key_epoch,
                            plan_envelope,
                        }
                    }
                    PendingKeyringReconciliationProgress::EpochCommitted {
                        key_epoch,
                        plan_envelope,
                    } if key_epoch == expected_key_epoch => {
                        PendingKeyringReconciliationProgress::EpochCommitted {
                            key_epoch,
                            plan_envelope,
                        }
                    }
                    PendingKeyringReconciliationProgress::EpochCommitted { .. }
                    | PendingKeyringReconciliationProgress::Committed { .. } => {
                        return Err(NookError::IndexedDb(
                            "Keyring reconciliation epoch changed unexpectedly.".to_owned(),
                        ));
                    }
                };
            }
            Self::Checkpoint {
                key_epoch: expected_key_epoch,
                checkpoint: committed_checkpoint,
            } => {
                pending.progress = match pending.progress {
                    PendingKeyringReconciliationProgress::EpochCommitted { key_epoch, .. }
                        if key_epoch == expected_key_epoch =>
                    {
                        PendingKeyringReconciliationProgress::Committed {
                            key_epoch,
                            checkpoint: committed_checkpoint,
                        }
                    }
                    PendingKeyringReconciliationProgress::Committed {
                        key_epoch,
                        checkpoint,
                    } if key_epoch == expected_key_epoch && checkpoint == committed_checkpoint => {
                        PendingKeyringReconciliationProgress::Committed {
                            key_epoch,
                            checkpoint,
                        }
                    }
                    _ => {
                        return Err(NookError::IndexedDb(
                            "Keyring reconciliation checkpoint changed unexpectedly.".to_owned(),
                        ));
                    }
                };
            }
        }
        Ok(pending)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PendingKeyringReconciliation, PendingKeyringReconciliationProgress, ReconciliationUpdate,
    };
    use crate::NookError;
    use nook_core::{AppKey, KeyringVaultEventId, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[test]
    fn current_marker_uses_only_the_v2_store_key_and_preserves_committed_progress()
    -> anyhow::Result<()> {
        use super::super::KeyringReconciliationStore;
        let marker = PendingKeyringReconciliation {
            store_id: StoreId::parse("store_abcdefghijk")?,
            previous_key_epoch: ProgressFixture::event_id('a')?,
            previous_checkpoint: ProgressFixture::event_id('b')?,
            progress: PendingKeyringReconciliationProgress::Committed {
                key_epoch: ProgressFixture::event_id('c')?,
                checkpoint: ProgressFixture::event_id('d')?,
            },
        };
        let store = KeyringReconciliationStore::from(&marker.store_id);
        assert_eq!(
            String::from(&store),
            "pending_identity_reconciliation_v2:store_abcdefghijk"
        );
        assert!(KeyringReconciliationStore::matches_key(&String::from(
            &store
        )));
        assert!(!KeyringReconciliationStore::matches_key(
            "vault:store_abcdefghijk"
        ));
        let encoded = String::try_from(&marker)?;
        assert!(encoded.starts_with(r#"{"storeId":"store_abcdefghijk","previousKeyEpoch":"#));
        assert!(encoded.contains(r#""progress":{"kind":"committed","key_epoch":"#));
        assert!(!encoded.contains("version"));
        let read = PendingKeyringReconciliation::try_from(encoded.as_str())?;
        assert_eq!(read, marker);
        assert_eq!(String::try_from(&read)?, encoded);
        let positional = serde_json::to_string(&(
            &marker.store_id,
            &marker.previous_key_epoch,
            &marker.previous_checkpoint,
            &marker.progress,
        ))?;
        assert!(PendingKeyringReconciliation::try_from(positional.as_str()).is_err());
        let array_progress = r#"{
            "storeId":"store_abcdefghijk",
            "previousKeyEpoch":"sha256u:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "previousCheckpoint":"sha256u:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "progress":["committed","sha256u:ccccccccccccccccccccccccccccccccccccccccccc","sha256u:ddddddddddddddddddddddddddddddddddddddddddd"]
        }"#;
        assert!(PendingKeyringReconciliation::try_from(array_progress).is_err());
        Ok(())
    }

    struct ProgressFixture {
        prepared: PendingKeyringReconciliation,
        epoch: KeyringVaultEventId,
        checkpoint: KeyringVaultEventId,
    }

    impl ProgressFixture {
        fn event_id(fill: char) -> Result<KeyringVaultEventId, NookError> {
            KeyringVaultEventId::parse(&format!("sha256u:{}", fill.to_string().repeat(43)))
                .map_err(|error| NookError::Database(error.to_string()))
        }

        fn new() -> Result<Self, NookError> {
            Ok(Self {
                prepared: PendingKeyringReconciliation {
                    store_id: StoreId::parse("store_abcdefghijk")
                        .map_err(|error| NookError::Database(error.to_string()))?,
                    previous_key_epoch: Self::event_id('a')?,
                    previous_checkpoint: Self::event_id('b')?,
                    progress: PendingKeyringReconciliationProgress::Prepared {
                        plan_envelope: AppKey::generate()?.seal_utf8("rotation-plan")?,
                    },
                },
                epoch: Self::event_id('c')?,
                checkpoint: Self::event_id('d')?,
            })
        }

        fn epoch_update(&self) -> ReconciliationUpdate {
            ReconciliationUpdate::Epoch {
                key_epoch: self.epoch.clone(),
            }
        }

        fn checkpoint_update(&self) -> ReconciliationUpdate {
            ReconciliationUpdate::Checkpoint {
                key_epoch: self.epoch.clone(),
                checkpoint: self.checkpoint.clone(),
            }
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
    fn progression_preserves_keyring_and_accepts_identical_stage_updates() -> Result<(), NookError>
    {
        let fixture = ProgressFixture::new()?;
        let epoch = fixture.epoch_update().apply(fixture.prepared.clone())?;
        assert_eq!(epoch.store_id, fixture.prepared.store_id);
        assert_eq!(
            epoch.previous_key_epoch,
            fixture.prepared.previous_key_epoch
        );
        assert_eq!(
            epoch.previous_checkpoint,
            fixture.prepared.previous_checkpoint
        );
        assert_eq!(fixture.epoch_update().apply(epoch.clone())?, epoch);
        let committed = fixture.checkpoint_update().apply(epoch)?;
        assert_eq!(
            fixture.checkpoint_update().apply(committed.clone())?,
            committed
        );
        assert_eq!(
            PendingKeyringReconciliation::try_from(String::try_from(&committed)?.as_str())?,
            committed
        );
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
    fn checkpoint_requires_the_committed_epoch_and_cannot_change_it() -> Result<(), NookError> {
        let fixture = ProgressFixture::new()?;
        assert!(
            matches!(fixture.checkpoint_update().apply(fixture.prepared.clone()),
            Err(NookError::IndexedDb(message)) if message == "Keyring reconciliation checkpoint changed unexpectedly.")
        );
        let epoch = fixture.epoch_update().apply(fixture.prepared.clone())?;
        let wrong_epoch = ReconciliationUpdate::Epoch {
            key_epoch: ProgressFixture::event_id('e')?,
        };
        assert!(matches!(wrong_epoch.apply(epoch.clone()),
            Err(NookError::IndexedDb(message)) if message == "Keyring reconciliation epoch changed unexpectedly."));
        let committed = fixture.checkpoint_update().apply(epoch)?;
        assert!(matches!(fixture.epoch_update().apply(committed.clone()),
            Err(NookError::IndexedDb(message)) if message == "Keyring reconciliation epoch changed unexpectedly."));
        let changed = ReconciliationUpdate::Checkpoint {
            key_epoch: fixture.epoch,
            checkpoint: ProgressFixture::event_id('e')?,
        };
        assert!(matches!(changed.apply(committed),
            Err(NookError::IndexedDb(message)) if message == "Keyring reconciliation checkpoint changed unexpectedly."));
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
    fn malformed_marker_keeps_decode_error_context() {
        assert!(matches!(PendingKeyringReconciliation::try_from("{broken"),
            Err(NookError::IndexedDb(message)) if message.starts_with("Keyring reconciliation marker decode error:")));
    }
}
