//! The directory's physical key fixes the JSON schema. An in-band version
//! would change the released record, as would tagging the scalar signing keys.
use std::{fmt, mem};

use nook_app_common::{
    Current, Initial, MigrationError, ObjectId, VersionFamily, Versioned, VersionedObject,
};
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer};

use super::{IdentityDirectory, IdentityDirectoryV1, IdentityDirectoryVersions};
use crate::{DeviceSigningPublicKeyVersions, MultiDeviceResult};

impl Versioned for IdentityDirectoryV1 {
    type Family = IdentityDirectoryVersions;
    const VERSION: u32 = 1;
}

impl VersionFamily for IdentityDirectoryVersions {
    type History = Initial<IdentityDirectoryV1>;
    const ID: ObjectId = ObjectId::IdentityDirectory;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: integer version of this persisted payload"
        )
    )]
    fn version(&self) -> u32 {
        match self {
            Self::V1(directory) => VersionedObject::version_of(directory),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(mut directory) = self;
        for record in &mut directory.identities {
            for member in &mut record.members {
                let key = mem::take(&mut member.signing_public_key);
                member.signing_public_key = DeviceSigningPublicKeyVersions::V1(key).curr()?;
            }
        }
        Ok(directory)
    }
}

const _: () = IdentityDirectoryVersions::CHECK;

// Serde's derived struct reader also accepts positional arrays. Require
// named fields while keeping duplicate detection in the derived reader.
struct DirectoryObject;

impl<'de> Visitor<'de> for DirectoryObject {
    type Value = IdentityDirectoryV1;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an identity directory object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        IdentityDirectoryV1::deserialize(MapAccessDeserializer::new(map))
    }
}

impl IdentityDirectoryV1 {
    pub const STORAGE_KEY: &'static str = "identity_directory_v1";

    /// Only this concrete schema can be read from or written to this slot.
    pub fn decode(raw: &str) -> serde_json::Result<IdentityDirectoryVersions> {
        let mut decoder = serde_json::Deserializer::from_str(raw);
        let directory = decoder.deserialize_map(DirectoryObject)?;
        decoder.end()?;
        Ok(IdentityDirectoryVersions::V1(directory))
    }

    pub fn encode(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }
}

impl IdentityDirectoryVersions {
    pub fn into_validated(self) -> MultiDeviceResult<IdentityDirectory> {
        let directory = self.curr()?;
        directory.validate()?;
        Ok(directory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_slot_requires_one_named_object() {
        for invalid in [
            r#"[[],{"kind":"empty"},[]]"#,
            r#"{"identities":[],"selection":{"kind":"empty"}} {}"#,
            r#"{"identities":[],"identities":[],"selection":{"kind":"empty"}}"#,
        ] {
            assert!(IdentityDirectoryV1::decode(invalid).is_err());
        }
    }

    #[test]
    fn directory_key_identifies_the_original_untagged_record() -> anyhow::Result<()> {
        assert_eq!(IdentityDirectoryV1::STORAGE_KEY, "identity_directory_v1");
        let directory = IdentityDirectory::empty();
        let stored = IdentityDirectoryV1::encode(&directory)?;
        assert_eq!(stored, r#"{"identities":[],"selection":{"kind":"empty"}}"#);
        let read = IdentityDirectoryV1::decode(&stored)?;
        assert_eq!(read.version(), IdentityDirectoryV1::VERSION);
        assert_eq!(read.into_validated()?, directory);
        assert!(
            IdentityDirectoryV1::decode(
                r#"{"version":2,"identities":[],"selection":{"kind":"empty"}}"#
            )
            .is_err()
        );
        Ok(())
    }
}
