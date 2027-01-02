#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Crash-safe Simple-vault genesis marker lifecycle.

use super::KeyringOperationError;
use super::marker::PendingMarker;
use crate::BrowserTimestamp;
use crate::KeyringDbEnsureLocalKeyringForAppKey;
use crate::StoredStringRecord;
use crate::{IndexedDbUpdate, NookDatabase};
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use nook_core::{AgeArmoredCiphertext, IsoTimestamp, StoreId};
mod event;
pub(crate) use event::SimpleGenesisEventInput;

use std::{cell::RefCell, rc::Rc};

use serde::{Deserialize, Serialize};

use crate::NookError;
use crate::storage::indexed_db::{AtomicStringWrite, StringUpdateGuard};

pub(crate) const PENDING_SIMPLE_GENESIS_KEY: &str = "pending_simple_genesis_v1";

// The IndexedDB key selects V1. The pinned signed event and sealed seed stay unmodified.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PendingSimpleGenesisV1 {
    pub(crate) store_id: nook_core::StoreId,
    #[serde(rename = "identityId")]
    pub(crate) keyring_id: nook_core::KeyringId,
    pub(crate) created_at: nook_core::IsoTimestamp,
    pub(crate) event_state: PendingSimpleGenesisEvent,
}

impl Versioned for PendingSimpleGenesisV1 {
    type Family = PendingSimpleGenesisVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub(crate) type PendingSimpleGenesis = Current<PendingSimpleGenesisVersions>;

pub(crate) enum PendingSimpleGenesisVersions {
    V1(PendingSimpleGenesisV1),
}

impl VersionFamily for PendingSimpleGenesisVersions {
    type Current = PendingSimpleGenesisV1;
    const ID: ObjectId = ObjectId::PendingSimpleGenesis;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(value) = self;
        value
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum PendingSimpleGenesisEvent {
    // An empty struct rejects extra state fields that a unit variant would ignore.
    AwaitingEvent {},
    EventPinned {
        #[serde(rename = "eventYaml")]
        event_yaml: nook_core::EventStorageDocument,
        #[serde(rename = "signingSeedEnvelope")]
        signing_seed_envelope: nook_core::AgeArmoredCiphertext,
    },
}

#[derive(Debug)]
pub(crate) enum SimpleGenesisProgress {
    NotPending,
    Pending(Box<PendingSimpleGenesis>),
}

impl From<PendingSimpleGenesisV1> for SimpleGenesisProgress {
    fn from(pending: PendingSimpleGenesisV1) -> Self {
        Self::Pending(Box::new(pending))
    }
}

#[cfg(test)]
impl TryFrom<SimpleGenesisProgress> for PendingSimpleGenesisV1 {
    type Error = NookError;

    fn try_from(progress: SimpleGenesisProgress) -> Result<Self, Self::Error> {
        match progress {
            SimpleGenesisProgress::Pending(pending) => Ok(*pending),
            SimpleGenesisProgress::NotPending => Err(NookError::IndexedDb(
                "Pending Simple genesis is missing.".to_owned(),
            )),
        }
    }
}

impl TryFrom<&str> for PendingSimpleGenesisV1 {
    type Error = NookError;

    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        let stored = PendingMarker::Genesis
            .check_objects(raw)
            .and_then(|()| serde_json::from_str::<Self>(raw))
            .map_err(|error| KeyringOperationError::GenesisDecode(error.into()))?;
        Ok(PendingSimpleGenesisVersions::V1(stored).curr())
    }
}
impl PendingSimpleGenesisV1 {
    pub(in crate::storage) fn validate_for_storage(&self) -> Result<(), NookError> {
        if let PendingSimpleGenesisEvent::EventPinned {
            event_yaml,
            signing_seed_envelope,
        } = &self.event_state
        {
            if !AgeArmoredCiphertext::is_recipient_envelope(signing_seed_envelope.as_str()) {
                return Err(NookError::invariant("Invalid protected genesis signer"));
            }
            let event = NookDatabase::checked_vault_event(&event_yaml.into())?;
            self.validate_root(&event.body)?;
            event.validate_envelope(&self.store_id)?;
        }
        Ok(())
    }
}
impl TryFrom<&PendingSimpleGenesisV1> for AtomicStringWrite {
    type Error = NookError;

    fn try_from(marker: &PendingSimpleGenesisV1) -> Result<Self, Self::Error> {
        marker.validate_for_storage()?;
        serde_json::to_string(marker)
            .map(Self::from)
            .map_err(KeyringOperationError::GenesisEncode)
            .map_err(NookError::from)
    }
}
impl PendingSimpleGenesisV1 {
    pub(crate) async fn load_for_store(store_id: &str) -> Result<SimpleGenesisProgress, NookError> {
        if store_id.is_empty() {
            return Ok(SimpleGenesisProgress::NotPending);
        }
        let store_id = StoreId::parse(store_id).map_err(KeyringOperationError::Validation)?;
        let SimpleGenesisProgress::Pending(pending) = PendingSimpleGenesis::load().await? else {
            return Ok(SimpleGenesisProgress::NotPending);
        };
        Ok(if pending.store_id == store_id {
            SimpleGenesisProgress::from(*pending)
        } else {
            SimpleGenesisProgress::NotPending
        })
    }
    pub(crate) async fn load() -> Result<SimpleGenesisProgress, NookError> {
        match NookDatabase::idb_get_string(PENDING_SIMPLE_GENESIS_KEY).await? {
            StoredStringRecord::MissingKey => Ok(SimpleGenesisProgress::NotPending),
            StoredStringRecord::Stored(raw) => {
                PendingSimpleGenesis::try_from(raw.as_str()).map(SimpleGenesisProgress::from)
            }
        }
    }
}
pub(crate) struct OrdinarySimpleGenesisRequest<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) label: &'a str,
}
impl OrdinarySimpleGenesisRequest<'_> {
    pub(crate) async fn begin_or_resume(self) -> Result<PendingSimpleGenesis, NookError> {
        let Self { app_key, label } = self;
        if let StoredStringRecord::Stored(raw) =
            NookDatabase::idb_get_string(PENDING_SIMPLE_GENESIS_KEY).await?
        {
            return PendingSimpleGenesis::try_from(raw.as_str());
        }
        let keyring =
            NookDatabase::ensure_local_keyring_for_app_key(KeyringDbEnsureLocalKeyringForAppKey {
                app_key,
                label,
            })
            .await?;
        let proposed = PendingSimpleGenesis {
            store_id: nook_core::StoreId::generate().map_err(KeyringOperationError::Membership)?,
            keyring_id: keyring.keyring_id,
            created_at: IsoTimestamp::try_from(BrowserTimestamp::now())
                .map_err(KeyringOperationError::Validation)?,
            event_state: PendingSimpleGenesisEvent::AwaitingEvent {},
        };
        let selected = Rc::new(RefCell::new(Err(NookError::IndexedDb(
            "Pending Simple genesis produced no result.".to_owned(),
        ))));
        let captured = Rc::clone(&selected);
        AtomicStringWrite::update(IndexedDbUpdate {
            key: PENDING_SIMPLE_GENESIS_KEY,
            guard: StringUpdateGuard::Unconditional,
            update: move |current| {
                let pending = match current {
                    StoredStringRecord::MissingKey => proposed,
                    StoredStringRecord::Stored(raw) => {
                        PendingSimpleGenesis::try_from(raw.as_str())?
                    }
                };
                let encoded = AtomicStringWrite::try_from(&pending)?;
                *captured.borrow_mut() = Ok(pending);
                Ok(encoded)
            },
        })
        .await?;
        selected.replace(Err(NookError::IndexedDb(
            "Pending Simple genesis produced no result.".to_owned(),
        )))
    }
}
#[cfg(test)]
mod tests {
    use crate::{NookDatabase, StoredStringRecord};

    use nook_core::KeyringCreation;

    use nook_core::{AppKey, IsoTimestamp, KeyringId, MultiDeviceError};

    use super::{
        AtomicStringWrite, OrdinarySimpleGenesisRequest, PENDING_SIMPLE_GENESIS_KEY,
        PendingSimpleGenesis,
    };
    use crate::NookError;
    use crate::storage::keyring;

    use keyring::SimpleGenesisCompletion;
    use nook_core::MemberLabelState;

    use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

    wasm_bindgen_test_configure!(run_in_browser);

    #[test]
    fn genesis_key_identifies_an_untagged_marker_and_unknown_state_is_rejected()
    -> anyhow::Result<()> {
        let pending = PendingSimpleGenesis {
            store_id: nook_core::StoreId::parse("store_abcdefghijk")?,
            keyring_id: KeyringId::parse("idn_abcdefghijk")?,
            created_at: IsoTimestamp::parse("2000-01-01T00:00:00Z")?,
            event_state: super::PendingSimpleGenesisEvent::AwaitingEvent {},
        };
        let expected = r#"{"storeId":"store_abcdefghijk","identityId":"idn_abcdefghijk","createdAt":"2000-01-01T00:00:00Z","eventState":{"kind":"awaiting-event"}}"#;
        assert_eq!(PENDING_SIMPLE_GENESIS_KEY, "pending_simple_genesis_v1");
        AtomicStringWrite::try_from(&pending)?.assert_wire(expected);
        AtomicStringWrite::try_from(&PendingSimpleGenesis::try_from(expected)?)?
            .assert_wire(expected);
        for invalid in [
            r#"["store_abcdefghijk","idn_abcdefghijk","2000-01-01T00:00:00Z",{"kind":"awaiting-event"}]"#,
            r#"{"storeId":"store_abcdefghijk","identityId":"idn_abcdefghijk","createdAt":"2000-01-01T00:00:00Z","eventState":["awaiting-event"]}"#,
            r#"{"version":2,"storeId":"store_abcdefghijk","identityId":"idn_abcdefghijk","createdAt":"2000-01-01T00:00:00Z","eventState":{"kind":"awaiting-event"}}"#,
            r#"{"storeId":"store_abcdefghijk","identityId":"idn_abcdefghijk","createdAt":"2000-01-01T00:00:00Z","eventState":{"kind":"awaiting-event","unexpected":true}}"#,
            r#"{"storeId":"store_abcdefghijk","identityId":"idn_abcdefghijk","createdAt":"2000-01-01T00:00:00Z","eventState":{"kind":"unknown-state"}}"#,
        ] {
            let Err(error) = PendingSimpleGenesis::try_from(invalid) else {
                anyhow::bail!("invalid pending marker was accepted");
            };
            assert!(matches!(
                &error,
                NookError::KeyringOperation(super::KeyringOperationError::GenesisDecode(_))
            ));
            assert_eq!(
                error.to_string(),
                "IndexedDB error: Pending Simple genesis decode error."
            );
            assert!(!format!("{error:?}").contains("unknown-state"));
        }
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
    async fn pending_genesis_survives_selection_change() -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let app_key = AppKey::generate();
        let pending = OrdinarySimpleGenesisRequest {
            app_key: &app_key,
            label: "Personal",
        }
        .begin_or_resume()
        .await?;
        let another_key = AppKey::generate();
        let selected_key = another_key.clone();
        NookDatabase::update_keyring_directory(move |mut directory| {
            let resolved_keyring = directory
                .create_keyring(KeyringCreation {
                    label: "Work",
                    app_key: &selected_key,
                    member_label: MemberLabelState::Unnamed,
                })
                .map_err(MultiDeviceError::from)?;
            directory = resolved_keyring.directory;
            Ok(directory)
        })
        .await?;
        let resumed = OrdinarySimpleGenesisRequest {
            app_key: &app_key,
            label: "Ignored",
        }
        .begin_or_resume()
        .await?;
        assert_eq!(resumed.store_id, pending.store_id);
        assert_eq!(resumed.keyring_id, pending.keyring_id);
        SimpleGenesisCompletion { pending: &pending }
            .clear_pending()
            .await?;
        let replacement = OrdinarySimpleGenesisRequest {
            app_key: &another_key,
            label: "Work",
        }
        .begin_or_resume()
        .await?;
        assert_ne!(replacement.store_id, pending.store_id);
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
    async fn cleanup_preserves_marker_when_any_completion_keyring_differs() -> Result<(), NookError>
    {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let app_key = AppKey::generate();
        let pending = OrdinarySimpleGenesisRequest {
            app_key: &app_key,
            label: "Personal",
        }
        .begin_or_resume()
        .await?;
        let original = match NookDatabase::idb_get_string(PENDING_SIMPLE_GENESIS_KEY).await? {
            StoredStringRecord::Stored(value) => Ok(value),
            StoredStringRecord::MissingKey => Err(NookError::Database(
                "Pending genesis marker is missing.".to_owned(),
            )),
        }?;
        let different_store = PendingSimpleGenesis {
            store_id: nook_core::StoreId::generate()?,
            ..pending.clone()
        };
        let different_keyring = PendingSimpleGenesis {
            keyring_id: KeyringId::generate()?,
            ..pending.clone()
        };
        let different_time = PendingSimpleGenesis {
            created_at: IsoTimestamp::parse("2000-01-01T00:00:00Z")?,
            ..pending.clone()
        };
        assert_ne!(different_store.store_id, pending.store_id);
        assert_ne!(different_keyring.keyring_id, pending.keyring_id);
        assert_ne!(different_time.created_at, pending.created_at);
        for completed in [different_store, different_keyring, different_time] {
            SimpleGenesisCompletion {
                pending: &completed,
            }
            .clear_pending()
            .await?;
            assert_eq!(
                NookDatabase::idb_get_string(PENDING_SIMPLE_GENESIS_KEY).await?,
                StoredStringRecord::Stored(original.clone())
            );
        }
        SimpleGenesisCompletion { pending: &pending }
            .clear_pending()
            .await?;
        assert!(matches!(
            NookDatabase::idb_get_string(PENDING_SIMPLE_GENESIS_KEY).await?,
            StoredStringRecord::MissingKey
        ));
        NookDatabase::clear_keyring_directory_for_test().await
    }
}
