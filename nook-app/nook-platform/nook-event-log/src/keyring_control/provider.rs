//! Read immutable provider copies without changing their transport representation.
//! Only the local copy of a verified flat event receives a current envelope.

use super::{KeyringEventMigration, KeyringEventV2};
use crate::{EventError, EventLogLocation, EventResult, EventStorageBytes, LocalEventWrite};
use nook_auth2::KeyringId;

impl KeyringEventV2 {
    /// Compare the signed event while leaving provider checksums over the original bytes.
    pub fn parse_provider_bytes(
        bytes: &EventStorageBytes,
        keyring: &KeyringId,
    ) -> EventResult<Self> {
        match Self::migrate_storage_bytes(bytes, keyring)? {
            KeyringEventMigration::Current => Self::parse_storage_bytes(bytes),
            KeyringEventMigration::Migrated(event) => Ok(*event),
        }
    }
}

impl LocalEventWrite {
    /// Convert at provider ingress, before graph admission or local persistence.
    /// This cannot open or alter a local generation, or publish to a provider.
    pub fn normalize_provider_copy(self, location: &EventLogLocation) -> EventResult<Self> {
        let keyring = match location {
            EventLogLocation::Vault(_) => return Ok(self),
            EventLogLocation::Keyring(keyring) => keyring,
        };
        let event = KeyringEventV2::migrate_storage_bytes(&self.bytes, keyring)?;
        let actual = match &event {
            KeyringEventMigration::Current => {
                KeyringEventV2::parse_storage_bytes(&self.bytes)?.id()?
            }
            KeyringEventMigration::Migrated(event) => event.id()?,
        };
        if actual != self.event_id {
            return Err(EventError::RemoteEventIdMismatch {
                event_id: self.event_id.to_string(),
            });
        }
        match event {
            KeyringEventMigration::Current => Ok(self),
            KeyringEventMigration::Migrated(event) => Ok(Self {
                event_id: self.event_id,
                bytes: event.serialize_storage_yaml()?,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyring_control::test_fixtures::Fixture;
    use crate::{
        Ed25519Signature, EventCopyComparison, EventId, KeyringControlLog, KeyringEventBody,
    };
    use anyhow::Context;
    use serde::Serialize;
    use std::slice;

    #[derive(Serialize)]
    struct FlatIdentityEvent<'a> {
        #[serde(flatten)]
        body: &'a KeyringEventBody,
        signature: &'a Ed25519Signature,
    }

    impl TryFrom<FlatIdentityEvent<'_>> for EventStorageBytes {
        type Error = serde_yaml::Error;

        fn try_from(event: FlatIdentityEvent<'_>) -> Result<Self, Self::Error> {
            Ok(serde_yaml::to_string(&event)?.into_bytes().into())
        }
    }

    #[test]
    fn historical_provider_genesis_is_admitted_under_its_original_address() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let location = EventLogLocation::Keyring(fixture.keyring_id.clone());
        let id = fixture.log.genesis_id().context("missing genesis")?;
        let event = fixture.log.event(id).context("missing signed body")?;
        let remote = EventStorageBytes::try_from(FlatIdentityEvent {
            body: &event.body,
            signature: &event.signature,
        })?;
        let original = remote.clone();
        let compared = KeyringEventV2::parse_provider_bytes(&remote, &fixture.keyring_id)?;
        assert_eq!(
            compared.compare_copy(event),
            EventCopyComparison::KeepExisting
        );
        let local = LocalEventWrite {
            event_id: id.clone(),
            bytes: remote.clone(),
        }
        .normalize_provider_copy(&location)?;
        assert_eq!(local.bytes, event.serialize_storage_yaml()?);
        let admitted = KeyringControlLog::from(fixture.keyring_id.clone())
            .union_storage_bytes(slice::from_ref(&local.bytes))
            .map_err(|rejection| rejection.cause)?;
        assert_eq!(admitted.event(id), Some(event));
        assert_eq!(
            local.normalize_provider_copy(&location)?.bytes,
            event.serialize_storage_yaml()?
        );
        assert_eq!(remote, original);
        assert!(KeyringEventV2::parse_storage_bytes(&remote).is_err());
        Ok(())
    }

    #[test]
    fn provider_ingress_checks_address_keyring_and_signature() -> anyhow::Result<()> {
        let first = Fixture::new()?;
        let second = Fixture::new()?;
        let location = EventLogLocation::Keyring(first.keyring_id.clone());
        let other = EventLogLocation::Keyring(second.keyring_id.clone());
        let id = first.log.genesis_id().context("missing genesis")?;
        let event = first.log.event(id).context("missing event")?;
        let wrong = second.log.genesis_id().context("missing second genesis")?;
        let different = second.log.event(wrong).context("missing second event")?;
        let write =
            |id: &EventId, signature: &Ed25519Signature| -> anyhow::Result<LocalEventWrite> {
                Ok(LocalEventWrite {
                    event_id: id.clone(),
                    bytes: EventStorageBytes::try_from(FlatIdentityEvent {
                        body: &event.body,
                        signature,
                    })?,
                })
            };
        assert!(matches!(
            write(wrong, &event.signature)?.normalize_provider_copy(&location),
            Err(EventError::RemoteEventIdMismatch { .. })
        ));
        assert!(
            write(id, &event.signature)?
                .normalize_provider_copy(&other)
                .is_err()
        );
        assert!(
            write(id, &different.signature)?
                .normalize_provider_copy(&location)
                .is_err()
        );
        Ok(())
    }
}
