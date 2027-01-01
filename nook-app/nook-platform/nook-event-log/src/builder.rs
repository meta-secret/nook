//! Construct signed vault events from session state.

#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use crate::canonical::EventId;
use crate::event::{
    VaultEvent, VaultEventBody, VaultEventSchemaVersion, VaultEventV2, VaultOperation,
};
use crate::signing::SigningIdentity;
use crate::store::LocalEventAddress;
use crate::{EventError, EventResult, EventStorageBytes};
use nook_auth2::{IsoTimestamp, StoreId};

/// The actor of a local append is the signing device. Imported envelopes
/// carry an independent actor and must pass signature and identity checks.
pub struct AppendEventInput<'a> {
    pub store_id: &'a StoreId,
    pub signing_identity: &'a SigningIdentity,
    pub parents: ObservedHeads,
    pub key_epoch: &'a EventId,
    pub created_at: &'a IsoTimestamp,
    pub operations: Vec<VaultOperation>,
}

impl AppendEventInput<'_> {
    pub fn build(self) -> EventResult<SignedVaultEvent> {
        let ObservedHeads(parents) = self.parents;
        let body = VaultEventBody {
            schema_version: VaultEventSchemaVersion::CURRENT,
            store_id: self.store_id.clone(),
            actor_id: self.signing_identity.actor_id()?,
            actor_signing_public_key: self.signing_identity.public_key(),
            parents,
            created_at: self.created_at.clone(),
            key_epoch: self.key_epoch.clone(),
            operations: self.operations,
        };
        let signature = self
            .signing_identity
            .sign_bytes(&body.to_canonical_bytes()?);
        Ok(SignedVaultEvent(VaultEvent { body, signature }))
    }
}

/// An immutable local signature over one normalized body. Encoding reads
/// exactly that body. Recovering an editable envelope consumes the proof.
pub struct SignedVaultEvent(VaultEvent);

impl SignedVaultEvent {
    pub fn id(&self) -> EventResult<EventId> {
        self.0.id()
    }
}

impl<'a> TryFrom<&'a SignedVaultEvent> for LocalEventAddress<'a> {
    type Error = EventError;

    fn try_from(SignedVaultEvent(event): &'a SignedVaultEvent) -> EventResult<Self> {
        Ok(Self {
            id: event.id()?,
            store: &event.body.store_id,
        })
    }
}

impl TryFrom<&SignedVaultEvent> for EventStorageBytes {
    type Error = EventError;

    fn try_from(SignedVaultEvent(event): &SignedVaultEvent) -> EventResult<Self> {
        VaultEvent::serialize_event_storage_yaml(event)
    }
}

impl From<SignedVaultEvent> for VaultEventV2 {
    fn from(SignedVaultEvent(event): SignedVaultEvent) -> Self {
        event
    }
}

/// Sorted, unique causal heads, normalized once before signing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedHeads(Vec<EventId>);

impl TryFrom<&[String]> for ObservedHeads {
    type Error = EventError;

    fn try_from(raw: &[String]) -> EventResult<Self> {
        raw.iter()
            .map(|id| EventId::parse(id))
            .collect::<EventResult<Vec<_>>>()
            .map(Self::from)
    }
}

impl From<Vec<EventId>> for ObservedHeads {
    fn from(mut ids: Vec<EventId>) -> Self {
        ids.sort_unstable();
        ids.dedup();
        Self(ids)
    }
}

impl ObservedHeads {
    /// A catalog hint must cover these heads exactly in canonical order.
    pub fn verify_publication(&self, published: &[EventId]) -> EventResult<()> {
        match self.0.as_slice() {
            [_, ..] if self.0 == published => Ok(()),
            _ => Err(EventError::IncompleteEventManifest),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_signed_event_roundtrip() -> anyhow::Result<()> {
        let (signing, _) = SigningIdentity::generate()?;
        let store_id = StoreId::parse("store_testtoken11")?;
        let epoch = EventId::parse("sha256u:zMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMw")?;
        let a = "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo";
        let b = "sha256u:u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7s";
        let observed = [b.to_owned(), a.to_owned(), a.to_owned()];
        let signed = AppendEventInput {
            store_id: &store_id,
            signing_identity: &signing,
            parents: ObservedHeads::try_from(observed.as_slice())?,
            key_epoch: &epoch,
            created_at: &IsoTimestamp::parse("2026-06-28T00:00:00Z")?,
            operations: vec![VaultOperation::VaultCleared],
        }
        .build()?;
        let bytes = EventStorageBytes::try_from(&signed)?;
        let event = VaultEvent::parse_event_storage_bytes(&bytes)?;
        assert_eq!(VaultEvent::serialize_event_storage_yaml(&event)?, bytes);
        assert_eq!(event.body.actor_id, signing.actor_id()?);
        assert_eq!(event.body.parents, [EventId::parse(a)?, EventId::parse(b)?]);
        assert_eq!(event.validate_envelope(&store_id)?, signed.id()?);
        Ok(())
    }

    #[test]
    fn observed_heads_rejects_invalid_parent_id() {
        assert!(matches!(
            ObservedHeads::try_from(["not-an-event-id".to_owned()].as_slice()),
            Err(EventError::EventIdMissingPrefix { .. })
        ));
    }
}
