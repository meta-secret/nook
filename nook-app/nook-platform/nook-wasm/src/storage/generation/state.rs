//! An absent control row represents an empty generation. Stored rows use
//! the original, untagged string codec, including retained image seals.
use super::{GenerationStateV1, NookError, SimpleGeneration};
use nook_app_common::{
    Current, Initial, MigrationError, ObjectId, ObjectVersion, VersionFamily, VersionedObject,
};
use nook_core::Sha256Hex;

pub(crate) enum GenerationStateVersions {
    V1(GenerationStateV1),
}

impl VersionFamily for GenerationStateVersions {
    type History = Initial<GenerationStateV1>;
    const ID: ObjectId = ObjectId::BrowserGenerationState;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(state) = self;
        Ok(state)
    }
}

impl GenerationStateV1 {
    pub(super) fn decode(stored: &str) -> Result<Self, NookError> {
        let state = match stored {
            "active" => GenerationStateV1::Active,
            "retired" => GenerationStateV1::Retired,
            "staged" => GenerationStateV1::Staged,
            "retained" => GenerationStateV1::Retained(None),
            sealed => {
                let digest = sealed
                    .strip_prefix("retained:")
                    .ok_or_else(SimpleGeneration::failure)?;
                let seal = Sha256Hex::parse(digest).map_err(|_| SimpleGeneration::failure())?;
                GenerationStateV1::Retained(Some(seal))
            }
        };
        GenerationStateVersions::V1(state)
            .curr()
            .map_err(|_| SimpleGeneration::failure())
    }
}

#[cfg(test)]
mod tests {
    use super::super::GenerationState;

    #[test]
    fn only_known_control_rows_are_admitted() -> anyhow::Result<()> {
        for marker in ["staged", "active", "retained", "retired"] {
            assert_eq!(
                GenerationState::decode(marker)?.stored().as_deref(),
                Some(marker)
            );
        }
        for invalid in ["", "empty", "future", "retained:", "retained:malformed"] {
            assert!(GenerationState::decode(invalid).is_err());
        }
        Ok(())
    }
}
