#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! The V2 inventory carries only canonical one-event Automerge additions.
//! The independent placement claim remains V1.
use super::{
    Address, DigestKey, EventId, ManifestChange, ManifestHead, S3HeadMarker, S3HeadPayload,
    S3RequestFailure, S3Response, S3Segment, S3SegmentEntry, S3SegmentWrite,
};
use bytes::Bytes;
use nook_event_log::{ManifestAddition, ManifestPlacement, ManifestPublisher};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) enum ManifestVersion {
    V2,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pointer {
    pub version: ManifestVersion,
    pub placement: DigestKey,
    pub publisher: DigestKey,
    pub tip: DigestKey,
    pub head: ManifestHead,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Previous {
    First,
    Prior {
        digest: DigestKey,
        head: ManifestHead,
    },
}

impl Previous {
    pub(super) fn addition(
        &self,
        address: &Address,
        event: &EventId,
    ) -> Result<ManifestChange, S3RequestFailure> {
        let prior = match self {
            Self::First => None,
            Self::Prior { head, .. } => Some(head),
        };
        ManifestChange::build(ManifestAddition {
            placement: &ManifestPlacement::parse(&address.placement.0)
                .map_err(|_| S3RequestFailure::MalformedResponse)?,
            publisher: &ManifestPublisher::parse(&address.publisher.0)
                .map_err(|_| S3RequestFailure::MalformedResponse)?,
            prior,
            event,
        })
        .map_err(|_| S3RequestFailure::MalformedResponse)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SegmentWire {
    pub version: ManifestVersion,
    pub placement: DigestKey,
    pub publisher: DigestKey,
    pub event: EventId,
    pub previous: Previous,
    pub change: String,
}

impl S3Response {
    pub(super) fn check_pointer(self, marker: &S3HeadMarker) -> Result<Pointer, S3RequestFailure> {
        self.require_success()?;
        S3HeadPayload::Marker.check_chunk(&[], &self.body)?;
        let wire: Pointer =
            serde_json::from_slice(&self.body).map_err(|_| S3RequestFailure::MalformedResponse)?;
        if marker.is_missing()
            || wire.placement != marker.address.placement
            || wire.publisher != marker.address.publisher
            || Bytes::from(
                serde_json::to_vec(&wire).map_err(|_| S3RequestFailure::MalformedResponse)?,
            ) != self.body
        {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(wire)
    }

    pub(super) fn read_segment(
        self,
        segment: &S3Segment,
    ) -> Result<S3SegmentEntry, S3RequestFailure> {
        self.require_success()?;
        segment.decode_cached(&self.body)
    }

    pub(super) fn verify_segment(self, pending: &S3SegmentWrite) -> Result<(), S3RequestFailure> {
        self.require_success()?;
        (self.body == pending.body)
            .then_some(())
            .ok_or(S3RequestFailure::MalformedResponse)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        MAX_LIST_BYTES, MAX_MARKER_BYTES, S3HeadBody, S3HeadPayload, S3RequestFailure,
        S3SegmentSize,
    };
    use bytes::Bytes;

    #[test]
    fn response_budget_includes_prior_chunks_and_accepts_the_exact_limit() -> anyhow::Result<()> {
        let bound = u32::try_from(MAX_MARKER_BYTES)?;
        assert!(S3SegmentSize::from(0).check().is_err());
        S3SegmentSize::from(bound).check()?;
        assert!(S3SegmentSize::from(bound + 1).check().is_err());
        for (payload, limit) in [
            (S3HeadPayload::Listing, MAX_LIST_BYTES),
            (S3HeadPayload::Marker, MAX_MARKER_BYTES),
            (S3HeadPayload::Segment, MAX_MARKER_BYTES),
        ] {
            let chunk = Bytes::from_static(b"x");
            let full = S3HeadBody::from(payload)
                .with_chunk(&Bytes::from(vec![0; limit - 1]))?
                .with_chunk(&chunk)?;
            assert!(matches!(
                full.with_chunk(&chunk),
                Err(S3RequestFailure::MalformedResponse)
            ));
        }
        Ok(())
    }
}
