use nook_app_common::{
    Current, Initial, MigrationError, ObjectId, Revision, Revisioned, Version, VersionFamily,
    Versioned,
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
    type Revision = Revision<1, 0, 0>;
}

pub type VaultStoreIdentity = Current<VaultStoreIdentityVersions>;

pub enum VaultStoreIdentityVersions {
    V1(VaultStoreIdentityV1),
}

impl VersionFamily for VaultStoreIdentityVersions {
    type History = Initial<VaultStoreIdentityV1>;
    const ID: ObjectId = ObjectId::VaultStoreIdentity;

    fn version(&self) -> Version {
        match self {
            Self::V1(value) => value.revision(),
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
    type Revision = Revision<1, 0, 0>;
}

pub type VaultName = Current<VaultNameVersions>;

pub enum VaultNameVersions {
    V1(VaultNameV1),
}

impl VersionFamily for VaultNameVersions {
    type History = Initial<VaultNameV1>;
    const ID: ObjectId = ObjectId::VaultName;

    fn version(&self) -> Version {
        match self {
            Self::V1(value) => value.revision(),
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
