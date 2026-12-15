//! Explicit import of the numeric v1 store written by Nook 3.6.0. Its bare
//! passkey objects have the same authenticated fields as the V2 payload.
//! Keep this reader separate from ordinary current-generation deserialization.
use super::{
    AgeArmoredCiphertext, AppId, Deserialize, KeyringId, LocalKeyStoreEntryV2, LocalKeyStoreV2,
    MultiDeviceError, MultiDeviceResult, WrappedDeviceIdentity,
};
use crate::WrappedDeviceIdentityV2;
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use std::{cmp::Ordering, fmt, marker::PhantomData};

// A derived Serde struct also accepts positional arrays. The released store
// and every entry were JSON objects with named fields.
struct Named<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        decoder.deserialize_map(NamedFields(PhantomData))
    }
}

struct NamedFields<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for NamedFields<T> {
    type Value = Named<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object with named fields")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map)).map(Named)
    }
}

#[derive(Deserialize)]
#[serde(try_from = "u32")]
enum StoreRevision {
    V1,
}

impl TryFrom<u32> for StoreRevision {
    type Error = MultiDeviceError;

    fn try_from(version: u32) -> MultiDeviceResult<Self> {
        match version {
            1 => Ok(Self::V1),
            _ => Err(MultiDeviceError::InvalidDeviceIdentity(
                "unsupported local key store revision".to_owned(),
            )),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoreV1 {
    version: StoreRevision,
    entries: Vec<Named<EntryV1>>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EntryV1 {
    identity_id: KeyringId,
    app_id: AppId,
    wrapped_app_key: WrappedDeviceIdentityV2,
    signing_seed_envelope: AgeArmoredCiphertext,
}

impl TryFrom<EntryV1> for LocalKeyStoreEntryV2 {
    type Error = MultiDeviceError;

    fn try_from(entry: EntryV1) -> MultiDeviceResult<Self> {
        let keyring_id = KeyringId::parse(entry.identity_id.as_str())?;
        match keyring_id.cmp(&entry.identity_id) {
            Ordering::Equal => Ok(Self {
                keyring_id,
                app_id: entry.app_id,
                wrapped_app_key: WrappedDeviceIdentity::from(entry.wrapped_app_key).into(),
                signing_seed_envelope: entry.signing_seed_envelope,
            }),
            Ordering::Less | Ordering::Greater => Err(MultiDeviceError::Validation(
                crate::ValidationError::StoreIdInvalid,
            )),
        }
    }
}

impl LocalKeyStoreV2 {
    /// Preserve the sealed signing seed and authenticated passkey metadata.
    /// Authentication still requires the original passkey at unlock.
    pub fn migrate_v3_6_0(raw: &str) -> MultiDeviceResult<Self> {
        let Named(StoreV1 {
            version: StoreRevision::V1,
            entries,
        }) = serde_json::from_str(raw).map_err(|_| {
            MultiDeviceError::InvalidDeviceIdentity("invalid v1 local key store".to_owned())
        })?;
        Self::from_entries(
            entries
                .into_iter()
                .map(|Named(entry)| LocalKeyStoreEntryV2::try_from(entry))
                .collect::<MultiDeviceResult<_>>()?,
        )
    }
}

impl crate::WrappedDeviceIdentityV3 {
    /// Read a standalone 3.6.0 passkey record without accepting PIN protection.
    pub fn migrate_v3_6_0(raw: &str) -> MultiDeviceResult<Self> {
        let key: WrappedDeviceIdentityV2 = serde_json::from_str(raw).map_err(|_| {
            MultiDeviceError::InvalidDeviceIdentity("invalid passkey record".to_owned())
        })?;
        let key = Self::from(key);
        LocalKeyStoreEntryV2::validate_protection(&key)?;
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::device_key_protection::PasskeyWrappedLocalDeviceIdentity;
    use crate::{
        AppKey, DeviceCipher, DeviceIdentitySecret, DeviceKeyProtectionVersion,
        LocalKeyStoreVersions, PasskeyIdentityUnlock, PasskeyKdf, WebAuthnPrfOutput,
        WrappedDeviceMode,
    };
    use nook_app_common::VersionFamily;

    #[derive(serde::Serialize)]
    struct ReleasedStore {
        version: u32,
        entries: Vec<EntryV1>,
    }

    #[test]
    fn migrated_store_unlocks_released_wrapping_and_signing_seed() -> anyhow::Result<()> {
        // Independent AES-GCM vector using the 3.6.0 HKDF and length-prefixed AAD.
        let secret = DeviceIdentitySecret::parse(
            "AGE-SECRET-KEY-PQ-1XX76JRALNLXDMEW0CRK45QMCCH4X06SE84UN3VPM33W6HWDX0H3SK3ZQFR",
        )?;
        let app = AppKey::from_secret_str(&secret)?;
        let wrapped = WrappedDeviceIdentityV2::PasskeyWrappedLocal(PasskeyWrappedLocalDeviceIdentity {
            version: DeviceKeyProtectionVersion::PASSKEY_WRAPPED_LOCAL,
            device_mode: WrappedDeviceMode::AntiHacker,
            credential_id: "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcH".into(),
            user_handle: "CAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAg".into(),
            prf_input: "fBxlKmA8anj_uYxkw0vpFTGBdvjGqOWDxf5IoNqUNN8".into(),
            kdf: PasskeyKdf::HkdfSha256,
            hkdf_salt: "CwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCws".into(),
            cipher: DeviceCipher::Aes256Gcm,
            nonce: "DAwMDAwMDAwMDAwM".into(),
            ciphertext: "eE8YlytDtyDqH_onVVfP3q08RC0xwFvx9mytGzT7NVaP0zqhvn66VzI2D64pDxwNJnM2_wHckDLajaMjgBmqXt2X7L23W2g6jcVZmWEw08nOcANplsqdJN1RyLBx".into(),
        });
        let standalone = WrappedDeviceIdentity::migrate_v3_6_0(&serde_json::to_string(&wrapped)?)?;
        let seed = "11".repeat(32);
        let identity_id = KeyringId::test_fixture();
        let envelope = app.seal_utf8(&seed)?;
        let released = ReleasedStore {
            version: 1,
            entries: vec![EntryV1 {
                identity_id: identity_id.clone(),
                app_id: app.app_id().clone(),
                wrapped_app_key: wrapped,
                signing_seed_envelope: envelope.clone(),
            }],
        };
        let migrated = LocalKeyStoreV2::migrate_v3_6_0(&serde_json::to_string(&released)?)?;
        let encoded = serde_json::to_string(&LocalKeyStoreVersions::from(migrated))?;
        let store = serde_json::from_str::<LocalKeyStoreVersions>(&encoded)?.curr();
        let entry = store.entry(&identity_id).require_protected()?;
        assert_eq!(entry.wrapped_app_key(), standalone);
        assert_eq!(entry.signing_seed_envelope, envelope);
        let unlock = |output: &WebAuthnPrfOutput| {
            entry
                .wrapped_app_key()
                .unlock_passkey(&PasskeyIdentityUnlock {
                    stored_device_id: entry.app_id().as_str(),
                    prf_output: output,
                })
        };
        assert!(unlock(&WebAuthnPrfOutput::try_from(vec![9; 32])?).is_err());
        let unlocked = unlock(&WebAuthnPrfOutput::try_from(vec![10; 32])?)?;
        let key = AppKey::from_secret_str(&unlocked)?;
        let seed_matches = entry.open_signing_seed(&key)?.as_str() == seed;
        assert!(seed_matches);
        Ok(())
    }

    #[test]
    fn derived_passkey_reopens_the_original_app_key() -> anyhow::Result<()> {
        use crate::{
            PasskeyRecordMetadata, WebAuthnCredentialId, WebAuthnPrfInput, WebAuthnUserHandle,
        };

        let handle = WebAuthnUserHandle::try_from(vec![8; 32])?;
        let output = WebAuthnPrfOutput::try_from(vec![10; 32])?;
        let secret = handle.derive_identity(&output)?;
        let app = AppKey::from_secret_str(&secret)?;
        let original = WrappedDeviceIdentity::passkey_derived(&PasskeyRecordMetadata {
            credential_id: &WebAuthnCredentialId::try_from(vec![7; 48])?,
            user_handle: &handle,
            prf_input: &WebAuthnPrfInput::deterministic(),
        })?;
        let migrated = WrappedDeviceIdentity::migrate_v3_6_0(&serde_json::to_string(&original)?)?;
        assert_eq!(original, migrated);
        let opened = migrated.unlock_passkey(&PasskeyIdentityUnlock {
            stored_device_id: app.app_id().as_str(),
            prf_output: &output,
        })?;
        assert_eq!(opened, secret);
        Ok(())
    }

    #[test]
    fn rejects_unknown_revision_and_non_passkey_protection() {
        for raw in [
            "[1,[]]",
            r#"{"version":2,"entries":[]}"#,
            r#"{"version":1,"version":1,"entries":[]}"#,
            r#"{"version":1,"entries":[],"extra":true}"#,
        ] {
            assert!(LocalKeyStoreV2::migrate_v3_6_0(raw).is_err());
        }
        assert!(
            WrappedDeviceIdentity::migrate_v3_6_0(r#"{"version":2,"protection":"pin"}"#).is_err()
        );
    }
}
