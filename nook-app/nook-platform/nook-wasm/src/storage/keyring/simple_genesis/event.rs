#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Sealed signer preparation and exact-marker event pinning.
use super::{
    PENDING_SIMPLE_GENESIS_KEY, PendingSimpleGenesis, PendingSimpleGenesisEvent,
    PendingSimpleGenesisV1, PinnedSimpleGenesisEvent,
};
use crate::StoredStringRecord;
use crate::{IndexedDbUpdate, NookDatabase};
use crate::{NookError, storage::indexed_db};
use indexed_db::{StringUpdateGuard, StringUpdateResult};
use nook_core::{AgeArmoredCiphertext, AppKey};
use std::{cell::RefCell, rc::Rc};
use zeroize::Zeroizing;
pub(crate) struct SimpleGenesisEventInput<'a> {
    pub(crate) app_key: &'a AppKey,
    pub(crate) proposed_yaml: String,
    pub(crate) proposed_signing_seed: Zeroizing<String>,
}
/// Prepared ciphertext is private and consumed by the original guarded journal
/// update. The pending report itself remains cloneable and is not a capability.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::simple_genesis::event::PreparedSimpleGenesisEvent;
/// ```
struct PreparedSimpleGenesisEvent {
    app_key: AppKey,
    expected: PendingSimpleGenesis,
    proposed_yaml: String,
    proposed_signing_seed: Zeroizing<String>,
    proposed_signing_seed_envelope: AgeArmoredCiphertext,
}
impl PendingSimpleGenesisV1 {
    fn prepare_event(
        &self,
        input: SimpleGenesisEventInput<'_>,
    ) -> Result<PreparedSimpleGenesisEvent, NookError> {
        let pending = self;
        let SimpleGenesisEventInput {
            app_key,
            proposed_yaml,
            proposed_signing_seed,
        } = input;
        let proposed_signing_seed_envelope = app_key
            .seal_utf8(&proposed_signing_seed)
            .map_err(|error| NookError::Database(error.to_string()))?;
        let app_key = app_key.clone();
        let expected = pending.clone();
        Ok(PreparedSimpleGenesisEvent {
            app_key,
            expected,
            proposed_yaml,
            proposed_signing_seed,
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
impl PreparedSimpleGenesisEvent {
    async fn persist(self) -> Result<PinnedSimpleGenesisEvent, NookError> {
        let Self {
            app_key,
            expected,
            proposed_yaml,
            proposed_signing_seed,
            proposed_signing_seed_envelope,
        } = self;
        let selected = Rc::new(RefCell::new(Err(NookError::IndexedDb(
            "Pending Simple genesis event produced no result.".to_owned(),
        ))));
        let captured = Rc::clone(&selected);
        let disposition = NookDatabase::idb_update_string(IndexedDbUpdate {
            key: PENDING_SIMPLE_GENESIS_KEY,
            guard: StringUpdateGuard::Unconditional,
            update: move |raw| {
                let raw = match raw {
                    StoredStringRecord::Stored(raw) => raw,
                    StoredStringRecord::MissingKey => {
                        return Err(NookError::IndexedDb(
                            "Pending Simple genesis marker disappeared.".to_owned(),
                        ));
                    }
                };
                let mut current = PendingSimpleGenesis::try_from(raw.as_str())?;
                if current.store_id != expected.store_id
                    || current.keyring_id != expected.keyring_id
                    || current.created_at != expected.created_at
                {
                    return Err(NookError::IndexedDb(
                        "Pending Simple genesis marker changed during event creation.".to_owned(),
                    ));
                }
                let pinned = match current.event_state.clone() {
                    PendingSimpleGenesisEvent::AwaitingEvent {} => {
                        current.event_state = PendingSimpleGenesisEvent::EventPinned {
                            event_yaml: proposed_yaml.clone(),
                            signing_seed_envelope: proposed_signing_seed_envelope,
                        };
                        PinnedSimpleGenesisEvent {
                            event_yaml: proposed_yaml,
                            signing_seed: proposed_signing_seed,
                        }
                    }
                    PendingSimpleGenesisEvent::EventPinned {
                        event_yaml,
                        signing_seed_envelope,
                    } => PinnedSimpleGenesisEvent {
                        event_yaml,
                        signing_seed: Zeroizing::new(
                            app_key
                                .open_utf8(&signing_seed_envelope)
                                .map_err(|error| NookError::Database(error.to_string()))?
                                .into_inner(),
                        ),
                    },
                };
                *captured.borrow_mut() = Ok(pinned);
                String::try_from(&current)
            },
        })
        .await?;
        if disposition != StringUpdateResult::Applied {
            return Err(NookError::IndexedDb(
                "Pending Simple genesis event update was rejected.".to_owned(),
            ));
        }
        selected.replace(Err(NookError::IndexedDb(
            "Pending Simple genesis event produced no result.".to_owned(),
        )))
    }
}
#[cfg(test)]
mod tests {
    use super::{
        NookError, PENDING_SIMPLE_GENESIS_KEY, PendingSimpleGenesis, SimpleGenesisEventInput,
    };
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::keyring;

    use crate::{IdbPutStringRequest, NookDatabase, StoredStringRecord};
    use keyring::OrdinarySimpleGenesisRequest;
    use nook_core::{AppKey, IsoTimestamp, KeyringId};
    use wasm_bindgen_test::wasm_bindgen_test;
    use zeroize::Zeroizing;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn pending_genesis_reuses_first_complete_signed_event() -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let app_key = AppKey::generate()?;
        let pending = OrdinarySimpleGenesisRequest {
            app_key: &app_key,
            label: "Personal",
        }
        .begin_or_resume()
        .await?;
        let first = pending
            .pin_event(SimpleGenesisEventInput {
                app_key: &app_key,
                proposed_yaml: PinningFixture::event_yaml()?,
                proposed_signing_seed: Zeroizing::new("first-seed".to_owned()),
            })
            .await?;
        let stored = match NookDatabase::idb_get_string(PENDING_SIMPLE_GENESIS_KEY).await? {
            StoredStringRecord::Stored(value) => Ok(value),
            StoredStringRecord::MissingKey => {
                Err(NookError::IndexedDb("Marker disappeared.".to_owned()))
            }
        }?;
        assert!(!stored.contains("first-seed"));
        assert!(stored.contains("signingSeedEnvelope"));
        let resumed = pending
            .pin_event(SimpleGenesisEventInput {
                app_key: &app_key,
                proposed_yaml: PinningFixture::event_yaml()?,
                proposed_signing_seed: Zeroizing::new("other-seed".to_owned()),
            })
            .await?;
        assert_eq!(resumed.event_yaml, first.event_yaml);
        let same_signer = resumed.signing_seed == first.signing_seed;
        assert!(same_signer);
        NookDatabase::clear_keyring_directory_for_test().await
    }

    struct PinningFixture {
        app_key: AppKey,
        pending: PendingSimpleGenesis,
        event_yaml: String,
    }
    impl PinningFixture {
        fn event_yaml() -> Result<String, NookError> {
            let event =
                EventFixture::new().map_err(|_| NookError::invariant("Invalid fixture event"))?;
            String::from_utf8(event.bytes)
                .map_err(|_| NookError::invariant("Invalid fixture encoding"))
        }
        async fn new() -> Result<Self, NookError> {
            let app_key = AppKey::generate()?;
            let pending = OrdinarySimpleGenesisRequest {
                app_key: &app_key,
                label: "Pinning fixture",
            }
            .begin_or_resume()
            .await?;
            Ok(Self {
                app_key,
                pending,
                event_yaml: Self::event_yaml()?,
            })
        }
    }
    impl<'a> From<&'a PinningFixture> for SimpleGenesisEventInput<'a> {
        fn from(fixture: &'a PinningFixture) -> Self {
            Self {
                app_key: &fixture.app_key,
                proposed_yaml: fixture.event_yaml.clone(),
                proposed_signing_seed: Zeroizing::new("fixture-signer-content".to_owned()),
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
        NookDatabase::clear_keyring_directory_for_test().await?;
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
        NookDatabase::clear_keyring_directory_for_test().await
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
        NookDatabase::clear_keyring_directory_for_test().await?;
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
        assert_eq!(pinned.event_yaml, fixture.event_yaml);
        let exact_signer = pinned.signing_seed.as_str() == "fixture-signer-content";
        assert!(exact_signer);
        let stored = fixture.marker().await?;
        assert!(!stored.contains("fixture-signer-content"));
        let resumed = fixture
            .pending
            .prepare_event((&fixture).into())?
            .persist()
            .await?;
        assert_eq!(resumed.event_yaml, pinned.event_yaml);
        let same_signer = resumed.signing_seed == pinned.signing_seed;
        assert!(same_signer);
        assert_eq!(fixture.marker().await?, stored);
        NookDatabase::clear_keyring_directory_for_test().await
    }
}
