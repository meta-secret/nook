//! The directory's physical key fixes the JSON schema. An in-band version
//! would change the released record, as would tagging the scalar signing keys.
use std::{fmt, mem};

use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, ser};

use super::{KeyringDirectoryV1, KeyringDirectoryVersions};
use crate::{DeviceSigningPublicKeyVersions, MultiDeviceResult};

impl Versioned for KeyringDirectoryV1 {
    type Family = KeyringDirectoryVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

impl VersionFamily for KeyringDirectoryVersions {
    type Current = KeyringDirectoryV1;
    const ID: ObjectId = ObjectId::KeyringDirectory;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(directory) => VersionedObject::version_of(directory),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(mut directory) = self;
        for record in &mut directory.keyrings {
            for member in &mut record.members {
                let key = mem::take(&mut member.signing_public_key);
                member.signing_public_key = DeviceSigningPublicKeyVersions::V1(key).curr();
            }
        }
        directory
    }
}

// Serde's derived struct reader also accepts positional arrays. Require
// named fields while keeping duplicate detection in the derived reader.
struct DirectoryObject;

impl<'de> Visitor<'de> for DirectoryObject {
    type Value = KeyringDirectoryV1;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a keyring directory object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        KeyringDirectoryV1::deserialize(MapAccessDeserializer::new(map))
    }
}

impl KeyringDirectoryV1 {
    pub const STORAGE_KEY: &'static str = "identity_directory_v1";

    fn validate_envelopes(&self) -> MultiDeviceResult<()> {
        for vault in self.keyrings.iter().flat_map(|record| &record.vault_deks) {
            for key in vault
                .secrets_envelopes
                .iter()
                .chain(&vault.members_envelopes)
            {
                if !crate::AgeArmoredCiphertext::is_recipient_envelope(key.envelope.as_str()) {
                    return Err(crate::MultiDeviceError::Validation(
                        crate::ValidationError::AgeArmoredInvalid,
                    ));
                }
            }
        }
        Ok(())
    }

    /// Only this concrete schema can be read from or written to this slot.
    pub fn decode(raw: &str) -> serde_json::Result<KeyringDirectoryVersions> {
        let mut decoder = serde_json::Deserializer::from_str(raw);
        let directory = decoder.deserialize_map(DirectoryObject)?;
        decoder.end()?;
        Ok(KeyringDirectoryVersions::V1(directory))
    }

    pub fn encode(&self) -> serde_json::Result<String> {
        self.validate_envelopes()
            .map_err(<serde_json::Error as ser::Error>::custom)?;
        serde_json::to_string(self)
    }
}

impl TryFrom<KeyringDirectoryVersions> for KeyringDirectoryV1 {
    type Error = crate::MultiDeviceError;

    fn try_from(versions: KeyringDirectoryVersions) -> MultiDeviceResult<Self> {
        let directory = versions.curr();
        directory.validate()?;
        directory.validate_envelopes()?;
        Ok(directory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::KeyringDirectory;

    #[test]
    fn directory_storage_requires_sealed_member_and_secret_keys() -> anyhow::Result<()> {
        use crate::{AppKey, KeyringCreation, KeyringVaultKeyOpening, MemberLabelState, StoreId};
        let app_key = AppKey::generate()?;
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &app_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        let mut directory = created
            .directory
            .open_or_generate_vault_dek(KeyringVaultKeyOpening {
                app_key: &app_key,
                store_id: StoreId::generate()?,
            })?
            .directory;
        let wire = directory.encode()?;
        assert!(wire.starts_with(r#"{"identities":[{"identity_id":"idn_"#));
        assert!(wire.contains(r#""selection":{"kind":"selected","identityId":"idn_"#));
        assert!(KeyringDirectory::decode(&wire.replace("identity_id", "keyring_id")).is_err());
        KeyringDirectory::try_from(KeyringDirectory::decode(&wire)?)?;
        let pending = r#""key_epoch":{"kind":"pending-checkpoint"},"#;
        assert!(wire.contains(pending));
        assert!(KeyringDirectory::decode(&wire.replace(pending, "")).is_err());
        assert!(KeyringDirectory::decode(&wire.replace("pending-checkpoint", "unknown")).is_err());
        let vault = directory
            .keyrings
            .iter_mut()
            .flat_map(|record| &mut record.vault_deks)
            .next()
            .ok_or_else(|| anyhow::anyhow!("missing vault"))?;
        let key = vault
            .members_envelopes
            .first_mut()
            .ok_or_else(|| anyhow::anyhow!("missing envelope"))?;
        key.envelope =
            crate::AgeArmoredCiphertext::from_trusted(format!("prefix{}", key.envelope.as_str()));
        assert!(directory.encode().is_err());
        assert!(
            KeyringDirectory::try_from(KeyringDirectory::decode(&serde_json::to_string(
                &directory
            )?)?)
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn directory_slot_requires_one_named_object() {
        for invalid in [
            r#"[[],{"kind":"empty"},[]]"#,
            r#"{"identities":[],"selection":{"kind":"empty"}} {}"#,
            r#"{"identities":[],"identities":[],"selection":{"kind":"empty"}}"#,
        ] {
            assert!(KeyringDirectoryV1::decode(invalid).is_err());
        }
    }

    #[test]
    fn directory_key_identifies_the_original_untagged_record() -> anyhow::Result<()> {
        assert_eq!(KeyringDirectoryV1::STORAGE_KEY, "identity_directory_v1");
        let directory = KeyringDirectory::empty();
        let stored = KeyringDirectoryV1::encode(&directory)?;
        assert_eq!(stored, r#"{"identities":[],"selection":{"kind":"empty"}}"#);
        let read = KeyringDirectoryV1::decode(&stored)?;
        assert_eq!(read.version(), KeyringDirectoryV1::VERSION);
        assert_eq!(KeyringDirectory::try_from(read)?, directory);
        assert!(
            KeyringDirectoryV1::decode(
                r#"{"version":2,"identities":[],"selection":{"kind":"empty"}}"#
            )
            .is_err()
        );
        Ok(())
    }
}
