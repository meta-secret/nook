//! The metadata state an epoch checkpoint carries into the new epoch.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_app_common::{MigrationError, ObjectId, ObjectVersion, VersionFamily, Versioned};
use nook_auth2::StoredSecretRecord;
use serde::ser::Error as _;
use serde::{Deserialize, Serialize};

/// Checkpoint metadata replacement. Omitted legacy fields retain the previous
/// metadata, while an explicit empty array clears every metadata record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "Vec<StoredSecretRecord>")]
pub enum EpochMetadataStateV1 {
    #[default]
    LegacyRetain,
    Replace(Vec<StoredSecretRecord>),
}

pub use self::EpochMetadataStateV1 as EpochMetadataState;

impl Versioned for EpochMetadataStateV1 {
    const ID: ObjectId = ObjectId::EpochMetadataState;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

pub enum EpochMetadataStateVersions {
    V1(EpochMetadataStateV1),
}

impl VersionFamily for EpochMetadataStateVersions {
    type Current = EpochMetadataStateV1;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(_) => EpochMetadataStateV1::VERSION,
        }
    }

    fn into_payload(self) -> Result<Self::Current, MigrationError> {
        let Self::V1(metadata) = self;
        match metadata {
            EpochMetadataStateV1::LegacyRetain => Ok(metadata),
            EpochMetadataStateV1::Replace(records) => records
                .into_iter()
                .map(StoredSecretRecord::into_current)
                .collect::<Result<_, _>>()
                .map(EpochMetadataStateV1::Replace),
        }
    }
}

impl EpochMetadataState {
    pub(crate) fn is_legacy_retain(&self) -> bool {
        matches!(self, Self::LegacyRetain)
    }
}

impl From<Vec<StoredSecretRecord>> for EpochMetadataState {
    fn from(values: Vec<StoredSecretRecord>) -> Self {
        Self::Replace(values)
    }
}

impl EpochMetadataState {
    pub(crate) fn serialize_epoch_metadata_state<S>(
        state: &EpochMetadataState,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match state {
            EpochMetadataState::Replace(records) => records.serialize(serializer),
            EpochMetadataState::LegacyRetain => Err(S::Error::custom(
                "legacy checkpoint metadata state must be omitted",
            )),
        }
    }
}
