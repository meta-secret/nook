use nook_app_common::{
    Current, Initial, MigrationError, ObjectId, VersionFamily, Versioned, VersionedObject,
};
use serde::{Deserialize, Serialize};

/// On-disk vault serialization format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultFormat {
    Yaml,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum VaultStoreIdentityV1 {
    #[default]
    Unassigned,
    Assigned(String),
}

impl Versioned for VaultStoreIdentityV1 {
    type Family = VaultStoreIdentityVersions;
    const VERSION: u32 = 1;
}

pub type VaultStoreIdentity = Current<VaultStoreIdentityVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum VaultStoreIdentityVersions {
    V1(VaultStoreIdentityV1),
}

impl From<VaultStoreIdentityV1> for VaultStoreIdentityVersions {
    fn from(value: VaultStoreIdentityV1) -> Self {
        Self::V1(value)
    }
}

impl VersionFamily for VaultStoreIdentityVersions {
    type History = Initial<VaultStoreIdentityV1>;
    const ID: ObjectId = ObjectId::VaultStoreIdentity;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: integer version of this persisted payload"
        )
    )]
    fn version(&self) -> u32 {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(value) = self;
        Ok(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultStoreIdentityRef<'a> {
    Unassigned,
    Assigned(&'a str),
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum VaultNameV1 {
    #[default]
    Unnamed,
    Named(String),
}

impl Versioned for VaultNameV1 {
    type Family = VaultNameVersions;
    const VERSION: u32 = 1;
}

pub type VaultName = Current<VaultNameVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum VaultNameVersions {
    V1(VaultNameV1),
}

impl From<VaultNameV1> for VaultNameVersions {
    fn from(value: VaultNameV1) -> Self {
        Self::V1(value)
    }
}

impl VersionFamily for VaultNameVersions {
    type History = Initial<VaultNameV1>;
    const ID: ObjectId = ObjectId::VaultName;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: integer version of this persisted payload"
        )
    )]
    fn version(&self) -> u32 {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(value) = self;
        Ok(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultNameRef<'a> {
    Unnamed,
    Named(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultVersionWrite {
    Initial,
    Version(crate::VaultVersion),
}

impl VaultFormat {
    #[must_use]
    pub fn from_path(path: &str) -> Self {
        let _ = path;
        Self::Yaml
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;

    #[test]
    fn format_from_path() {
        assert_eq!(
            VaultFormat::from_path("nook-events.yaml"),
            VaultFormat::Yaml
        );
        assert_eq!(
            VaultFormat::from_path("nook-events.backup"),
            VaultFormat::Yaml
        );
        assert_eq!(VaultFormat::from_path("nook-events.yml"), VaultFormat::Yaml);
        assert_eq!(
            VaultFormat::from_path("/data/user/nook-events.yaml"),
            VaultFormat::Yaml
        );
    }
}

impl VaultStoreIdentityV1 {
    pub(super) fn is_unassigned(&self) -> bool {
        matches!(self, Self::Unassigned)
    }
}
impl VaultNameV1 {
    pub(super) fn is_unnamed(&self) -> bool {
        matches!(self, Self::Unnamed)
    }
}
