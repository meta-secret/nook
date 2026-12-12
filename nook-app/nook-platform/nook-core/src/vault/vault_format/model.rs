use nook_app_common::{MigrationError, ObjectId, ObjectVersion, VersionFamily, Versioned};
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
    const ID: ObjectId = ObjectId::VaultStoreIdentity;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

pub use self::VaultStoreIdentityV1 as VaultStoreIdentity;

pub enum VaultStoreIdentityVersions {
    V1(VaultStoreIdentityV1),
}

impl VersionFamily for VaultStoreIdentityVersions {
    type Current = VaultStoreIdentityV1;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(_) => VaultStoreIdentityV1::VERSION,
        }
    }

    fn into_payload(self) -> Result<Self::Current, MigrationError> {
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
    const ID: ObjectId = ObjectId::VaultName;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

pub use self::VaultNameV1 as VaultName;

pub enum VaultNameVersions {
    V1(VaultNameV1),
}

impl VersionFamily for VaultNameVersions {
    type Current = VaultNameV1;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(_) => VaultNameV1::VERSION,
        }
    }

    fn into_payload(self) -> Result<Self::Current, MigrationError> {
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

impl VaultStoreIdentity {
    pub(super) fn is_unassigned(&self) -> bool {
        matches!(self, Self::Unassigned)
    }
}
impl VaultName {
    pub(super) fn is_unnamed(&self) -> bool {
        matches!(self, Self::Unnamed)
    }
}
