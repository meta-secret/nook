//! Portable local keyring records for independently protected identities.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#[cfg(test)]
use crate::DeviceIdentityProtection;
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};

use std::collections::HashSet;

use ed25519_dalek::SigningKey;
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::{
    AgeArmoredCiphertext, AppId, AppKey, DeviceSigningPublicKey, DeviceSigningPublicKeyV1,
    IdentityId, MultiDeviceError, MultiDeviceResult, SigningSeedHex, WrappedDeviceIdentity,
    WrappedDeviceIdentityVersions,
};

mod storage;
mod transition;
pub use storage::StoredLocalIdentityKeyring;
pub use transition::{
    KeyringEntryRejection, KeyringRejection, RemovedLocalIdentityKey, WrappedAppKeyReplacement,
};

pub enum LocalIdentityProtection<'a> {
    Protected(&'a LocalIdentityKeyringEntryV2),
    Unprotected,
}

impl<'a> LocalIdentityProtection<'a> {
    pub fn require_protected(self) -> MultiDeviceResult<&'a LocalIdentityKeyringEntryV2> {
        match self {
            Self::Protected(entry) => Ok(entry),
            Self::Unprotected => Err(MultiDeviceError::InvalidDeviceIdentity(
                "Identity has no protected local keyring entry".to_owned(),
            )),
        }
    }
}

pub const LOCAL_IDENTITY_KEYRING_VERSION: ObjectVersion = LocalIdentityKeyring::VERSION;

/// The V1 envelope fixes the wrapped key's shape without a child version.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct LocalIdentityKeyringEntry {
    identity_id: IdentityId,
    app_id: AppId,
    wrapped_app_key: crate::WrappedDeviceIdentityV1,
    signing_seed_envelope: AgeArmoredCiphertext,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalIdentityKeyringEntryV2 {
    identity_id: IdentityId,
    app_id: AppId,
    wrapped_app_key: WrappedDeviceIdentityVersions,
    signing_seed_envelope: AgeArmoredCiphertext,
}

impl From<LocalIdentityKeyringEntry> for LocalIdentityKeyringEntryV2 {
    fn from(entry: LocalIdentityKeyringEntry) -> Self {
        Self {
            identity_id: entry.identity_id,
            app_id: entry.app_id,
            wrapped_app_key: WrappedDeviceIdentityVersions::V1(entry.wrapped_app_key),
            signing_seed_envelope: entry.signing_seed_envelope,
        }
    }
}

impl LocalIdentityKeyringEntryV2 {
    fn validate_protection(key: &WrappedDeviceIdentity) -> MultiDeviceResult<()> {
        key.validate_protection_metadata().map_err(|_| {
            MultiDeviceError::InvalidDeviceIdentity("invalid wrapped app key metadata".to_owned())
        })
    }

    #[must_use]
    fn curr(mut self) -> Self {
        self.wrapped_app_key = self.wrapped_app_key.curr().into();
        self
    }

    pub fn protected(
        identity_id: IdentityId,
        app_key: &AppKey,
        wrapped_app_key: WrappedDeviceIdentity,
        signing_seed: &str,
    ) -> MultiDeviceResult<Self> {
        Self::validate_protection(&wrapped_app_key)?;
        let signing_public_key = DeviceSigningPublicKey::derive_from_seed(signing_seed)?;
        let signing_seed_envelope = app_key.seal_utf8(signing_seed)?;
        let entry = Self {
            identity_id,
            app_id: app_key.app_id().clone(),
            wrapped_app_key: wrapped_app_key.into(),
            signing_seed_envelope,
        };
        if entry.signing_public_key(app_key)? != signing_public_key {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "protected signing seed verification failed".to_owned(),
            ));
        }
        Ok(entry)
    }

    #[must_use]
    pub fn identity_id(&self) -> &IdentityId {
        &self.identity_id
    }

    #[must_use]
    pub fn app_id(&self) -> &AppId {
        &self.app_id
    }

    #[must_use]
    pub fn wrapped_app_key(&self) -> &WrappedDeviceIdentity {
        match &self.wrapped_app_key {
            WrappedDeviceIdentityVersions::V1(value) => value,
        }
    }

    pub fn open_signing_seed(&self, app_key: &AppKey) -> MultiDeviceResult<SigningSeedHex> {
        self.require_matching_app_key(app_key)?;
        Ok(SigningSeedHex::try_from(
            app_key.open_utf8(&self.signing_seed_envelope)?,
        )?)
    }

    pub fn signing_public_key(
        &self,
        app_key: &AppKey,
    ) -> MultiDeviceResult<DeviceSigningPublicKey> {
        DeviceSigningPublicKey::derive_from_seed(self.open_signing_seed(app_key)?.as_str())
    }

    pub fn replace_wrapped_app_key(
        mut self,
        request: WrappedAppKeyReplacement<'_>,
    ) -> Result<Self, KeyringEntryRejection> {
        if self.app_id != *request.app_id {
            return Err(KeyringEntryRejection {
                entry: self,
                cause: MultiDeviceError::InvalidDeviceIdentity(
                    "cannot replace a wrapped app key owned by a different app id".to_owned(),
                ),
            });
        }
        if let Err(cause) = Self::validate_protection(&request.wrapped_app_key) {
            return Err(KeyringEntryRejection { entry: self, cause });
        }
        self.wrapped_app_key = request.wrapped_app_key.into();
        Ok(self)
    }

    fn require_matching_app_key(&self, app_key: &AppKey) -> MultiDeviceResult<()> {
        if self.app_id != *app_key.app_id() {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "local identity keyring app id does not match the unlocked app key".to_owned(),
            ));
        }
        Ok(())
    }
}

impl DeviceSigningPublicKeyV1 {
    fn derive_from_seed(signing_seed: &str) -> MultiDeviceResult<Self> {
        let seed = SigningSeedHex::parse(signing_seed)?;
        let bytes = hex::decode(seed.as_str()).map_err(|_| {
            MultiDeviceError::InvalidDeviceIdentity(
                "event signing seed is not hexadecimal".to_owned(),
            )
        })?;
        let seed_bytes: [u8; 32] = bytes.try_into().map_err(|_| {
            MultiDeviceError::InvalidDeviceIdentity(
                "event signing seed has the wrong length".to_owned(),
            )
        })?;
        Ok(Self::from_trusted(hex::encode(
            SigningKey::from_bytes(&seed_bytes)
                .verifying_key()
                .as_bytes(),
        )))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalIdentityKeyringV1 {
    version: ObjectVersion,
    entries: Vec<LocalIdentityKeyringEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalIdentityKeyringV2 {
    entries: Vec<LocalIdentityKeyringEntryV2>,
}

pub type LocalIdentityKeyring = Current<LocalIdentityKeyringVersions>;

impl Versioned for LocalIdentityKeyringV1 {
    type Family = LocalIdentityKeyringVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

impl Versioned for LocalIdentityKeyringV2 {
    type Family = LocalIdentityKeyringVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum LocalIdentityKeyringVersions {
    V1(LocalIdentityKeyringV1),
    V2(LocalIdentityKeyringV2),
}

impl From<LocalIdentityKeyringV1> for LocalIdentityKeyringV2 {
    fn from(keyring: LocalIdentityKeyringV1) -> Self {
        Self {
            entries: keyring.entries.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<LocalIdentityKeyringV2> for LocalIdentityKeyringVersions {
    fn from(keyring: LocalIdentityKeyringV2) -> Self {
        Self::V2(keyring)
    }
}

impl LocalIdentityKeyringVersions {
    fn into_v2(self) -> LocalIdentityKeyringV2 {
        match self {
            Self::V1(value) => value.upgrade(),
            Self::V2(value) => value,
        }
    }
}

impl VersionFamily for LocalIdentityKeyringVersions {
    type Current = LocalIdentityKeyringV2;
    const ID: ObjectId = ObjectId::LocalIdentityKeyring;

    fn advance(self) -> Self {
        Self::V2(self.into_v2())
    }

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let mut keyring = self.into_v2();
        keyring.entries = keyring
            .entries
            .into_iter()
            .map(LocalIdentityKeyringEntryV2::curr)
            .collect();
        keyring
    }
}

impl LocalIdentityKeyringV2 {
    pub const CHANGE_HISTORY: &'static str =
        include_str!("../../format-history/local-identity-keyring.json");

    /// Release metadata for the original Simple reader.
    pub const V1_SCHEMA_SEMVER: Version = Version::new(1, 0, 0);

    /// Release metadata for Simple's nested-key writer.
    pub const SCHEMA_SEMVER: Version = Version::new(2, 0, 0);

    #[must_use]
    pub const fn empty() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn from_entries(entries: Vec<LocalIdentityKeyringEntryV2>) -> MultiDeviceResult<Self> {
        let keyring = Self { entries };
        keyring.validate()?;
        Ok(keyring)
    }

    pub fn validate(&self) -> MultiDeviceResult<()> {
        let mut identity_ids = HashSet::with_capacity(self.entries.len());
        let mut app_ids = HashSet::with_capacity(self.entries.len());
        for entry in &self.entries {
            LocalIdentityKeyringEntryV2::validate_protection(entry.wrapped_app_key())?;
            if !identity_ids.insert(entry.identity_id()) {
                return Err(MultiDeviceError::DuplicateIdentity {
                    identity_id: entry.identity_id().to_string(),
                });
            }
            if !app_ids.insert(entry.app_id()) {
                return Err(MultiDeviceError::DuplicateAppKeyOwnership {
                    app_id: entry.app_id().to_string(),
                });
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn entries(&self) -> &[LocalIdentityKeyringEntryV2] {
        &self.entries
    }

    #[must_use]
    pub fn entry(&self, identity_id: &IdentityId) -> LocalIdentityProtection<'_> {
        match self
            .entries
            .iter()
            .find(|entry| entry.identity_id() == identity_id)
        {
            Some(entry) => LocalIdentityProtection::Protected(entry),
            None => LocalIdentityProtection::Unprotected,
        }
    }

    pub fn replace_wrapped_app_key(
        mut self,
        request: WrappedAppKeyReplacement<'_>,
    ) -> Result<Self, KeyringRejection> {
        if let Err(cause) =
            LocalIdentityKeyringEntryV2::validate_protection(&request.wrapped_app_key)
        {
            return Err(KeyringRejection {
                keyring: self,
                cause,
            });
        }
        match self
            .entries
            .iter()
            .position(|entry| entry.app_id() == request.app_id)
        {
            None => Err(KeyringRejection {
                keyring: self,
                cause: MultiDeviceError::InvalidDeviceIdentity(
                    "wrapped app key has no local keyring owner".to_owned(),
                ),
            }),
            Some(index) => {
                let Some(entry) = self.entries.get_mut(index) else {
                    return Err(KeyringRejection {
                        keyring: self,
                        cause: MultiDeviceError::InvalidDeviceIdentity(
                            "wrapped app key has no local keyring owner".to_owned(),
                        ),
                    });
                };
                entry.wrapped_app_key = request.wrapped_app_key.into();
                Ok(self)
            }
        }
    }

    pub fn insert(mut self, entry: LocalIdentityKeyringEntryV2) -> Result<Self, KeyringRejection> {
        match self.admit_insertion(&entry) {
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
            Ok(()) => {
                self.entries.push(entry);
                Ok(self)
            }
        }
    }

    fn admit_insertion(&self, entry: &LocalIdentityKeyringEntryV2) -> MultiDeviceResult<()> {
        LocalIdentityKeyringEntryV2::validate_protection(entry.wrapped_app_key())?;
        match self.entry(entry.identity_id()) {
            LocalIdentityProtection::Protected(_) => Err(MultiDeviceError::DuplicateIdentity {
                identity_id: entry.identity_id().to_string(),
            }),
            LocalIdentityProtection::Unprotected => {
                if self
                    .entries
                    .iter()
                    .any(|existing| existing.app_id() == entry.app_id())
                {
                    return Err(MultiDeviceError::DuplicateAppKeyOwnership {
                        app_id: entry.app_id().to_string(),
                    });
                }
                self.validate()
            }
        }
    }

    pub fn replace(mut self, entry: LocalIdentityKeyringEntryV2) -> Result<Self, KeyringRejection> {
        match self.admit_replacement(&entry) {
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
            Ok(index) => {
                let Some(existing) = self.entries.get_mut(index) else {
                    return Err(KeyringRejection {
                        keyring: self,
                        cause: MultiDeviceError::IdentityNotFound {
                            identity_id: entry.identity_id().to_string(),
                        },
                    });
                };
                *existing = entry;
                Ok(self)
            }
        }
    }

    fn admit_replacement(&self, entry: &LocalIdentityKeyringEntryV2) -> MultiDeviceResult<usize> {
        LocalIdentityKeyringEntryV2::validate_protection(entry.wrapped_app_key())?;
        self.validate()?;
        let index = self.entry_index(entry.identity_id())?;
        if self
            .entries
            .get(index)
            .ok_or_else(|| MultiDeviceError::IdentityNotFound {
                identity_id: entry.identity_id().to_string(),
            })?
            .app_id()
            != entry.app_id()
        {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "cannot replace a local identity keyring entry with a different app id".to_owned(),
            ));
        }
        Ok(index)
    }

    fn entry_index(&self, identity_id: &IdentityId) -> MultiDeviceResult<usize> {
        self.entries
            .iter()
            .position(|entry| entry.identity_id() == identity_id)
            .ok_or_else(|| MultiDeviceError::IdentityNotFound {
                identity_id: identity_id.to_string(),
            })
    }

    /// Rebind a protected entry to the replicated identity it was adopted into.
    pub fn rebind_identity(
        mut self,
        local_identity_id: &IdentityId,
        replicated_identity_id: &IdentityId,
    ) -> Result<Self, KeyringRejection> {
        let admitted = self.validate().and_then(|()| {
            if self
                .entries
                .iter()
                .any(|entry| entry.identity_id() == replicated_identity_id)
            {
                return Err(MultiDeviceError::ReplicatedIdentityAlreadyLocal {
                    identity_id: replicated_identity_id.to_string(),
                });
            }
            self.entry_index(local_identity_id)
        });
        match admitted {
            Ok(index) => match self.entries.get_mut(index) {
                Some(entry) => {
                    entry.identity_id = replicated_identity_id.clone();
                    Ok(self)
                }
                None => Err(KeyringRejection {
                    keyring: self,
                    cause: MultiDeviceError::IdentityNotFound {
                        identity_id: local_identity_id.to_string(),
                    },
                }),
            },
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
        }
    }

    pub fn remove(
        mut self,
        identity_id: &IdentityId,
    ) -> Result<RemovedLocalIdentityKey, KeyringRejection> {
        match self.entry_index(identity_id) {
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
            Ok(index) => {
                let entry = self.entries.remove(index);
                Ok(RemovedLocalIdentityKey {
                    keyring: self,
                    entry,
                })
            }
        }
    }
}

impl Default for LocalIdentityKeyringV2 {
    fn default() -> Self {
        Self::empty()
    }
}

#[cfg(test)]
mod tests {
    use crate::WrappedAppKeyReplacement;
    use std::cmp::Ordering;

    use super::*;
    use crate::ValidationError;

    struct ProtectedEntryFixture {
        entry: LocalIdentityKeyringEntryV2,
        app_key: AppKey,
        signing_public_key: DeviceSigningPublicKey,
    }

    impl ProtectedEntryFixture {
        fn new() -> anyhow::Result<Self> {
            let app_key = AppKey::generate()?;
            let identity_id = IdentityId::generate()?;
            let wrapped = DeviceIdentityProtection::new(&app_key.secret_string())
                .with_pin("correct horse battery staple")?;
            let seed = "11".repeat(32);
            let signing_public_key = DeviceSigningPublicKey::derive_from_seed(&seed)?;
            let entry =
                LocalIdentityKeyringEntryV2::protected(identity_id, &app_key, wrapped, &seed)?;
            Ok(Self {
                entry,
                app_key,
                signing_public_key,
            })
        }

        fn v1_keyring(&self) -> LocalIdentityKeyringV1 {
            LocalIdentityKeyringV1 {
                version: LocalIdentityKeyringV1::VERSION,
                entries: vec![LocalIdentityKeyringEntry {
                    identity_id: self.entry.identity_id.clone(),
                    app_id: self.entry.app_id.clone(),
                    wrapped_app_key: self.entry.wrapped_app_key().clone(),
                    signing_seed_envelope: self.entry.signing_seed_envelope.clone(),
                }],
            }
        }

        fn expect_both_rejected(original: LocalIdentityKeyringV1) -> serde_json::Result<()> {
            let v1 = serde_json::to_string(&original)?;
            let invalid = LocalIdentityKeyringV2::from(original);
            assert!(invalid.validate().is_err());
            let v2 = serde_json::to_string(&LocalIdentityKeyringVersions::V2(invalid))?;
            assert!(serde_json::from_str::<StoredLocalIdentityKeyring>(&v1).is_err());
            assert!(serde_json::from_str::<StoredLocalIdentityKeyring>(&v2).is_err());
            Ok(())
        }

        fn expect_invalid_identity<T>(
            result: MultiDeviceResult<T>,
            expected: &str,
        ) -> anyhow::Result<()> {
            match result {
                Err(MultiDeviceError::InvalidDeviceIdentity(message)) => {
                    assert_eq!(message, expected);
                    Ok(())
                }
                Err(error) => Err(error.into()),
                Ok(_) => anyhow::bail!("Invalid identity operation unexpectedly succeeded"),
            }
        }

        fn expect_invalid_seed<T>(result: MultiDeviceResult<T>) -> anyhow::Result<()> {
            match result {
                Err(MultiDeviceError::Validation(ValidationError::SigningSeedInvalid)) => Ok(()),
                Err(error) => Err(error.into()),
                Ok(_) => anyhow::bail!("Invalid signing seed unexpectedly succeeded"),
            }
        }
    }

    #[test]
    fn entries_need_a_valid_seed_and_their_own_app_key() -> anyhow::Result<()> {
        let ProtectedEntryFixture { entry, app_key, .. } = ProtectedEntryFixture::new()?;
        for seed in [
            String::new(),
            "11".repeat(31),
            "11".repeat(33),
            "zz".repeat(32),
        ] {
            ProtectedEntryFixture::expect_invalid_seed(LocalIdentityKeyringEntryV2::protected(
                entry.identity_id().clone(),
                &app_key,
                entry.wrapped_app_key().clone(),
                &seed,
            ))?;
        }
        ProtectedEntryFixture::expect_invalid_identity(
            entry.open_signing_seed(&AppKey::generate()?),
            "local identity keyring app id does not match the unlocked app key",
        )?;
        Ok(())
    }

    #[test]
    fn protected_entry_opens_only_with_its_app_key() -> anyhow::Result<()> {
        let ProtectedEntryFixture {
            entry,
            app_key,
            signing_public_key,
        } = ProtectedEntryFixture::new()?;

        assert_eq!(entry.signing_public_key(&app_key)?, signing_public_key);
        assert!(entry.open_signing_seed(&AppKey::generate()?).is_err());
        Ok(())
    }

    #[test]
    fn keyring_rejects_shared_app_keys_and_duplicate_identities() -> anyhow::Result<()> {
        let ProtectedEntryFixture {
            entry: first,
            app_key,
            ..
        } = ProtectedEntryFixture::new()?;
        let duplicate_identity = first.clone();
        assert!(
            LocalIdentityKeyring::from_entries(vec![first.clone(), duplicate_identity]).is_err()
        );

        let shared_app_key = LocalIdentityKeyringEntryV2::protected(
            IdentityId::generate()?,
            &app_key,
            first.wrapped_app_key().clone(),
            &"22".repeat(32),
        )?;
        assert!(LocalIdentityKeyring::from_entries(vec![first, shared_app_key]).is_err());
        Ok(())
    }

    #[test]
    fn keyring_roundtrip_preserves_only_wrapped_private_material() -> anyhow::Result<()> {
        let ProtectedEntryFixture {
            entry,
            app_key,
            signing_public_key,
        } = ProtectedEntryFixture::new()?;
        let keyring = LocalIdentityKeyring::from_entries(vec![entry])?;
        let encoded = serde_json::to_string(&LocalIdentityKeyringVersions::from(keyring))?;
        let decoded = LocalIdentityKeyring::from(
            serde_json::from_str::<StoredLocalIdentityKeyring>(&encoded)?,
        );

        assert!(!encoded.contains(app_key.secret_string().as_str()));
        assert_eq!(
            decoded
                .entries()
                .first()
                .ok_or_else(|| anyhow::anyhow!("decoded keyring must contain its entry"))?
                .signing_public_key(&app_key)?,
            signing_public_key
        );
        let rewritten = serde_json::to_string(&LocalIdentityKeyringVersions::from(decoded))?;
        assert_eq!(rewritten.cmp(&encoded), Ordering::Equal);
        Ok(())
    }

    #[test]
    fn v1_keyring_migrates_wrapped_keys_without_opening_or_resealing() -> anyhow::Result<()> {
        let fixture = ProtectedEntryFixture::new()?;
        let original = fixture.v1_keyring();
        let ProtectedEntryFixture {
            entry,
            app_key,
            signing_public_key,
        } = fixture;
        let encoded = serde_json::to_string(&original)?;
        let migrated = LocalIdentityKeyring::from(serde_json::from_str::<
            StoredLocalIdentityKeyring,
        >(&encoded)?);
        let current = migrated.entry(entry.identity_id()).require_protected()?;
        // A failure should report only the comparison result, never the protected records.
        let entry_comparison = serde_json::to_string(current)?.cmp(&serde_json::to_string(&entry)?);
        assert_eq!(entry_comparison, Ordering::Equal);
        assert_eq!(current.signing_public_key(&app_key)?, signing_public_key);
        let rewritten = serde_json::to_string(&LocalIdentityKeyringVersions::from(migrated))?;
        let wire: LocalIdentityKeyringVersions = serde_json::from_str(&rewritten)?;
        assert_eq!(wire.version(), LocalIdentityKeyringV2::VERSION);
        assert_eq!(wire.curr().entries.len(), 1);
        let reopened: StoredLocalIdentityKeyring = serde_json::from_str(&rewritten)?;
        let current = LocalIdentityKeyring::from(reopened);
        let roundtrip = serde_json::to_string(&LocalIdentityKeyringVersions::from(current))?;
        assert_eq!(roundtrip.cmp(&rewritten), Ordering::Equal);
        assert!(!rewritten.contains(app_key.secret_string().as_str()));
        assert!(!rewritten.contains(&"11".repeat(32)));
        Ok(())
    }

    #[test]
    fn both_keyring_versions_reject_duplicate_owners_and_wrong_protection_metadata()
    -> anyhow::Result<()> {
        let fixture = ProtectedEntryFixture::new()?;
        let mut duplicate = fixture.v1_keyring();
        duplicate.entries.extend(fixture.v1_keyring().entries);
        ProtectedEntryFixture::expect_both_rejected(duplicate.clone())?;
        let second = duplicate
            .entries
            .last_mut()
            .ok_or_else(|| anyhow::anyhow!("missing duplicate entry"))?;
        second.identity_id = IdentityId::generate()?;
        ProtectedEntryFixture::expect_both_rejected(duplicate)?;

        let mut mismatched = fixture.v1_keyring();
        let [entry] = mismatched.entries.as_mut_slice() else {
            anyhow::bail!("expected exactly one protected entry")
        };
        let WrappedDeviceIdentity::Pin(record) = &mut entry.wrapped_app_key else {
            anyhow::bail!("expected a PIN-protected key")
        };
        record.version = crate::DeviceKeyProtectionVersion::PASSKEY_DERIVED;
        let invalid = LocalIdentityKeyringV2::from(mismatched.clone());
        assert!(invalid.validate().is_err());
        let [entry] = invalid.entries() else {
            anyhow::bail!("expected one mismatched key")
        };
        assert!(LocalIdentityKeyring::empty().insert(entry.clone()).is_err());
        let valid = LocalIdentityKeyring::from_entries(vec![fixture.entry])?;
        assert!(valid.replace(entry.clone()).is_err());
        ProtectedEntryFixture::expect_both_rejected(mismatched)?;
        Ok(())
    }

    #[test]
    fn data_first_preserves_protected_bytes() -> anyhow::Result<()> {
        #[derive(Deserialize, Serialize)]
        struct DataFirst<T> {
            data: T,
            version: String,
        }

        #[derive(Deserialize, Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Entry {
            identity_id: IdentityId,
            app_id: AppId,
            wrapped_app_key: DataFirst<WrappedDeviceIdentity>,
            signing_seed_envelope: AgeArmoredCiphertext,
        }

        #[derive(Deserialize, Serialize)]
        struct Payload {
            entries: Vec<Entry>,
        }

        let fixture = ProtectedEntryFixture::new()?;
        let expected = serde_json::to_string(&LocalIdentityKeyringVersions::from(
            LocalIdentityKeyringV2::from(fixture.v1_keyring()),
        ))?;
        assert!(expected.contains(r#""wrappedAppKey":{"version":"V1","data":{"#));
        let reordered: DataFirst<Payload> = serde_json::from_str(&expected)?;
        let stored: StoredLocalIdentityKeyring =
            serde_json::from_str(&serde_json::to_string(&reordered)?)?;
        let decoded = LocalIdentityKeyring::from(stored);
        let entry = decoded.entry(fixture.entry.identity_id());
        let signing_key = entry
            .require_protected()?
            .signing_public_key(&fixture.app_key)?;
        assert_eq!(signing_key, fixture.signing_public_key);
        let rewritten = serde_json::to_string(&LocalIdentityKeyringVersions::from(decoded))?;
        assert_eq!(rewritten.cmp(&expected), Ordering::Equal);
        Ok(())
    }

    #[test]
    fn positional_entries_and_wrapped_records_are_never_keyring_objects() -> anyhow::Result<()> {
        use serde_json::Value;

        let fixture = ProtectedEntryFixture::new()?;
        let original = fixture.v1_keyring();
        let current = LocalIdentityKeyring::from_entries(vec![fixture.entry])?;
        for (mut wire, entry_path, payload_path) in [
            (
                serde_json::to_value(original)?,
                "/entries/0",
                "/entries/0/wrappedAppKey",
            ),
            (
                serde_json::to_value(LocalIdentityKeyringVersions::from(current))?,
                "/data/entries/0",
                "/data/entries/0/wrappedAppKey/data",
            ),
        ] {
            let mut positional = wire.clone();
            let entry = positional
                .pointer_mut(entry_path)
                .ok_or_else(|| anyhow::anyhow!("missing entry"))?;
            *entry = Value::Array(
                [
                    "identityId",
                    "appId",
                    "wrappedAppKey",
                    "signingSeedEnvelope",
                ]
                .into_iter()
                .filter_map(|name| entry.get(name).cloned())
                .collect(),
            );
            assert_eq!(entry.as_array().map(Vec::len), Some(4));
            assert!(StoredLocalIdentityKeyring::deserialize(&positional).is_err());

            let mut ordinal = wire.clone();
            *ordinal
                .pointer_mut(payload_path)
                .and_then(|record| record.get_mut("protection"))
                .ok_or_else(|| anyhow::anyhow!("missing protection tag"))? = 2.into();
            assert!(StoredLocalIdentityKeyring::deserialize(&ordinal).is_err());

            let record = wire
                .pointer_mut(payload_path)
                .ok_or_else(|| anyhow::anyhow!("missing key"))?;
            *record = Value::Array(
                [
                    "protection",
                    "version",
                    "kdf",
                    "iterations",
                    "salt",
                    "cipher",
                    "nonce",
                    "ciphertext",
                ]
                .into_iter()
                .filter_map(|name| record.get(name).cloned())
                .collect(),
            );
            assert_eq!(record.as_array().map(Vec::len), Some(8));
            assert!(StoredLocalIdentityKeyring::deserialize(&wire).is_err());
        }
        Ok(())
    }

    #[test]
    fn keyring_rejects_mismatched_and_malformed_nested_versions() -> anyhow::Result<()> {
        use serde_json::Value;

        let fixture = ProtectedEntryFixture::new()?;
        let payload = fixture.entry.wrapped_app_key();
        let tag = crate::WrappedDeviceIdentityV1::VERSION;
        let keyring = LocalIdentityKeyringV2::from(fixture.v1_keyring());
        let mut wire = serde_json::to_value(LocalIdentityKeyringVersions::from(keyring))?;
        let mut mismatched = wire.clone();
        *mismatched
            .get_mut("version")
            .ok_or_else(|| anyhow::anyhow!("missing parent version"))? =
            serde_json::to_value(LocalIdentityKeyringV1::VERSION)?;
        assert!(StoredLocalIdentityKeyring::deserialize(&mismatched).is_err());
        for invalid in [
            serde_json::to_value(payload)?,
            serde_json::json!({"version":0,"data":payload}),
            serde_json::json!({"version":1,"data":payload}),
            serde_json::json!({"version":"1","data":payload}),
            serde_json::json!({"version":"V2","data":payload}),
            serde_json::json!({"version":"V1","data":payload,"extra":0}),
            serde_json::json!({"version":"V1"}),
            serde_json::json!({"data":payload}),
            serde_json::json!([0, payload]),
            serde_json::json!([99, payload]),
            serde_json::json!(["1", payload]),
            serde_json::json!(["V1", payload]),
            serde_json::json!([tag, payload]),
            serde_json::json!([tag]),
            serde_json::json!([tag, Value::Null]),
            serde_json::json!([tag, payload, Value::Null]),
        ] {
            *wire
                .pointer_mut("/data/entries/0/wrappedAppKey")
                .ok_or_else(|| anyhow::anyhow!("missing protected key"))? = invalid;
            assert!(StoredLocalIdentityKeyring::deserialize(&wire).is_err());
        }
        Ok(())
    }

    #[test]
    fn entries_without_a_protected_signing_seed_are_rejected() -> anyhow::Result<()> {
        let ProtectedEntryFixture {
            entry,
            app_key,
            signing_public_key,
        } = ProtectedEntryFixture::new()?;
        let protected_wire = serde_json::to_value(&entry)?;
        let protected: LocalIdentityKeyringEntryV2 =
            serde_json::from_value(protected_wire.clone())?;
        assert_eq!(protected.signing_public_key(&app_key)?, signing_public_key);

        let mut omitted_wire = protected_wire;
        let serde_json::Value::Object(omitted_fields) = &mut omitted_wire else {
            anyhow::bail!("local identity keyring entry did not serialize as an object");
        };
        omitted_fields.remove("signingSeedEnvelope");
        assert!(serde_json::from_value::<LocalIdentityKeyringEntryV2>(omitted_wire).is_err());
        Ok(())
    }

    #[test]
    fn replacing_wrapped_app_key_preserves_protected_signing_seed() -> anyhow::Result<()> {
        let ProtectedEntryFixture {
            mut entry,
            app_key,
            signing_public_key,
        } = ProtectedEntryFixture::new()?;
        let replacement = DeviceIdentityProtection::new(&app_key.secret_string())
            .with_pin("replacement browser protection")?;

        entry = entry.replace_wrapped_app_key(WrappedAppKeyReplacement {
            app_id: app_key.app_id(),
            wrapped_app_key: replacement.clone(),
        })?;

        assert_eq!(entry.wrapped_app_key(), &replacement);
        assert_eq!(entry.signing_public_key(&app_key)?, signing_public_key);
        assert!(
            entry
                .replace_wrapped_app_key(WrappedAppKeyReplacement {
                    app_id: AppKey::generate()?.app_id(),
                    wrapped_app_key: replacement
                })
                .is_err()
        );
        Ok(())
    }
}

#[cfg(test)]
mod rebind_tests {
    use super::*;

    #[test]
    fn rebinding_moves_one_entry_and_refuses_an_existing_target() -> anyhow::Result<()> {
        let app = AppKey::generate()?;
        let local = IdentityId::generate()?;
        let replicated = IdentityId::generate()?;
        let wrapped = crate::DeviceIdentityProtection::new(&app.secret_string())
            .with_pin("correct horse battery staple")?;
        let entry =
            LocalIdentityKeyringEntryV2::protected(local.clone(), &app, wrapped, &"22".repeat(32))?;
        let keyring = LocalIdentityKeyring::empty().insert(entry)?;
        let rebound = keyring.rebind_identity(&local, &replicated)?;
        assert_eq!(rebound.entries().len(), 1);
        assert!(matches!(
            rebound.entry(&replicated),
            LocalIdentityProtection::Protected(_)
        ));
        assert!(matches!(
            rebound.entry(&local),
            LocalIdentityProtection::Unprotected
        ));
        assert!(rebound.rebind_identity(&replicated, &replicated).is_err());
        Ok(())
    }
}
