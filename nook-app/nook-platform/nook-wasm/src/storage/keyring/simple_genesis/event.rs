#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Sealed signer preparation and exact-marker event pinning.
use super::{
    PENDING_SIMPLE_GENESIS_KEY, PendingSimpleGenesis, PendingSimpleGenesisEvent,
    PendingSimpleGenesisV1,
};
use crate::StoredStringRecord;
use crate::storage::keyring::CheckedKeyringSigningMaterial;
use crate::storage::keyring::local_key_store::GenesisOwner;
use crate::{IndexedDbUpdate, NookDatabase};
use crate::{NookError, storage::indexed_db};
use indexed_db::{StringUpdateGuard, StringUpdateResult};
use nook_core::{
    AgeArmoredCiphertext, AppKey, DeviceSigningPublicKey, EventStorageBytes, EventStorageDocument,
    SigningIdentity, SigningSeedHex, VaultEvent, VaultEventBody, VaultOperation,
};

pub(crate) struct SimpleGenesisEventInput<'a> {
    pub(crate) app_key: &'a AppKey,
    pub(crate) body: VaultEventBody,
    pub(crate) signer: &'a CheckedKeyringSigningMaterial,
}
/// Only an authenticated pin can be checked against the live signer after the transaction.
pub(crate) struct PinnedSimpleGenesisEvent {
    event: EventStorageBytes,
    signing_public_key: DeviceSigningPublicKey,
}
impl PinnedSimpleGenesisEvent {
    pub(crate) fn confirm_current(
        self,
        protected: &SigningIdentity,
    ) -> Result<EventStorageBytes, NookError> {
        if self.signing_public_key != DeviceSigningPublicKey::from(protected) {
            return Err(NookError::Database(
                "Genesis signer does not match this identity.".to_owned(),
            ));
        }
        Ok(self.event)
    }
}

/// Prepared ciphertext is private and consumed by the original guarded journal
/// update. The pending report itself remains cloneable and is not a capability.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::simple_genesis::event::PreparedSimpleGenesisEvent;
/// ```
struct PreparedSimpleGenesisEvent<'a> {
    app_key: &'a AppKey,
    expected: &'a PendingSimpleGenesis,
    body: VaultEventBody,
    signer: &'a SigningIdentity,
    proposed_signing_seed_envelope: AgeArmoredCiphertext,
}

impl PendingSimpleGenesisV1 {
    pub(super) fn validate_root(&self, body: &VaultEventBody) -> Result<(), NookError> {
        if self.store_id != body.store_id
            || self.created_at != body.created_at
            || !body.parents.is_empty()
            || !matches!(
                body.operations.as_slice(),
                [VaultOperation::VaultImported { .. }, members @ ..]
                    if members.iter().all(|op| matches!(op, VaultOperation::JoinApproved { .. }))
            )
        {
            return Err(NookError::Database(
                "Genesis event does not match the pending vault root.".to_owned(),
            ));
        }
        Ok(())
    }

    fn prepare_event<'a>(
        &'a self,
        input: SimpleGenesisEventInput<'a>,
    ) -> Result<PreparedSimpleGenesisEvent<'a>, NookError> {
        let SimpleGenesisEventInput {
            app_key,
            body,
            signer,
        } = input;
        let proposed_signing_seed_envelope = signer.seal_for_genesis(GenesisOwner {
            app_key,
            keyring_id: &self.keyring_id,
        })?;
        Ok(PreparedSimpleGenesisEvent {
            app_key,
            expected: self,
            body,
            signer: signer.identity(),
            proposed_signing_seed_envelope,
        })
    }
    pub(crate) async fn pin_event(
        &self,
        input: SimpleGenesisEventInput<'_>,
    ) -> Result<PinnedSimpleGenesisEvent, NookError> {
        self.prepare_event(input)?.persist().await
    }
}
impl PreparedSimpleGenesisEvent<'_> {
    fn select(self, current: &mut PendingSimpleGenesis) -> Result<EventStorageBytes, NookError> {
        if current.store_id != self.expected.store_id
            || current.keyring_id != self.expected.keyring_id
            || current.created_at != self.expected.created_at
        {
            return Err(NookError::IndexedDb(
                "Pending Simple genesis marker changed during event creation.".to_owned(),
            ));
        }
        let signing_public_key = DeviceSigningPublicKey::from(self.signer);
        let wrong_signer =
            || NookError::Database("Genesis event belongs to another signer.".to_owned());
        let event = match &current.event_state {
            PendingSimpleGenesisEvent::AwaitingEvent {} => {
                // Validate and sign only if this transaction selected our proposal.
                // A retry must not depend on an unused replacement body.
                current.validate_root(&self.body)?;
                if self.body.actor_signing_public_key != signing_public_key
                    || self.body.actor_id != self.signer.actor_id()?
                {
                    return Err(wrong_signer());
                }
                let signed = self.signer.sign_event(self.body)?;
                let bytes = VaultEvent::serialize_event_storage_yaml(&signed)?;
                let event_yaml = EventStorageDocument::try_from(&bytes)
                    .map_err(|error| NookError::Serialization(error.to_string()))?;
                current.event_state = PendingSimpleGenesisEvent::EventPinned {
                    event_yaml,
                    signing_seed_envelope: self.proposed_signing_seed_envelope,
                };
                bytes
            }
            PendingSimpleGenesisEvent::EventPinned {
                event_yaml,
                signing_seed_envelope,
            } => {
                let seed = SigningSeedHex::try_from(
                    self.app_key
                        .open_utf8(signing_seed_envelope)
                        .map_err(|error| NookError::Database(error.to_string()))?,
                )
                .map_err(nook_core::EventError::from)?;
                let restored =
                    DeviceSigningPublicKey::try_from(&seed).map_err(nook_core::EventError::from)?;
                let bytes = EventStorageBytes::from(event_yaml);
                if restored != signing_public_key
                    || VaultEvent::parse_event_storage_bytes(&bytes)?
                        .body
                        .actor_signing_public_key
                        != signing_public_key
                {
                    return Err(wrong_signer());
                }
                bytes
            }
        };
        Ok(event)
    }

    async fn persist(self) -> Result<PinnedSimpleGenesisEvent, NookError> {
        let mut selected = Err(NookError::IndexedDb(
            "Pending Simple genesis event produced no result.".to_owned(),
        ));
        let disposition = NookDatabase::idb_update_string(IndexedDbUpdate {
            key: PENDING_SIMPLE_GENESIS_KEY,
            guard: StringUpdateGuard::Unconditional,
            update: |raw| {
                let StoredStringRecord::Stored(raw) = raw else {
                    return Err(NookError::IndexedDb(
                        "Pending Simple genesis marker disappeared.".to_owned(),
                    ));
                };
                let mut current = PendingSimpleGenesis::try_from(raw.as_str())?;
                let signing_public_key = DeviceSigningPublicKey::from(self.signer);
                let event = self.select(&mut current)?;
                // Encoding validates the selected root, signer, signature and ciphertext.
                let encoded = String::try_from(&current)?;
                selected = Ok(PinnedSimpleGenesisEvent {
                    event,
                    signing_public_key,
                });
                Ok(encoded)
            },
        })
        .await?;
        if disposition != StringUpdateResult::Applied {
            return Err(NookError::IndexedDb(
                "Pending Simple genesis event update was rejected.".to_owned(),
            ));
        }
        selected
    }
}
#[cfg(test)]
mod tests {
    use super::{
        NookError, PendingSimpleGenesis, PendingSimpleGenesisEvent, SimpleGenesisEventInput,
    };
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::keyring;

    use crate::{IdbPutStringRequest, NookDatabase, StoredStringRecord};
    use keyring::{
        CheckedKeyringSigningMaterial, LocalKeyringSigner, OrdinarySimpleGenesisRequest,
    };
    use nook_core::{
        AppKey, EventStorageBytes, IsoTimestamp, KeyringId, VaultEvent, VaultEventBody,
    };
    use wasm_bindgen_test::wasm_bindgen_test;
    struct PinningFixture {
        app_key: AppKey,
        pending: PendingSimpleGenesis,
        body: VaultEventBody,
        signer: CheckedKeyringSigningMaterial,
    }
    impl PinningFixture {
        async fn new() -> Result<Self, NookError> {
            let app_key = AppKey::generate()?;
            let wrapped = NookDatabase::passkey_fixture(&app_key)?;
            NookDatabase::save_new_protected_local_keyring(
                crate::KeyringDbSaveNewProtectedLocalKeyring {
                    app_key: &app_key,
                    record: &wrapped,
                    label: "Pinning fixture",
                },
            )
            .await?;
            let signer = LocalKeyringSigner { app_key: &app_key }
                .load_protected()
                .await?;
            let pending = OrdinarySimpleGenesisRequest {
                app_key: &app_key,
                label: "Pinning fixture",
            }
            .begin_or_resume()
            .await?;
            let mut body = EventFixture::new()
                .map_err(|_| NookError::invariant("Invalid fixture event"))?
                .event
                .body;
            body.actor_id = signer.identity().actor_id()?;
            body.actor_signing_public_key = signer.identity().into();
            body.store_id = pending.store_id.clone();
            body.created_at = pending.created_at.clone();
            Ok(Self {
                app_key,
                pending,
                body,
                signer,
            })
        }
    }
    impl<'a> From<&'a PinningFixture> for SimpleGenesisEventInput<'a> {
        fn from(fixture: &'a PinningFixture) -> Self {
            Self {
                app_key: &fixture.app_key,
                body: fixture.body.clone(),
                signer: &fixture.signer,
            }
        }
    }
    impl PinningFixture {
        async fn marker(&self) -> Result<String, NookError> {
            match NookDatabase::idb_get_string(super::PENDING_SIMPLE_GENESIS_KEY).await? {
                StoredStringRecord::Stored(value) => Ok(value),
                StoredStringRecord::MissingKey => Err(NookError::IndexedDb(
                    "Pinning marker disappeared.".to_owned(),
                )),
            }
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
    async fn pinning_rejects_each_changed_marker_keyring_without_overwriting()
    -> Result<(), NookError> {
        NookDatabase::clear_vault_db().await?;
        let fixture = PinningFixture::new().await?;
        let original = fixture.marker().await?;
        let different_store = PendingSimpleGenesis {
            store_id: nook_core::StoreId::generate()?,
            ..fixture.pending.clone()
        };
        let different_keyring = PendingSimpleGenesis {
            keyring_id: KeyringId::generate()?,
            ..fixture.pending.clone()
        };
        let different_time = PendingSimpleGenesis {
            created_at: IsoTimestamp::parse("2000-01-01T00:00:00Z")?,
            ..fixture.pending.clone()
        };
        assert_ne!(different_store.store_id, fixture.pending.store_id);
        assert_ne!(different_keyring.keyring_id, fixture.pending.keyring_id);
        assert_ne!(different_time.created_at, fixture.pending.created_at);
        // A signer cannot be reassigned before preparation or in a concurrent tab.
        let other_app = AppKey::generate()?;
        assert!(matches!(
            fixture.pending.prepare_event(SimpleGenesisEventInput {
                app_key: &other_app,
                ..SimpleGenesisEventInput::from(&fixture)
            }),
            Err(NookError::Database(message)) if message == "Genesis event belongs to another signer."
        ));
        assert!(matches!(
            different_keyring.prepare_event(SimpleGenesisEventInput::from(&fixture)),
            Err(NookError::Database(message)) if message == "Genesis event belongs to another signer."
        ));
        assert_eq!(fixture.marker().await?, original);
        for replacement in [different_store, different_keyring, different_time] {
            NookDatabase::idb_put_string(IdbPutStringRequest {
                key: super::PENDING_SIMPLE_GENESIS_KEY,
                value: &original,
            })
            .await?;
            let prepared = fixture.pending.prepare_event((&fixture).into())?;
            let replacement = String::try_from(&replacement)?;
            NookDatabase::idb_put_string(IdbPutStringRequest {
                key: super::PENDING_SIMPLE_GENESIS_KEY,
                value: &replacement,
            })
            .await?;
            assert!(
                matches!(prepared.persist().await, Err(NookError::IndexedDb(message)) if message == "Pending Simple genesis marker changed during event creation.")
            );
            assert_eq!(fixture.marker().await?, replacement);
        }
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
    async fn genesis_selection_rejects_unrelated_proposals_and_replayed_roots() -> anyhow::Result<()>
    {
        NookDatabase::clear_vault_db().await?;
        let fixture = PinningFixture::new().await?;
        let original = fixture.marker().await?;
        let mut proposal = SimpleGenesisEventInput::from(&fixture);
        proposal.body.store_id = nook_core::StoreId::generate()?;
        assert!(matches!(
            fixture.pending.pin_event(proposal).await,
            Err(NookError::Database(message)) if message == "Genesis event does not match the pending vault root."
        ));
        assert_eq!(fixture.marker().await?, original);
        fixture
            .pending
            .pin_event(SimpleGenesisEventInput::from(&fixture))
            .await?;
        let mut replay = PendingSimpleGenesis::try_from(fixture.marker().await?.as_str())?;
        // The signature is valid, but its root now belongs to a different creation attempt.
        replay.created_at = IsoTimestamp::parse("2000-01-01T00:00:00Z")?;
        let encoded = serde_json::to_string(&replay)?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: super::PENDING_SIMPLE_GENESIS_KEY,
            value: &encoded,
        })
        .await?;
        assert!(matches!(
            replay.pin_event(SimpleGenesisEventInput::from(&fixture)).await,
            Err(NookError::Database(message)) if message == "Genesis event does not match the pending vault root."
        ));
        assert_eq!(fixture.marker().await?, encoded);
        NookDatabase::clear_vault_db().await?;
        Ok(())
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn prepared_event_drop_preserves_marker_and_consumption_pins_once()
    -> Result<(), NookError> {
        NookDatabase::clear_vault_db().await?;
        let fixture = PinningFixture::new().await?;
        let original = fixture.marker().await?;
        {
            let _prepared = fixture.pending.prepare_event((&fixture).into())?;
        }
        assert_eq!(fixture.marker().await?, original);
        {
            let _unpolled = fixture.pending.prepare_event((&fixture).into())?.persist();
        }
        assert_eq!(fixture.marker().await?, original);
        let pinned = fixture
            .pending
            .prepare_event((&fixture).into())?
            .persist()
            .await?;
        let event = VaultEvent::parse_event_storage_bytes(&pinned.event)?;
        assert_eq!(event.body, fixture.body);
        assert_eq!(
            pinned.signing_public_key,
            nook_core::DeviceSigningPublicKey::from(fixture.signer.identity())
        );
        let stored = fixture.marker().await?;
        let PendingSimpleGenesisEvent::EventPinned { event_yaml, .. } =
            PendingSimpleGenesis::try_from(stored.as_str())?.event_state
        else {
            return Err(NookError::invariant("Expected a pinned genesis event"));
        };
        assert_eq!(EventStorageBytes::from(&event_yaml), pinned.event);
        assert!(stored.contains("signingSeedEnvelope"));
        assert!(!stored.contains("signingSeed\""));
        let mut different = SimpleGenesisEventInput::from(&fixture);
        different.body.created_at = IsoTimestamp::parse("2000-01-01T00:00:00Z")?;
        let resumed = fixture.pending.pin_event(different).await?;
        assert_eq!(resumed.event, pinned.event);
        assert_eq!(resumed.signing_public_key, pinned.signing_public_key);
        assert_eq!(fixture.marker().await?, stored);
        NookDatabase::clear_vault_db().await
    }
}
