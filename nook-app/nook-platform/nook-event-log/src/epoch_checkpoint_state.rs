//! The metadata state an epoch checkpoint carries into the new epoch.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionError, VersionFamily, Versioned, VersionedObject,
};
use nook_auth2::StoredSecretRecord;
use serde::{Deserialize, Serialize};

/// The complete replacement metadata for an epoch. An empty list clears the set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EpochMetadataStateV2(Vec<StoredSecretRecord>);

pub type EpochMetadataState = Current<EpochMetadataStateVersions>;

impl Versioned for EpochMetadataStateV2 {
    type Family = EpochMetadataStateVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

pub enum EpochMetadataStateVersions {
    V2(EpochMetadataStateV2),
}

impl VersionFamily for EpochMetadataStateVersions {
    const ID: ObjectId = ObjectId::EpochMetadataState;
    type Current = EpochMetadataStateV2;

    fn version(&self) -> Result<ObjectVersion, VersionError> {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(metadata) = self;
        EpochMetadataStateV2(
            metadata
                .0
                .into_iter()
                .map(StoredSecretRecord::curr)
                .collect(),
        )
    }
}

impl EpochMetadataStateV2 {
    #[must_use]
    pub fn records(&self) -> &[StoredSecretRecord] {
        &self.0
    }
}

impl From<Vec<StoredSecretRecord>> for EpochMetadataStateV2 {
    fn from(values: Vec<StoredSecretRecord>) -> Self {
        Self(values)
    }
}
