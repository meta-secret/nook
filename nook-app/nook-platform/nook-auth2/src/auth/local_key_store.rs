//! Portable local key store records for independently protected keyrings.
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

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::{
    AgeArmoredCiphertext, AppId, AppKey, DeviceSigningPublicKey, KeyringId, MultiDeviceError,
    MultiDeviceResult, SigningSeedHex, WrappedDeviceIdentity, WrappedDeviceIdentityVersions,
};

mod migration;
mod transition;
pub use transition::{
    LocalKeyStoreEntryRejection, LocalKeyStoreRejection, RemovedLocalKey, WrappedAppKeyReplacement,
};

pub enum LocalKeyProtection<'a> {
    Protected(&'a LocalKeyStoreEntryV2),
    Unprotected,
}

impl<'a> LocalKeyProtection<'a> {
    pub fn require_protected(self) -> MultiDeviceResult<&'a LocalKeyStoreEntryV2> {
        match self {
            Self::Protected(entry) => Ok(entry),
            Self::Unprotected => Err(MultiDeviceError::InvalidDeviceIdentity(
                "Keyring has no protected local key store entry".to_owned(),
            )),
        }
    }
}

pub const LOCAL_KEY_STORE_VERSION: ObjectVersion = LocalKeyStore::VERSION;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalKeyStoreEntryV2 {
    #[serde(rename = "identityId")]
    keyring_id: KeyringId,
    app_id: AppId,
    wrapped_app_key: WrappedDeviceIdentityVersions,
    signing_seed_envelope: AgeArmoredCiphertext,
}

impl LocalKeyStoreEntryV2 {
    fn validate_protection(key: &WrappedDeviceIdentity) -> MultiDeviceResult<()> {
        key.validate_for_storage().map_err(|_| {
            MultiDeviceError::InvalidDeviceIdentity("invalid wrapped app key metadata".to_owned())
        })
    }

    fn validate_for_storage(&self) -> MultiDeviceResult<()> {
        Self::validate_protection(&self.wrapped_app_key())?;
        if !AgeArmoredCiphertext::is_recipient_envelope(self.signing_seed_envelope.as_str()) {
            return Err(MultiDeviceError::Validation(
                crate::ValidationError::AgeArmoredInvalid,
            ));
        }
        Ok(())
    }

    #[must_use]
    fn curr(mut self) -> Self {
        self.wrapped_app_key = self.wrapped_app_key.curr().into();
        self
    }

    #[must_use]
    pub fn keyring_id(&self) -> &KeyringId {
        &self.keyring_id
    }

    #[must_use]
    pub fn app_id(&self) -> &AppId {
        &self.app_id
    }

    #[must_use]
    pub fn wrapped_app_key(&self) -> WrappedDeviceIdentity {
        self.wrapped_app_key.clone().curr()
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
        Ok(DeviceSigningPublicKey::try_from(
            &self.open_signing_seed(app_key)?,
        )?)
    }

    pub fn replace_wrapped_app_key(
        mut self,
        request: WrappedAppKeyReplacement<'_>,
    ) -> Result<Self, LocalKeyStoreEntryRejection> {
        if self.app_id != *request.app_id {
            return Err(LocalKeyStoreEntryRejection {
                entry: self,
                cause: MultiDeviceError::InvalidDeviceIdentity(
                    "cannot replace a wrapped app key owned by a different app id".to_owned(),
                ),
            });
        }
        if let Err(cause) = Self::validate_protection(&request.wrapped_app_key) {
            return Err(LocalKeyStoreEntryRejection { entry: self, cause });
        }
        self.wrapped_app_key = request.wrapped_app_key.into();
        Ok(self)
    }

    fn require_matching_app_key(&self, app_key: &AppKey) -> MultiDeviceResult<()> {
        if self.app_id != *app_key.app_id() {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "local key store app id does not match the unlocked app key".to_owned(),
            ));
        }
        Ok(())
    }
}

/// A keyring's event signer, prior to local protection.
pub struct KeyringSigningSeed<'a> {
    pub app_id: &'a AppId,
    pub keyring_id: KeyringId,
    pub seed: &'a SigningSeedHex,
}

/// The wrapped metadata has passed the same checks as a persisted entry.
pub struct LocalKeyProtectionRequest<'a> {
    app_key: &'a AppKey,
    wrapped_app_key: WrappedDeviceIdentity,
}

impl AppKey {
    pub fn prepare_local_protection(
        &self,
        wrapped_app_key: WrappedDeviceIdentity,
    ) -> MultiDeviceResult<LocalKeyProtectionRequest<'_>> {
        LocalKeyStoreEntryV2::validate_protection(&wrapped_app_key)?;
        Ok(LocalKeyProtectionRequest {
            app_key: self,
            wrapped_app_key,
        })
    }
}

impl LocalKeyProtectionRequest<'_> {
    pub fn seal(self, signer: KeyringSigningSeed<'_>) -> MultiDeviceResult<LocalKeyStoreEntryV2> {
        if signer.app_id != self.app_key.app_id() {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "local key store app id does not match the unlocked app key".to_owned(),
            ));
        }
        let public_key = DeviceSigningPublicKey::try_from(signer.seed)?;
        let entry = LocalKeyStoreEntryV2 {
            keyring_id: signer.keyring_id,
            app_id: self.app_key.app_id().clone(),
            wrapped_app_key: self.wrapped_app_key.into(),
            signing_seed_envelope: signer.seed.seal_for(self.app_key)?,
        };
        if entry.signing_public_key(self.app_key)? != public_key {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "protected signing seed verification failed".to_owned(),
            ));
        }
        Ok(entry)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalKeyStoreV2 {
    entries: Vec<LocalKeyStoreEntryV2>,
}

pub type LocalKeyStore = Current<LocalKeyStoreVersions>;

impl Versioned for LocalKeyStoreV2 {
    type Family = LocalKeyStoreVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum LocalKeyStoreVersions {
    V2(LocalKeyStoreV2),
}

impl From<LocalKeyStoreV2> for LocalKeyStoreVersions {
    fn from(key_store: LocalKeyStoreV2) -> Self {
        Self::V2(key_store)
    }
}

impl VersionFamily for LocalKeyStoreVersions {
    type Current = LocalKeyStoreV2;
    const ID: ObjectId = ObjectId::LocalKeyStore;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(mut key_store) = self;
        key_store.entries = key_store
            .entries
            .into_iter()
            .map(LocalKeyStoreEntryV2::curr)
            .collect();
        key_store
    }
}

impl TryFrom<Vec<LocalKeyStoreEntryV2>> for LocalKeyStoreV2 {
    type Error = MultiDeviceError;

    fn try_from(entries: Vec<LocalKeyStoreEntryV2>) -> MultiDeviceResult<Self> {
        let key_store = Self { entries };
        key_store.validate()?;
        Ok(key_store)
    }
}

impl LocalKeyStoreV2 {
    pub const CHANGE_HISTORY: &'static str =
        include_str!("../../format-history/local-identity-keyring.json");

    /// Release metadata for Simple's nested-key writer.
    pub const SCHEMA_SEMVER: Version = Version::new(2, 0, 0);

    #[must_use]
    pub const fn empty() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn validate(&self) -> MultiDeviceResult<()> {
        let mut keyring_ids = HashSet::with_capacity(self.entries.len());
        let mut app_ids = HashSet::with_capacity(self.entries.len());
        for entry in &self.entries {
            entry.validate_for_storage()?;
            if !keyring_ids.insert(entry.keyring_id()) {
                return Err(MultiDeviceError::DuplicateKeyring {
                    keyring_id: entry.keyring_id().to_string(),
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
    pub fn entries(&self) -> &[LocalKeyStoreEntryV2] {
        &self.entries
    }

    #[must_use]
    pub fn entry(&self, keyring_id: &KeyringId) -> LocalKeyProtection<'_> {
        match self
            .entries
            .iter()
            .find(|entry| entry.keyring_id() == keyring_id)
        {
            Some(entry) => LocalKeyProtection::Protected(entry),
            None => LocalKeyProtection::Unprotected,
        }
    }

    pub fn replace_wrapped_app_key(
        mut self,
        request: WrappedAppKeyReplacement<'_>,
    ) -> Result<Self, LocalKeyStoreRejection> {
        if let Err(cause) = LocalKeyStoreEntryV2::validate_protection(&request.wrapped_app_key) {
            return Err(LocalKeyStoreRejection {
                key_store: self,
                cause,
            });
        }
        match self
            .entries
            .iter()
            .position(|entry| entry.app_id() == request.app_id)
        {
            None => Err(LocalKeyStoreRejection {
                key_store: self,
                cause: MultiDeviceError::InvalidDeviceIdentity(
                    "wrapped app key has no local key store owner".to_owned(),
                ),
            }),
            Some(index) => {
                let Some(entry) = self.entries.get_mut(index) else {
                    return Err(LocalKeyStoreRejection {
                        key_store: self,
                        cause: MultiDeviceError::InvalidDeviceIdentity(
                            "wrapped app key has no local key store owner".to_owned(),
                        ),
                    });
                };
                entry.wrapped_app_key = request.wrapped_app_key.into();
                Ok(self)
            }
        }
    }

    pub fn insert(mut self, entry: LocalKeyStoreEntryV2) -> Result<Self, LocalKeyStoreRejection> {
        match self.admit_insertion(&entry) {
            Err(cause) => Err(LocalKeyStoreRejection {
                key_store: self,
                cause,
            }),
            Ok(()) => {
                self.entries.push(entry);
                Ok(self)
            }
        }
    }

    fn admit_insertion(&self, entry: &LocalKeyStoreEntryV2) -> MultiDeviceResult<()> {
        entry.validate_for_storage()?;
        match self.entry(entry.keyring_id()) {
            LocalKeyProtection::Protected(_) => Err(MultiDeviceError::DuplicateKeyring {
                keyring_id: entry.keyring_id().to_string(),
            }),
            LocalKeyProtection::Unprotected => {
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

    pub fn replace(mut self, entry: LocalKeyStoreEntryV2) -> Result<Self, LocalKeyStoreRejection> {
        match self.admit_replacement(&entry) {
            Err(cause) => Err(LocalKeyStoreRejection {
                key_store: self,
                cause,
            }),
            Ok(index) => {
                let Some(existing) = self.entries.get_mut(index) else {
                    return Err(LocalKeyStoreRejection {
                        key_store: self,
                        cause: MultiDeviceError::KeyringNotFound {
                            keyring_id: entry.keyring_id().clone(),
                        },
                    });
                };
                *existing = entry;
                Ok(self)
            }
        }
    }

    fn admit_replacement(&self, entry: &LocalKeyStoreEntryV2) -> MultiDeviceResult<usize> {
        entry.validate_for_storage()?;
        self.validate()?;
        let index = self.entry_index(entry.keyring_id())?;
        let existing =
            self.entries
                .get(index)
                .ok_or_else(|| MultiDeviceError::KeyringNotFound {
                    keyring_id: entry.keyring_id().clone(),
                })?;
        if existing.app_id() != entry.app_id() {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "cannot replace a local key store entry with a different app id".to_owned(),
            ));
        }
        Ok(index)
    }

    fn entry_index(&self, keyring_id: &KeyringId) -> MultiDeviceResult<usize> {
        self.entries
            .iter()
            .position(|entry| entry.keyring_id() == keyring_id)
            .ok_or_else(|| MultiDeviceError::KeyringNotFound {
                keyring_id: keyring_id.clone(),
            })
    }

    /// Rebind a protected entry to the replicated keyring it was adopted into.
    pub fn rebind_keyring(
        mut self,
        local_keyring_id: &KeyringId,
        replicated_keyring_id: &KeyringId,
    ) -> Result<Self, LocalKeyStoreRejection> {
        let admitted = self.validate().and_then(|()| {
            if self
                .entries
                .iter()
                .any(|entry| entry.keyring_id() == replicated_keyring_id)
            {
                return Err(MultiDeviceError::ReplicatedKeyringAlreadyLocal {
                    keyring_id: replicated_keyring_id.clone(),
                });
            }
            self.entry_index(local_keyring_id)
        });
        match admitted {
            Ok(index) => match self.entries.get_mut(index) {
                Some(entry) => {
                    entry.keyring_id = replicated_keyring_id.clone();
                    Ok(self)
                }
                None => Err(LocalKeyStoreRejection {
                    key_store: self,
                    cause: MultiDeviceError::KeyringNotFound {
                        keyring_id: local_keyring_id.clone(),
                    },
                }),
            },
            Err(cause) => Err(LocalKeyStoreRejection {
                key_store: self,
                cause,
            }),
        }
    }

    pub fn remove(
        mut self,
        keyring_id: &KeyringId,
    ) -> Result<RemovedLocalKey, LocalKeyStoreRejection> {
        match self.entry_index(keyring_id) {
            Err(cause) => Err(LocalKeyStoreRejection {
                key_store: self,
                cause,
            }),
            Ok(index) => {
                let entry = self.entries.remove(index);
                Ok(RemovedLocalKey {
                    key_store: self,
                    entry,
                })
            }
        }
    }
}

impl Default for LocalKeyStoreV2 {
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
        entry: LocalKeyStoreEntryV2,
        app_key: AppKey,
        signing_public_key: DeviceSigningPublicKey,
    }

    impl ProtectedEntryFixture {
        fn wrap(app_key: &AppKey) -> anyhow::Result<WrappedDeviceIdentity> {
            Ok(
                DeviceIdentityProtection::from(&app_key.secret_string()).with_passkey(
                    &crate::PasskeyProtectionInput {
                        credential_id: &crate::WebAuthnCredentialId::try_from(vec![7; 48])?,
                        user_handle: &crate::WebAuthnUserHandle::try_from(vec![8; 32])?,
                        prf_input: &crate::WebAuthnPrfInput::deterministic(),
                        prf_output: &crate::WebAuthnPrfOutput::try_from(vec![10; 32])?,
                    },
                )?,
            )
        }

        fn new() -> anyhow::Result<Self> {
            let app_key = AppKey::generate();
            let keyring_id = KeyringId::generate()?;
            let wrapped = Self::wrap(&app_key)?;
            let seed = SigningSeedHex::try_from("11".repeat(32))?;
            let signing_public_key = DeviceSigningPublicKey::try_from(&seed)?;
            let entry = app_key
                .prepare_local_protection(wrapped)?
                .seal(KeyringSigningSeed {
                    app_id: app_key.app_id(),
                    keyring_id,
                    seed: &seed,
                })?;
            Ok(Self {
                entry,
                app_key,
                signing_public_key,
            })
        }

        fn expect_invalid_device_identity<T>(
            result: MultiDeviceResult<T>,
            expected: &str,
        ) -> anyhow::Result<()> {
            match result {
                Err(MultiDeviceError::InvalidDeviceIdentity(message)) => {
                    assert_eq!(message, expected);
                    Ok(())
                }
                Err(error) => Err(error.into()),
                Ok(_) => anyhow::bail!("Invalid device identity operation unexpectedly succeeded"),
            }
        }

        fn expect_invalid_seed<T>(result: MultiDeviceResult<T>) -> anyhow::Result<()> {
            match result {
                Err(MultiDeviceError::Validation(ValidationError::SigningSeedInvalid(_))) => Ok(()),
                Err(error) => Err(error.into()),
                Ok(_) => anyhow::bail!("Invalid signing seed unexpectedly succeeded"),
            }
        }
    }

    #[test]
    fn entries_reject_malformed_decrypted_signing_seeds() -> anyhow::Result<()> {
        let ProtectedEntryFixture {
            mut entry, app_key, ..
        } = ProtectedEntryFixture::new()?;
        for seed in [
            String::new(),
            "11".repeat(31),
            "11".repeat(33),
            "zz".repeat(32),
        ] {
            entry.signing_seed_envelope = app_key.seal_utf8(&seed)?;
            ProtectedEntryFixture::expect_invalid_seed(entry.open_signing_seed(&app_key))?;
        }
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
        ProtectedEntryFixture::expect_invalid_device_identity(
            entry.open_signing_seed(&AppKey::generate()),
            "local key store app id does not match the unlocked app key",
        )?;
        Ok(())
    }

    #[test]
    fn key_store_rejects_shared_app_keys_and_duplicate_keyrings() -> anyhow::Result<()> {
        let ProtectedEntryFixture {
            entry: first,
            app_key,
            ..
        } = ProtectedEntryFixture::new()?;
        let duplicate_keyring = first.clone();
        assert!(LocalKeyStore::try_from(vec![first.clone(), duplicate_keyring]).is_err());

        let shared_app_key = app_key
            .prepare_local_protection(first.wrapped_app_key())?
            .seal(KeyringSigningSeed {
                app_id: app_key.app_id(),
                keyring_id: KeyringId::generate()?,
                seed: &SigningSeedHex::try_from("22".repeat(32))?,
            })?;
        assert!(LocalKeyStore::try_from(vec![first, shared_app_key]).is_err());
        Ok(())
    }

    #[test]
    fn key_store_roundtrip_preserves_only_wrapped_private_material() -> anyhow::Result<()> {
        let ProtectedEntryFixture {
            entry,
            app_key,
            signing_public_key,
        } = ProtectedEntryFixture::new()?;
        let key_store = LocalKeyStore::try_from(vec![entry])?;
        let encoded = serde_json::to_string(&LocalKeyStoreVersions::from(key_store))?;
        assert!(encoded.contains(r#""identityId":"idn_"#));
        assert!(
            serde_json::from_str::<LocalKeyStoreVersions>(
                &encoded.replace("identityId", "keyringId")
            )
            .is_err()
        );
        let decoded = serde_json::from_str::<LocalKeyStoreVersions>(&encoded)?.curr();
        decoded.validate()?;

        assert!(!encoded.contains(app_key.secret_string().as_str()));
        assert!(!encoded.contains(&"11".repeat(32)));
        assert_eq!(
            decoded
                .entries()
                .first()
                .ok_or_else(|| anyhow::anyhow!("decoded local key store must contain its entry"))?
                .signing_public_key(&app_key)?,
            signing_public_key
        );
        let rewritten = serde_json::to_string(&LocalKeyStoreVersions::from(decoded))?;
        assert_eq!(rewritten.cmp(&encoded), Ordering::Equal);
        Ok(())
    }

    #[test]
    fn derived_identity_reopens_the_sealed_signer_only_with_the_matching_prf() -> anyhow::Result<()>
    {
        let output = crate::WebAuthnPrfOutput::try_from(vec![9; 32])?;
        let material = crate::PasskeyRecoveryRequest::deterministic().recover(
            &crate::PasskeyRecoveryInput {
                credential_id: &crate::WebAuthnCredentialId::try_from(vec![7; 48])?,
                user_handle: &crate::WebAuthnUserHandle::try_from(vec![8; 32])?,
                prf_output: &output,
            },
        )?;
        let crate::PasskeyMemberSigner::Derived(seed) = material.signer() else {
            anyhow::bail!("expected a derived signer")
        };
        let id = KeyringId::generate()?;
        let app_key = AppKey::try_from(material.identity_secret())?;
        let entry = app_key
            .prepare_local_protection(material.record().clone())?
            .seal(KeyringSigningSeed {
                app_id: app_key.app_id(),
                keyring_id: id.clone(),
                seed,
            })?;
        let wire = serde_json::to_string(&LocalKeyStoreVersions::from(
            LocalKeyStore::empty().insert(entry)?,
        ))?;
        assert!(!wire.contains(seed.as_str()));
        assert!(!wire.contains(material.identity_secret().as_str()));
        let key_store = serde_json::from_str::<LocalKeyStoreVersions>(&wire)?.curr();
        key_store.validate()?;
        let entry = key_store.entry(&id).require_protected()?;
        let key = entry.wrapped_app_key();
        assert!(
            key.unlock_passkey(&crate::PasskeyIdentityUnlock {
                stored_device_id: entry.app_id(),
                prf_output: &crate::WebAuthnPrfOutput::try_from(vec![10; 32])?,
            })
            .is_err()
        );
        let secret = key.unlock_passkey(&crate::PasskeyIdentityUnlock {
            stored_device_id: entry.app_id(),
            prf_output: &output,
        })?;
        let app_key = AppKey::try_from(&secret)?;
        assert_eq!(&entry.open_signing_seed(&app_key)?, seed);
        Ok(())
    }

    #[test]
    fn key_store_rejects_inconsistent_passkey_metadata() -> anyhow::Result<()> {
        let fixture = ProtectedEntryFixture::new()?;
        let mut entry = fixture.entry.clone();
        let WrappedDeviceIdentityVersions::V3(WrappedDeviceIdentity::PasskeyWrappedLocal(record)) =
            &mut entry.wrapped_app_key
        else {
            anyhow::bail!("expected a wrapped identity")
        };
        record.version = crate::DeviceKeyProtectionVersion::PASSKEY_DERIVED;
        let invalid = LocalKeyStoreVersions::from(LocalKeyStoreV2 {
            entries: vec![entry.clone()],
        });
        let encoded = serde_json::to_string(&invalid)?;
        let parsed: LocalKeyStoreVersions = serde_json::from_str(&encoded)?;
        assert!(parsed.curr().validate().is_err());
        assert!(LocalKeyStore::empty().insert(entry.clone()).is_err());
        let valid = LocalKeyStore::empty().insert(fixture.entry)?;
        assert!(valid.replace(entry).is_err());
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
            #[serde(rename = "identityId")]
            keyring_id: KeyringId,
            app_id: AppId,
            wrapped_app_key: DataFirst<WrappedDeviceIdentity>,
            signing_seed_envelope: AgeArmoredCiphertext,
        }

        #[derive(Deserialize, Serialize)]
        struct Payload {
            entries: Vec<Entry>,
        }

        let fixture = ProtectedEntryFixture::new()?;
        let expected = serde_json::to_string(&LocalKeyStoreVersions::from(
            LocalKeyStore::empty().insert(fixture.entry.clone())?,
        ))?;
        let current = r#""wrappedAppKey":{"version":"V3","data":{"#;
        assert!(expected.contains(current));
        let previous = expected.replace(current, r#""wrappedAppKey":{"version":"V2","data":{"#);
        let upgraded = serde_json::from_str::<LocalKeyStoreVersions>(&previous)?.curr();
        upgraded.validate()?;
        let upgraded_wire = serde_json::to_string(&LocalKeyStoreVersions::from(upgraded))?;
        assert_eq!(upgraded_wire.cmp(&expected), Ordering::Equal);
        let retired = expected.replace(current, r#""wrappedAppKey":{"version":"V1","data":{"#);
        assert!(serde_json::from_str::<LocalKeyStoreVersions>(&retired).is_err());
        let reordered: DataFirst<Payload> = serde_json::from_str(&expected)?;
        let family: LocalKeyStoreVersions =
            serde_json::from_str(&serde_json::to_string(&reordered)?)?;
        let decoded = family.curr();
        decoded.validate()?;
        let entry = decoded.entry(fixture.entry.keyring_id());
        let signing_key = entry
            .require_protected()?
            .signing_public_key(&fixture.app_key)?;
        assert_eq!(signing_key, fixture.signing_public_key);
        let rewritten = serde_json::to_string(&LocalKeyStoreVersions::from(decoded))?;
        assert_eq!(rewritten.cmp(&expected), Ordering::Equal);
        Ok(())
    }

    #[test]
    fn key_store_family_writes_only_the_current_tag() -> anyhow::Result<()> {
        let current = LocalKeyStore::empty();
        let encoded = serde_json::to_string(&LocalKeyStoreVersions::from(current))?;
        assert_eq!(encoded, r#"{"version":"V2","data":{"entries":[]}}"#);
        let reopened: LocalKeyStoreVersions = serde_json::from_str(&encoded)?;
        assert_eq!(reopened.curr(), LocalKeyStore::empty());
        Ok(())
    }

    #[test]
    fn key_store_family_rejects_unknown_versions_and_duplicate_fields() {
        for invalid in [
            r#"{"version":1,"entries":[]}"#,
            r#"{"version":"V1","data":{"version":1,"entries":[]}}"#,
            r#"{"version":"V3","data":{"entries":[]}}"#,
            r#"{"version":"V2","version":"V2","data":{"entries":[]}}"#,
            r#"{"data":{"entries":[]},"data":{"entries":[]},"version":"V2"}"#,
            r#"{"data":{"entries":[],"entries":[]},"version":"V2"}"#,
            r#"{"data":{"entries":[]},"version":"V2","extra":true}"#,
        ] {
            assert!(serde_json::from_str::<LocalKeyStoreVersions>(invalid).is_err());
        }
    }

    #[test]
    fn storage_rejects_a_plaintext_prefix_on_a_sealed_seed() -> anyhow::Result<()> {
        let mut entry = ProtectedEntryFixture::new()?.entry;
        entry.signing_seed_envelope = AgeArmoredCiphertext::from_trusted(format!(
            "unexpected-prefix{}",
            entry.signing_seed_envelope.as_str()
        ));
        assert!(matches!(
            LocalKeyStore::try_from(vec![entry]),
            Err(MultiDeviceError::Validation(
                ValidationError::AgeArmoredInvalid
            ))
        ));
        Ok(())
    }

    #[test]
    fn entries_without_a_protected_signing_seed_are_rejected() -> anyhow::Result<()> {
        let ProtectedEntryFixture {
            entry,
            app_key,
            signing_public_key,
        } = ProtectedEntryFixture::new()?;
        let protected_wire = serde_json::to_string(&entry)?;
        let protected: LocalKeyStoreEntryV2 = serde_json::from_str(&protected_wire)?;
        assert_eq!(protected.signing_public_key(&app_key)?, signing_public_key);

        let omitted_wire = format!(
            r#"{{"identityId":{},"appId":{},"wrappedAppKey":{}}}"#,
            serde_json::to_string(entry.keyring_id())?,
            serde_json::to_string(entry.app_id())?,
            serde_json::to_string(&entry.wrapped_app_key)?,
        );
        assert!(serde_json::from_str::<LocalKeyStoreEntryV2>(&omitted_wire).is_err());
        Ok(())
    }

    #[test]
    fn replacing_wrapped_app_key_preserves_protected_signing_seed() -> anyhow::Result<()> {
        let ProtectedEntryFixture {
            mut entry,
            app_key,
            signing_public_key,
        } = ProtectedEntryFixture::new()?;
        let replacement = ProtectedEntryFixture::wrap(&app_key)?;

        entry = entry.replace_wrapped_app_key(WrappedAppKeyReplacement {
            app_id: app_key.app_id(),
            wrapped_app_key: replacement.clone(),
        })?;

        assert_eq!(entry.wrapped_app_key(), replacement);
        assert_eq!(entry.signing_public_key(&app_key)?, signing_public_key);
        assert!(
            entry
                .replace_wrapped_app_key(WrappedAppKeyReplacement {
                    app_id: AppKey::generate().app_id(),
                    wrapped_app_key: replacement
                })
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn rebinding_moves_one_entry_and_refuses_an_existing_target() -> anyhow::Result<()> {
        let entry = ProtectedEntryFixture::new()?.entry;
        let local = entry.keyring_id().clone();
        let replicated = KeyringId::generate()?;
        let key_store = LocalKeyStore::try_from(vec![entry])?;
        let rebound = key_store.rebind_keyring(&local, &replicated)?;
        assert_eq!(rebound.entries().len(), 1);
        assert!(matches!(
            rebound.entry(&replicated),
            LocalKeyProtection::Protected(_)
        ));
        assert!(matches!(
            rebound.entry(&local),
            LocalKeyProtection::Unprotected
        ));
        assert!(rebound.rebind_keyring(&replicated, &replicated).is_err());
        Ok(())
    }
}
