//! Parsed local event bytes bound to their requested content address.
//! This does not establish signature validity or vault authorization.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::NookError;
use crate::storage::StorageError;
#[cfg(test)]
use nook_core::GenesisImportRequest;
use nook_core::{
    EventCopyComparison, EventId, EventLogLocation, EventStorageBytes, KeyringEvent, VaultEvent,
};
use std::borrow::Cow;

/// Event bytes parsed with the schema of the namespace they are stored in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ParsedLogEvent {
    Vault(VaultEvent),
    Keyring(KeyringEvent),
}

impl ParsedLogEvent {
    pub(super) fn compare_copy(&self, other: &Self) -> EventCopyComparison {
        match (self, other) {
            (Self::Keyring(existing), Self::Keyring(incoming)) => existing.compare_copy(incoming),
            (Self::Vault(existing), Self::Vault(incoming)) if existing == incoming => {
                EventCopyComparison::KeepExisting
            }
            _ => EventCopyComparison::Diverged,
        }
    }

    fn require_location(&self, location: &EventLogLocation) -> Result<(), NookError> {
        match (self, location) {
            (Self::Vault(event), EventLogLocation::Vault(store))
                if &event.body.store_id == store =>
            {
                Ok(())
            }
            (Self::Keyring(event), EventLogLocation::Keyring(keyring))
                if &event.body.keyring_id == keyring =>
            {
                Ok(())
            }
            _ => Err(NookError::CloudInventoryConflict),
        }
    }

    pub(super) fn id(&self) -> nook_core::EventResult<EventId> {
        match self {
            Self::Vault(event) => event.id(),
            Self::Keyring(event) => event.id(),
        }
    }
}

/// A stored envelope interpreted in precisely one namespace.
pub(super) struct LogDocument<'a> {
    pub(super) bytes: &'a EventStorageBytes,
    pub(super) location: &'a EventLogLocation,
}

impl LogDocument<'_> {
    pub(super) fn current(self) -> Result<ParsedLogEvent, NookError> {
        let location = self.location;
        let event = self.decode_current()?;
        event.require_location(location)?;
        Ok(event)
    }

    fn decode_current(self) -> nook_core::EventResult<ParsedLogEvent> {
        match self.location {
            EventLogLocation::Keyring(_) => {
                KeyringEvent::parse_storage_bytes(self.bytes).map(ParsedLogEvent::Keyring)
            }
            EventLogLocation::Vault(_) => {
                VaultEvent::parse_remote_event_storage_bytes(self.bytes).map(ParsedLogEvent::Vault)
            }
        }
    }

    /// Older keyring copies must keep their provenance for comparison. They
    /// cannot enter the current-envelope admission path used for new writes.
    pub(super) fn provider(self) -> nook_core::EventResult<ParsedLogEvent> {
        match self.location {
            EventLogLocation::Keyring(keyring) => {
                KeyringEvent::parse_provider_bytes(self.bytes, keyring).map(ParsedLogEvent::Keyring)
            }
            EventLogLocation::Vault(_) => {
                VaultEvent::parse_remote_event_storage_bytes(self.bytes).map(ParsedLogEvent::Vault)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, strum::Display)]
pub enum EventWriteProvider {
    Drive,
    GitHub,
    CloudKit,
    S3,
    Folder,
    #[cfg(test)]
    Test,
}

impl crate::NookDatabase {
    /// Check the actual serialized bytes before any journal or event row is staged.
    pub(super) fn checked_vault_event(
        bytes: &nook_core::EventStorageBytes,
    ) -> Result<VaultEvent, NookError> {
        let event =
            VaultEvent::parse_event_storage_bytes(bytes).map_err(StorageError::StoredEvent)?;
        event.validate_encrypted_payloads()?;
        Ok(event)
    }
}

pub(crate) struct CheckedEventWrite<'a> {
    event_id: &'a EventId,
    bytes: Cow<'a, EventStorageBytes>,
    location: &'a EventLogLocation,
    event: ParsedLogEvent,
}

/// Named values required to check one content-addressed write.
pub(crate) struct CheckedEventWriteRequest<'a> {
    pub(crate) bytes: Cow<'a, EventStorageBytes>,
    pub(crate) event_id: &'a EventId,
    pub(crate) location: &'a EventLogLocation,
    pub(crate) provider: EventWriteProvider,
}

impl<'a> TryFrom<CheckedEventWriteRequest<'a>> for CheckedEventWrite<'a> {
    type Error = NookError;

    fn try_from(request: CheckedEventWriteRequest<'a>) -> Result<Self, NookError> {
        let CheckedEventWriteRequest {
            bytes,
            event_id,
            location,
            provider,
        } = request;
        let event = LogDocument {
            bytes: &bytes,
            location,
        }
        .decode_current()
        .map_err(|source| StorageError::ProviderEvent { provider, source })?;
        match &event {
            ParsedLogEvent::Vault(value) => value.validate_encrypted_payloads()?,
            ParsedLogEvent::Keyring(value) => value.validate_encrypted_payloads()?,
        }
        let actual = event.id()?;
        if actual != *event_id {
            return Err(NookError::Serialization(format!(
                "{provider} event id mismatch: expected {event_id}, got {actual}"
            )));
        }
        event.require_location(location)?;
        Ok(Self {
            event_id,
            bytes,
            location,
            event,
        })
    }
}

impl CheckedEventWrite<'_> {
    #[must_use]
    pub(crate) fn event_id(&self) -> &EventId {
        self.event_id
    }

    #[must_use]
    pub(crate) fn storage(&self) -> &EventStorageBytes {
        &self.bytes
    }

    pub(super) fn parsed(&self) -> &ParsedLogEvent {
        &self.event
    }

    /// The log the event was checked for.
    #[must_use]
    pub(crate) fn location(&self) -> &EventLogLocation {
        self.location
    }

    /// An already present event can satisfy a write only when its full
    /// contents match, including any signature and keyring provenance.
    pub(super) fn compare(
        &self,
        bytes: &EventStorageBytes,
    ) -> nook_core::EventResult<EventCopyComparison> {
        if bytes == self.storage() {
            return Ok(EventCopyComparison::KeepExisting);
        }
        let existing = LogDocument {
            bytes,
            location: self.location,
        }
        .provider()?;
        Ok(existing.compare_copy(&self.event))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use nook_core::{
        Ed25519Signature, GenesisImportPayload, IsoTimestamp, SigningIdentity, StoreId,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    /// One signed vault event, shared by the provider adapter tests.
    pub(crate) struct EventFixture {
        pub(crate) event_id: EventId,
        pub(crate) event: VaultEvent,
        pub(crate) bytes: Vec<u8>,
    }

    impl EventFixture {
        pub(crate) fn new() -> anyhow::Result<Self> {
            let (identity, _) = SigningIdentity::generate()?;
            let event = VaultEvent::build_genesis_import_event(GenesisImportRequest {
                store_id: &StoreId::parse("store_testtoken11")?,
                actor_id: &identity.actor_id()?,
                key_epoch: &EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?,
                payload: GenesisImportPayload {
                    source_content_hash: nook_auth2::Sha256Hex::parse(&"deadbeef".repeat(8))?,
                    secrets: vec![],
                },
                created_at: &IsoTimestamp::parse("2026-06-28T00:00:00Z")?,
                signing_key: identity.signing_key(),
            })?;
            Ok(Self {
                event_id: event.id()?,
                bytes: VaultEvent::serialize_event_storage_yaml(&event)?.into(),
                event,
            })
        }

        /// The fixture as a checked write into one log.
        pub(crate) fn checked<'a>(
            &'a self,
            location: &'a EventLogLocation,
        ) -> Result<CheckedEventWrite<'a>, NookError> {
            CheckedEventWrite::try_from(CheckedEventWriteRequest {
                bytes: Cow::Owned(self.bytes.clone().into()),
                event_id: &self.event_id,
                location,
                provider: EventWriteProvider::Test,
            })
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
    fn checked_write_preserves_bytes_and_compares_the_complete_event() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let location = EventLogLocation::Vault(fixture.event.body.store_id.clone());
        let checked = fixture.checked(&location)?;
        assert_eq!(checked.event_id(), &fixture.event_id);
        assert_eq!(
            checked.storage(),
            &EventStorageBytes::from(fixture.bytes.clone())
        );
        assert_eq!(
            checked.compare(checked.storage())?,
            EventCopyComparison::KeepExisting
        );
        let mut equivalent = fixture.bytes.clone();
        equivalent.extend_from_slice(b"\n");
        assert_eq!(
            checked.compare(&equivalent.into())?,
            EventCopyComparison::KeepExisting
        );
        assert!(matches!(
            checked.compare(&b"invalid event".to_vec().into()),
            Err(nook_core::EventError::ParseRemoteEvent(_))
        ));
        let mut changed = fixture.event.clone();
        changed.signature = Ed25519Signature::try_from(format!("ed25519:{}", "11".repeat(64)))?;
        assert_eq!(
            checked.compare(&VaultEvent::serialize_event_storage_yaml(&changed)?)?,
            EventCopyComparison::Diverged
        );
        Ok(())
    }

    /// Every store write takes a checked event, so a malformed one is refused
    /// with its provider's label before any store, and any request, is
    /// reached.
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn admission_reports_the_provider_and_distinguishes_malformed_from_misaddressed()
    -> anyhow::Result<()> {
        let event_id = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        let location = EventLogLocation::Vault(StoreId::parse("store_abcdefghijk")?);
        let refused = CheckedEventWrite::try_from(CheckedEventWriteRequest {
            bytes: Cow::Owned(vec![0xff].into()),
            event_id: &event_id,
            location: &location,
            provider: EventWriteProvider::GitHub,
        });
        let Err(
            error @ NookError::Storage(StorageError::ProviderEvent {
                provider: EventWriteProvider::GitHub,
                ..
            }),
        ) = refused
        else {
            anyhow::bail!("expected a provider event parse error");
        };
        assert!(
            error
                .to_string()
                .starts_with("Serialization error: GitHub event parse:")
        );
        use std::error::Error;
        assert!(
            error
                .source()
                .and_then(Error::source)
                .is_some_and(|source| source.is::<nook_core::EventError>())
        );

        let fixture = EventFixture::new()?;
        let misplaced = CheckedEventWrite::try_from(CheckedEventWriteRequest {
            bytes: Cow::Owned(fixture.bytes.clone().into()),
            event_id: &fixture.event_id,
            location: &location,
            provider: EventWriteProvider::Drive,
        });
        assert!(matches!(misplaced, Err(NookError::CloudInventoryConflict)));
        let misaddressed = CheckedEventWrite::try_from(CheckedEventWriteRequest {
            bytes: Cow::Owned(fixture.bytes.into()),
            event_id: &event_id,
            location: &location,
            provider: EventWriteProvider::Drive,
        });
        assert!(
            matches!(misaddressed, Err(NookError::Serialization(message)) if message == format!("Drive event id mismatch: expected {event_id}, got {}", fixture.event_id))
        );
        Ok(())
    }
}
