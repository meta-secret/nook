//! An absent control row represents an empty generation. Stored rows use
//! string markers. A retained image always carries its seal.
use super::{GenerationStateV2, NookError, SimpleGeneration};
use nook_app_common::{Current, ObjectId, ObjectVersion, VersionFamily, VersionedObject};
use nook_core::Sha256Hex;

pub(crate) enum GenerationStateVersions {
    V2(GenerationStateV2),
}

impl VersionFamily for GenerationStateVersions {
    type Current = GenerationStateV2;
    const ID: ObjectId = ObjectId::BrowserGenerationState;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(state) = self;
        state
    }
}

#[derive(strum::EnumString, strum::IntoStaticStr)]
#[strum(serialize_all = "lowercase")]
enum Marker {
    Staged,
    Active,
    Retained,
    Retired,
}

impl TryFrom<&str> for GenerationStateV2 {
    type Error = NookError;

    fn try_from(stored: &str) -> Result<Self, Self::Error> {
        let (name, seal) = match stored.split_once(':') {
            Some((name, digest)) => (name, Some(digest)),
            None => (stored, None),
        };
        let marker = name
            .parse::<Marker>()
            .map_err(|_| SimpleGeneration::failure())?;
        let state = match (marker, seal) {
            (Marker::Staged, None) => Self::Staged,
            (Marker::Active, None) => Self::Active,
            (Marker::Retired, None) => Self::Retired,
            (Marker::Retained, Some(digest)) => {
                Self::Retained(Sha256Hex::parse(digest).map_err(|_| SimpleGeneration::failure())?)
            }
            (Marker::Staged | Marker::Active | Marker::Retired, Some(_))
            | (Marker::Retained, None) => return Err(SimpleGeneration::failure()),
        };
        Ok(GenerationStateVersions::V2(state).curr())
    }
}

impl TryFrom<&GenerationStateV2> for String {
    type Error = NookError;

    /// An empty generation has no control row and cannot be persisted as a marker.
    fn try_from(state: &GenerationStateV2) -> Result<Self, Self::Error> {
        let marker = match state {
            GenerationStateV2::Empty => return Err(SimpleGeneration::failure()),
            GenerationStateV2::Staged => Marker::Staged,
            GenerationStateV2::Active => Marker::Active,
            GenerationStateV2::Retained(seal) => {
                return Ok(format!("{}:{seal}", <&str>::from(Marker::Retained)));
            }
            GenerationStateV2::Retired => Marker::Retired,
        };
        Ok(<&str>::from(marker).to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::super::GenerationState;

    #[test]
    fn only_known_control_rows_are_admitted() -> anyhow::Result<()> {
        for marker in ["staged", "active", "retired"] {
            assert_eq!(
                String::try_from(&GenerationState::try_from(marker)?)?,
                marker
            );
        }
        let retained = format!("retained:{}", "A2".repeat(32));
        let state = GenerationState::try_from(retained.as_str())?;
        assert_eq!(String::try_from(&state)?, retained);
        assert!(String::try_from(&GenerationState::Empty).is_err());
        for invalid in [
            "",
            "empty",
            "future",
            "active:unexpected",
            "retained",
            "retained:",
            "retained:malformed",
        ] {
            assert!(GenerationState::try_from(invalid).is_err());
        }
        Ok(())
    }
}
