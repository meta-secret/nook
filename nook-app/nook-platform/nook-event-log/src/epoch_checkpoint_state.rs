//! The metadata state an epoch checkpoint carries into the new epoch.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_app_common::{
    Current, Initial, MigrationError, ObjectId, VersionFamily, Versioned, VersionedObject,
};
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

pub type EpochMetadataState = Current<EpochMetadataStateVersions>;

impl Versioned for EpochMetadataStateV1 {
    type Family = EpochMetadataStateVersions;
    const VERSION: u32 = 1;
}

pub enum EpochMetadataStateVersions {
    V1(EpochMetadataStateV1),
}

impl VersionFamily for EpochMetadataStateVersions {
    const ID: ObjectId = ObjectId::EpochMetadataState;
    type History = Initial<EpochMetadataStateV1>;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: integer version of the persisted payload"
        )
    )]
    fn version(&self) -> u32 {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(metadata) = self;
        match metadata {
            EpochMetadataStateV1::LegacyRetain => Ok(metadata),
            EpochMetadataStateV1::Replace(records) => records
                .into_iter()
                .map(StoredSecretRecord::curr)
                .collect::<Result<_, _>>()
                .map(EpochMetadataStateV1::Replace),
        }
    }
}

impl EpochMetadataStateV1 {
    pub(crate) fn is_legacy_retain(&self) -> bool {
        matches!(self, Self::LegacyRetain)
    }
}

impl From<Vec<StoredSecretRecord>> for EpochMetadataStateV1 {
    fn from(values: Vec<StoredSecretRecord>) -> Self {
        Self::Replace(values)
    }
}

impl EpochMetadataStateV1 {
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
