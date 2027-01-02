//! An absent control row represents an empty generation. Stored rows use
//! string markers. A retained image always carries its seal.
use super::{
    CONTROL, GenerationStateV2, JsString, NookError, STATE, SimpleGeneration, Transaction,
    retirement::GenerationRetirement,
};
use crate::storage::StorageError;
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

#[derive(strum::EnumString)]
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
            .map_err(StorageError::GenerationMarker)?;
        let state = match (marker, seal) {
            (Marker::Staged, None) => Self::Staged,
            (Marker::Active, None) => Self::Active,
            (Marker::Retired, None) => Self::Retired,
            (Marker::Retained, Some(digest)) => {
                Self::Retained(Sha256Hex::parse(digest).map_err(StorageError::GenerationSeal)?)
            }
            (Marker::Staged | Marker::Active | Marker::Retired, Some(_))
            | (Marker::Retained, None) => return Err(SimpleGeneration::failure()),
        };
        Ok(GenerationStateVersions::V2(state).curr())
    }
}

pub(super) struct GenerationControlRow(String);

impl TryFrom<&GenerationStateV2> for GenerationControlRow {
    type Error = NookError;

    /// An empty generation has no control row and cannot be persisted as a marker.
    fn try_from(state: &GenerationStateV2) -> Result<Self, Self::Error> {
        let text = match state {
            GenerationStateV2::Empty => return Err(SimpleGeneration::failure()),
            GenerationStateV2::Staged => "staged",
            GenerationStateV2::Active => "active",
            GenerationStateV2::Retained(seal) => return Ok(Self(format!("retained:{seal}"))),
            GenerationStateV2::Retired => "retired",
        };
        Ok(Self(text.to_owned()))
    }
}

impl GenerationControlRow {
    pub(super) async fn write(self, transaction: &Transaction) -> Result<(), NookError> {
        let Self(marker) = self;
        transaction
            .store(CONTROL)
            .map_err(SimpleGeneration::database_error)?
            .put(
                &JsString::from(marker.as_str()),
                Some(&JsString::from(STATE)),
            )
            .await
            .map_err(SimpleGeneration::database_error)?;
        Ok(())
    }

    pub(super) async fn write_upgrade(self, control: &idb::ObjectStore) -> Result<(), NookError> {
        let Self(marker) = self;
        control
            .put(
                &JsString::from(marker.as_str()),
                Some(&JsString::from(STATE)),
            )
            .map_err(GenerationRetirement::error)?
            .await
            .map_err(GenerationRetirement::error)?;
        Ok(())
    }

    #[cfg(test)]
    fn assert_marker(&self, expected: &str) {
        let Self(marker) = self;
        assert_eq!(marker, expected);
    }
}

#[cfg(test)]
mod tests {
    use super::super::GenerationState;
    use super::GenerationControlRow;

    #[test]
    fn only_known_control_rows_are_admitted() -> anyhow::Result<()> {
        for marker in ["staged", "active", "retired"] {
            GenerationControlRow::try_from(&GenerationState::try_from(marker)?)?
                .assert_marker(marker);
        }
        let retained = format!("retained:{}", "A2".repeat(32));
        let state = GenerationState::try_from(retained.as_str())?;
        GenerationControlRow::try_from(&state)?.assert_marker(&retained);
        assert!(GenerationControlRow::try_from(&GenerationState::Empty).is_err());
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
