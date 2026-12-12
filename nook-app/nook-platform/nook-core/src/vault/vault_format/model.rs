use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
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
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type VaultStoreIdentity = Current<VaultStoreIdentityVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum VaultStoreIdentityVersions {
    V1(VaultStoreIdentityV1),
}

impl From<VaultStoreIdentityV1> for VaultStoreIdentityVersions {
    fn from(value: VaultStoreIdentityV1) -> Self {
        Self::V1(value)
    }
}

impl VersionFamily for VaultStoreIdentityVersions {
    type Current = VaultStoreIdentityV1;
    const ID: ObjectId = ObjectId::VaultStoreIdentity;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(value) = self;
        value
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
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type VaultName = Current<VaultNameVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum VaultNameVersions {
    V1(VaultNameV1),
}

impl From<VaultNameV1> for VaultNameVersions {
    fn from(value: VaultNameV1) -> Self {
        Self::V1(value)
    }
}

impl VersionFamily for VaultNameVersions {
    type Current = VaultNameV1;
    const ID: ObjectId = ObjectId::VaultName;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(value) = self;
        value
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
    use nook_app_common::Nested;

    use super::*;

    #[test]
    fn nested_names_accept_both_field_orders_and_rewrite_legacy_pairs() -> anyhow::Result<()> {
        let expected = Nested::new(VaultNameVersions::V1(VaultNameV1::Named("Team".to_owned())));
        let encoded = serde_yaml::to_string(&expected)?;
        assert_eq!(encoded, "version: V1\ndata: Team\n");
        for input in [encoded.as_str(), "{data: Team, version: V1}", "[1, Team]"] {
            let nested: Nested<VaultNameVersions> = serde_yaml::from_str(input)?;
            assert_eq!(nested, expected);
            assert_eq!(serde_yaml::to_string(&nested)?, encoded);
        }
        Ok(())
    }

    #[test]
    fn nested_names_reject_incomplete_ambiguous_and_unknown_tags() {
        for input in [
            "{version: V1}",
            "{data: Team}",
            "{data: Team, version: V2}",
            "{version: 1, data: Team}",
            "{version: V1, version: V1, data: Team}",
            "{version: V1, data: Team, other: 0}",
        ] {
            assert!(serde_yaml::from_str::<Nested<VaultNameVersions>>(input).is_err());
        }
    }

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
