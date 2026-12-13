//! An absent control row represents an empty generation. Stored rows use
//! string markers. A retained image always carries its seal.
use super::{GenerationStateV2, NookError, SimpleGeneration};
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionError, VersionFamily, VersionedObject,
};
use nook_core::Sha256Hex;

pub(crate) enum GenerationStateVersions {
    V2(GenerationStateV2),
}

impl VersionFamily for GenerationStateVersions {
    type Current = GenerationStateV2;
    const ID: ObjectId = ObjectId::BrowserGenerationState;

    fn version(&self) -> Result<ObjectVersion, VersionError> {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(state) = self;
        state
    }
}

impl GenerationStateV2 {
    pub(super) fn decode(stored: &str) -> Result<Self, NookError> {
        let state = match stored.split_once(':') {
            Some(("retained", digest)) => {
                Self::Retained(Sha256Hex::parse(digest).map_err(|_| SimpleGeneration::failure())?)
            }
            Some(_) => return Err(SimpleGeneration::failure()),
            None => match stored.parse::<Self>() {
                Ok(state @ (Self::Staged | Self::Active | Self::Retired)) => state,
                _ => return Err(SimpleGeneration::failure()),
            },
        };
        Ok(GenerationStateVersions::V2(state).curr())
    }
}

#[cfg(test)]
mod tests {
    use super::super::GenerationState;

    #[test]
    fn only_known_control_rows_are_admitted() -> anyhow::Result<()> {
        for marker in ["staged", "active", "retired"] {
            assert_eq!(
                GenerationState::decode(marker)?.stored().as_deref(),
                Some(marker)
            );
        }
        for invalid in [
            "",
            "empty",
            "future",
            "active:unexpected",
            "retained",
            "retained:",
            "retained:malformed",
        ] {
            assert!(GenerationState::decode(invalid).is_err());
        }
        Ok(())
    }
}
