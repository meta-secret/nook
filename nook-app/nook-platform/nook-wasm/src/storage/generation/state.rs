//! An absent control row represents an empty generation. Stored rows use
//! the original, untagged string codec, including retained image seals.
use super::{GenerationState, GenerationStateV1, NookError, SimpleGeneration};
use nook_app_common::{MigrationError, ObjectVersion, VersionFamily, Versioned};
use nook_core::Sha256Hex;

pub(crate) enum GenerationStateVersions {
    V1(GenerationStateV1),
}

impl VersionFamily for GenerationStateVersions {
    type Current = GenerationStateV1;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(_) => GenerationStateV1::VERSION,
        }
    }

    fn into_payload(self) -> Result<Self::Current, MigrationError> {
        let Self::V1(state) = self;
        Ok(state)
    }
}

impl GenerationState {
    pub(super) fn decode(stored: &str) -> Result<Self, NookError> {
        let state = match stored {
            "active" => GenerationStateV1::Active,
            "retired" => GenerationStateV1::Retired,
            "staged" => GenerationStateV1::Staged,
            "retained" => GenerationStateV1::Retained(None),
            sealed => {
                let digest = sealed.strip_prefix("retained:").ok_or_else(SimpleGeneration::failure)?;
                let seal = Sha256Hex::parse(digest).map_err(|_| SimpleGeneration::failure())?;
                GenerationStateV1::Retained(Some(seal))
            }
        };
        GenerationStateVersions::V1(state)
            .into_current()
            .map_err(|_| SimpleGeneration::failure())
    }
}
