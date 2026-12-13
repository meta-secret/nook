#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Serialized marker progression, separate from runtime continuations.
use super::super::marker::PendingMarker;
use super::NookError;
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionError, VersionFamily, Versioned, VersionedObject,
};
use nook_core::{AgeArmoredCiphertext, IdentityVaultEventId, StoreId};

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PendingIdentityReconciliationV2 {
    pub(super) store_id: StoreId,
    pub(super) previous_key_epoch: IdentityVaultEventId,
    pub(super) previous_checkpoint: IdentityVaultEventId,
    pub(super) progress: PendingIdentityReconciliationProgress,
}

impl Versioned for PendingIdentityReconciliationV2 {
    type Family = PendingIdentityReconciliationVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

pub(crate) type PendingIdentityReconciliation = Current<PendingIdentityReconciliationVersions>;

pub(crate) enum PendingIdentityReconciliationVersions {
    V2(PendingIdentityReconciliationV2),
}

impl VersionFamily for PendingIdentityReconciliationVersions {
    type Current = PendingIdentityReconciliationV2;
    const ID: ObjectId = ObjectId::PendingIdentityReconciliation;

    fn version(&self) -> Result<ObjectVersion, VersionError> {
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
pub(super) enum PendingIdentityReconciliationProgress {
    Prepared {
        plan_envelope: AgeArmoredCiphertext,
    },
    EpochCommitted {
        key_epoch: IdentityVaultEventId,
        plan_envelope: AgeArmoredCiphertext,
    },
    Committed {
        key_epoch: IdentityVaultEventId,
        checkpoint: IdentityVaultEventId,
    },
}

impl PendingIdentityReconciliationV2 {
    pub(super) fn decode(raw: &str) -> Result<PendingIdentityReconciliation, NookError> {
        let stored = PendingMarker::Reconciliation
            .check_objects(raw)
            .and_then(|()| serde_json::from_str::<Self>(raw))
            .map_err(|_| {
                NookError::IndexedDb(
                    "Identity reconciliation marker decode error: invalid record.".to_owned(),
                )
            })?;
        Ok(PendingIdentityReconciliationVersions::V2(stored).curr())
    }
    pub(super) fn validate_for_storage(&self) -> Result<(), NookError> {
        match &self.progress {
            PendingIdentityReconciliationProgress::Prepared { plan_envelope }
            | PendingIdentityReconciliationProgress::EpochCommitted { plan_envelope, .. } => {
                if !AgeArmoredCiphertext::is_recipient_envelope(plan_envelope.as_str()) {
                    return Err(NookError::invariant(
                        "Invalid protected reconciliation plan",
                    ));
                }
            }
            PendingIdentityReconciliationProgress::Committed { .. } => {}
        }
        Ok(())
    }
    pub(super) fn encode(&self) -> Result<String, NookError> {
        self.validate_for_storage()?;
        serde_json::to_string(self).map_err(|_| {
            NookError::IndexedDb("Identity reconciliation marker encode error.".to_owned())
        })
    }
}
pub(super) enum ReconciliationUpdate {
    Epoch {
        key_epoch: IdentityVaultEventId,
    },
    Checkpoint {
        key_epoch: IdentityVaultEventId,
        checkpoint: IdentityVaultEventId,
    },
}
impl ReconciliationUpdate {
    pub(super) fn stage(&self) -> &'static str {
        match self {
            Self::Epoch { .. } => "epoch",
            Self::Checkpoint { .. } => "checkpoint",
        }
    }
    pub(super) fn apply(
        self,
        mut pending: PendingIdentityReconciliation,
    ) -> Result<PendingIdentityReconciliation, NookError> {
        match self {
            Self::Epoch {
                key_epoch: expected_key_epoch,
            } => {
                pending.progress = match pending.progress {
                    PendingIdentityReconciliationProgress::Prepared { plan_envelope } => {
                        PendingIdentityReconciliationProgress::EpochCommitted {
                            key_epoch: expected_key_epoch,
                            plan_envelope,
                        }
                    }
                    PendingIdentityReconciliationProgress::EpochCommitted {
                        key_epoch,
                        plan_envelope,
                    } if key_epoch == expected_key_epoch => {
                        PendingIdentityReconciliationProgress::EpochCommitted {
                            key_epoch,
                            plan_envelope,
                        }
                    }
                    PendingIdentityReconciliationProgress::EpochCommitted { .. }
                    | PendingIdentityReconciliationProgress::Committed { .. } => {
                        return Err(NookError::IndexedDb(
                            "Identity reconciliation epoch changed unexpectedly.".to_owned(),
                        ));
                    }
                };
            }
            Self::Checkpoint {
                key_epoch: expected_key_epoch,
                checkpoint: committed_checkpoint,
            } => {
                pending.progress = match pending.progress {
                    PendingIdentityReconciliationProgress::EpochCommitted { key_epoch, .. }
                        if key_epoch == expected_key_epoch =>
                    {
                        PendingIdentityReconciliationProgress::Committed {
                            key_epoch,
                            checkpoint: committed_checkpoint,
                        }
                    }
                    PendingIdentityReconciliationProgress::Committed {
                        key_epoch,
                        checkpoint,
                    } if key_epoch == expected_key_epoch && checkpoint == committed_checkpoint => {
                        PendingIdentityReconciliationProgress::Committed {
                            key_epoch,
                            checkpoint,
                        }
                    }
                    _ => {
                        return Err(NookError::IndexedDb(
                            "Identity reconciliation checkpoint changed unexpectedly.".to_owned(),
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
        PendingIdentityReconciliation, PendingIdentityReconciliationProgress, ReconciliationUpdate,
    };
    use crate::NookError;
    use nook_core::{AppKey, IdentityVaultEventId, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[test]
    fn current_marker_uses_only_the_v2_store_key_and_preserves_committed_progress()
    -> anyhow::Result<()> {
        use super::super::IdentityReconciliationStore;
        let marker = PendingIdentityReconciliation {
            store_id: StoreId::parse("store_abcdefghijk")?,
            previous_key_epoch: ProgressFixture::event_id('a')?,
            previous_checkpoint: ProgressFixture::event_id('b')?,
            progress: PendingIdentityReconciliationProgress::Committed {
                key_epoch: ProgressFixture::event_id('c')?,
                checkpoint: ProgressFixture::event_id('d')?,
            },
        };
        let store = IdentityReconciliationStore::new(&marker.store_id);
        assert_eq!(
            store.key(),
            "pending_identity_reconciliation_v2:store_abcdefghijk"
        );
        assert!(IdentityReconciliationStore::matches_key(&store.key()));
        assert!(!IdentityReconciliationStore::matches_key(
            "vault:store_abcdefghijk"
        ));
        let encoded = marker.encode()?;
        assert!(encoded.starts_with(r#"{"storeId":"store_abcdefghijk","previousKeyEpoch":"#));
        assert!(encoded.contains(r#""progress":{"kind":"committed","key_epoch":"#));
        assert!(!encoded.contains("version"));
        let read = PendingIdentityReconciliation::decode(&encoded)?;
        assert_eq!(read, marker);
        assert_eq!(read.encode()?, encoded);
        let positional = serde_json::to_string(&(
            &marker.store_id,
            &marker.previous_key_epoch,
            &marker.previous_checkpoint,
            &marker.progress,
        ))?;
        assert!(PendingIdentityReconciliation::decode(&positional).is_err());
        let array_progress = r#"{
            "storeId":"store_abcdefghijk",
            "previousKeyEpoch":"sha256u:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "previousCheckpoint":"sha256u:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "progress":["committed","sha256u:ccccccccccccccccccccccccccccccccccccccccccc","sha256u:ddddddddddddddddddddddddddddddddddddddddddd"]
        }"#;
        assert!(PendingIdentityReconciliation::decode(array_progress).is_err());
        Ok(())
    }

    struct ProgressFixture {
        prepared: PendingIdentityReconciliation,
        epoch: IdentityVaultEventId,
        checkpoint: IdentityVaultEventId,
    }

    impl ProgressFixture {
        fn event_id(fill: char) -> Result<IdentityVaultEventId, NookError> {
            IdentityVaultEventId::parse(&format!("sha256u:{}", fill.to_string().repeat(43)))
                .map_err(|error| NookError::Database(error.to_string()))
        }

        fn new() -> Result<Self, NookError> {
            Ok(Self {
                prepared: PendingIdentityReconciliation {
                    store_id: StoreId::parse("store_abcdefghijk")
                        .map_err(|error| NookError::Database(error.to_string()))?,
                    previous_key_epoch: Self::event_id('a')?,
                    previous_checkpoint: Self::event_id('b')?,
                    progress: PendingIdentityReconciliationProgress::Prepared {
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
    fn progression_preserves_identity_and_accepts_identical_stage_updates() -> Result<(), NookError>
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
            PendingIdentityReconciliation::decode(&committed.encode()?)?,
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
            Err(NookError::IndexedDb(message)) if message == "Identity reconciliation checkpoint changed unexpectedly.")
        );
        let epoch = fixture.epoch_update().apply(fixture.prepared.clone())?;
        let wrong_epoch = ReconciliationUpdate::Epoch {
            key_epoch: ProgressFixture::event_id('e')?,
        };
        assert!(matches!(wrong_epoch.apply(epoch.clone()),
            Err(NookError::IndexedDb(message)) if message == "Identity reconciliation epoch changed unexpectedly."));
        let committed = fixture.checkpoint_update().apply(epoch)?;
        assert!(matches!(fixture.epoch_update().apply(committed.clone()),
            Err(NookError::IndexedDb(message)) if message == "Identity reconciliation epoch changed unexpectedly."));
        let changed = ReconciliationUpdate::Checkpoint {
            key_epoch: fixture.epoch,
            checkpoint: ProgressFixture::event_id('e')?,
        };
        assert!(matches!(changed.apply(committed),
            Err(NookError::IndexedDb(message)) if message == "Identity reconciliation checkpoint changed unexpectedly."));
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
        assert!(matches!(PendingIdentityReconciliation::decode("{broken"),
            Err(NookError::IndexedDb(message)) if message.starts_with("Identity reconciliation marker decode error:")));
    }
}
