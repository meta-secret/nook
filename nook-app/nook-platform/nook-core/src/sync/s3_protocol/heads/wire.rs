#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! The V2 inventory carries only canonical one-event Automerge additions.
//! The independent placement claim remains V1.
use super::{Address, DigestKey, EventId, ManifestChange, ManifestHead, S3RequestFailure};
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
