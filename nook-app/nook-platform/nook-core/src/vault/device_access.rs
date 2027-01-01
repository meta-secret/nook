#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Portable classification and safe identifiers for the Devices & access surface.
//!
//! Browser ceremony details are observations, never authorization policy. This
//! module keeps protection naming and safe passkey identifiers consistent for
//! every host without exposing credential bytes or private device material.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use nook_auth2::CredentialLabel;
use serde::{Deserialize, Serialize};
use std::{error, fmt};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::errors::ValidationError;
use crate::{AppId, IsoTimestamp, StoreId};

mod app_protection_association;
pub use app_protection_association::*;
mod actions;
mod credential_profile;
pub use credential_profile::*;
mod keyring_key_kind;
pub use keyring_key_kind::KeyringKeyKind;
mod keyring_app_inventory;
pub use keyring_app_inventory::{
    KeyringAppInventory, KeyringAppInventoryError, KeyringAppInventoryErrorKind,
    KeyringVaultAppInventoryRequest,
};
mod passkey_keeper;
mod passkey_observation;

pub use actions::*;
pub use passkey_keeper::PasskeyKeeperKind;
pub use passkey_observation::*;

pub const DEVICE_ACCESS_PROVIDER_LABEL_MAX_CHARS: usize = 80;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(try_from = "u32")]
pub struct DeviceAccessProfileVersion(ObjectVersion);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unsupported device access profile version")]
pub struct UnsupportedDeviceAccessProfileVersion;

impl TryFrom<u32> for DeviceAccessProfileVersion {
    type Error = UnsupportedDeviceAccessProfileVersion;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: validates the stored device access profile version"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match ObjectVersion::try_from(value) {
            Ok(DeviceAccessProfileV1::VERSION) => Ok(Self(DeviceAccessProfileV1::VERSION)),
            Ok(_) | Err(_) => Err(UnsupportedDeviceAccessProfileVersion),
        }
    }
}

impl DeviceAccessProfileVersion {
    #[must_use]
    pub fn is_current(self) -> bool {
        self == DEVICE_ACCESS_PROFILE_VERSION
    }

    #[must_use]
    pub fn is_future(self) -> bool {
        let Self(version) = self;
        version > DeviceAccessProfileVersions::CURRENT
    }
}

pub const DEVICE_ACCESS_PROFILE_VERSION: DeviceAccessProfileVersion =
    DeviceAccessProfileVersion(DeviceAccessProfile::VERSION);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAccessProviderLabelError {
    TooLong,
    ContainsControlCharacter,
}

impl fmt::Display for DeviceAccessProviderLabelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => formatter.write_str("passkey provider label is too long"),
            Self::ContainsControlCharacter => {
                formatter.write_str("passkey provider label contains a control character")
            }
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAccessProtectionKind {
    Missing,
    CompanionSession,
    PasskeyStandard,
    PasskeyAntiHacker,
    DevicePassphrase,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAccessCredentialKind {
    Unavailable,
    CompanionSession,
    Passkey,
    DevicePassphrase,
}

impl From<DeviceAccessProtectionKind> for DeviceAccessCredentialKind {
    fn from(protection: DeviceAccessProtectionKind) -> Self {
        match protection {
            DeviceAccessProtectionKind::Missing => Self::Unavailable,
            DeviceAccessProtectionKind::CompanionSession => Self::CompanionSession,
            DeviceAccessProtectionKind::DevicePassphrase => Self::DevicePassphrase,
            DeviceAccessProtectionKind::PasskeyStandard
            | DeviceAccessProtectionKind::PasskeyAntiHacker => Self::Passkey,
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAccessKeyringState {
    Missing,
    Locked,
    Unlocked,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeyAccessProfile {
    pub credential_fingerprint: CredentialLabel,
    pub nook_name: String,
    pub provider_label: String,
    pub created_at: PasskeyCreatedAtEvidence,
    pub last_used_at: PasskeyLastUsedAtEvidence,
    pub observation: PasskeyBrowserObservation,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(try_from = "VerifiedVaultAccessWire")]
#[serde(rename_all = "camelCase")]
pub struct VerifiedVaultAccess {
    pub device_id: AppId,
    pub store_id: StoreId,
    pub verified_at: IsoTimestamp,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VerifiedVaultAccessWire {
    device_id: String,
    store_id: String,
    verified_at: IsoTimestamp,
}
impl TryFrom<VerifiedVaultAccessWire> for VerifiedVaultAccess {
    type Error = ValidationError;
    fn try_from(wire: VerifiedVaultAccessWire) -> Result<Self, Self::Error> {
        Ok(Self {
            device_id: AppId::parse(&wire.device_id)?,
            store_id: StoreId::parse(&wire.store_id)?,
            verified_at: wire.verified_at,
        })
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceAccessProfileV1 {
    pub version: DeviceAccessProfileVersion,
    #[serde(
        default,
        rename = "passkey",
        skip_serializing_if = "DeviceCredentialProfile::is_unrecorded"
    )]
    pub credential: DeviceCredentialProfile,
    pub verified_vaults: Vec<VerifiedVaultAccess>,
}

impl Versioned for DeviceAccessProfileV1 {
    type Family = DeviceAccessProfileVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type DeviceAccessProfile = Current<DeviceAccessProfileVersions>;

pub enum DeviceAccessProfileVersions {
    V1(DeviceAccessProfileV1),
}

impl VersionFamily for DeviceAccessProfileVersions {
    type Current = DeviceAccessProfileV1;
    const ID: ObjectId = ObjectId::DeviceAccessProfile;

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

#[derive(Debug, PartialEq, Eq)]
pub enum DeviceAccessProfileDecodeResult {
    Current(Box<DeviceAccessProfile>),
    Invalid,
    FutureVersion,
}

#[derive(Deserialize)]
struct DeviceAccessProfileVersionEnvelope {
    // Preserve unknown markers long enough to distinguish future profiles from corrupt ones.
    version: ObjectVersion,
}

impl Default for DeviceAccessProfileV1 {
    fn default() -> Self {
        Self {
            version: DeviceAccessProfileVersion(Self::VERSION),
            credential: DeviceCredentialProfile::Unrecorded,
            verified_vaults: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAccessProfileTransitionError {
    CredentialChanged,
}

impl fmt::Display for DeviceAccessProfileTransitionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CredentialChanged => {
                formatter.write_str("passkey changed before its metadata was saved")
            }
        }
    }
}

impl error::Error for DeviceAccessProfileTransitionError {}

#[derive(Debug, PartialEq, Eq)]
pub struct DeviceAccessProfileRejection {
    pub profile: DeviceAccessProfile,
    pub cause: DeviceAccessProfileTransitionError,
}
impl fmt::Display for DeviceAccessProfileRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(formatter)
    }
}
impl error::Error for DeviceAccessProfileRejection {}

/// The target credential is either already recorded and matched, or was
/// initialized for the requested fingerprint. Edits cannot retarget a passkey.
struct EditablePasskey {
    version: DeviceAccessProfileVersion,
    passkey: PasskeyAccessProfile,
    verified_vaults: Vec<VerifiedVaultAccess>,
}

enum PasskeyEdit {
    Name(String),
    ProviderLabel(String),
}

impl EditablePasskey {
    fn apply(mut self, edit: PasskeyEdit) -> DeviceAccessProfile {
        match edit {
            PasskeyEdit::Name(name) => self.passkey.nook_name = name,
            PasskeyEdit::ProviderLabel(label) => self.passkey.provider_label = label,
        }
        DeviceAccessProfile {
            version: self.version,
            credential: DeviceCredentialProfile::Passkey(self.passkey),
            verified_vaults: self.verified_vaults,
        }
    }
}

impl DeviceAccessProfileV1 {
    #[cfg_attr(
        target_pointer_width = "64",
        expect(
            clippy::result_large_err,
            reason = "rejection returns the original profile unchanged"
        )
    )]
    fn bind_passkey(
        self,
        fingerprint: &CredentialLabel,
    ) -> Result<EditablePasskey, DeviceAccessProfileRejection> {
        let passkey = match self.credential {
            DeviceCredentialProfile::Unrecorded => PasskeyAccessProfile {
                credential_fingerprint: fingerprint.clone(),
                ..PasskeyAccessProfile::default()
            },
            DeviceCredentialProfile::Passkey(passkey)
                if &passkey.credential_fingerprint == fingerprint =>
            {
                passkey
            }
            DeviceCredentialProfile::Passkey(_) => {
                return Err(DeviceAccessProfileRejection {
                    profile: self,
                    cause: DeviceAccessProfileTransitionError::CredentialChanged,
                });
            }
        };
        Ok(EditablePasskey {
            version: self.version,
            passkey,
            verified_vaults: self.verified_vaults,
        })
    }

    #[allow(clippy::result_large_err)]
    pub fn set_passkey_name(
        self,
        credential_fingerprint: &CredentialLabel,
        name: String,
    ) -> Result<Self, DeviceAccessProfileRejection> {
        self.bind_passkey(credential_fingerprint)
            .map(|passkey| passkey.apply(PasskeyEdit::Name(name)))
    }

    #[allow(clippy::result_large_err)]
    pub fn set_passkey_provider_label(
        self,
        credential_fingerprint: &CredentialLabel,
        provider_label: String,
    ) -> Result<Self, DeviceAccessProfileRejection> {
        self.bind_passkey(credential_fingerprint)
            .map(|passkey| passkey.apply(PasskeyEdit::ProviderLabel(provider_label)))
    }

    #[must_use]
    pub fn record_passkey_created(
        mut self,
        credential_fingerprint: &CredentialLabel,
        nook_name: &str,
        observation: PasskeyBrowserObservation,
        now: IsoTimestamp,
        ceremony: PasskeyCreationCeremony,
    ) -> Self {
        self.credential = DeviceCredentialProfile::Passkey(PasskeyAccessProfile {
            credential_fingerprint: credential_fingerprint.clone(),
            nook_name: nook_name.trim().to_owned(),
            provider_label: String::new(),
            created_at: PasskeyCreatedAtEvidence::Known {
                timestamp: now.clone(),
            },
            last_used_at: match ceremony {
                PasskeyCreationCeremony::RegistrationOnly => {
                    PasskeyLastUsedAtEvidence::NotYetObserved
                }
                PasskeyCreationCeremony::RegistrationAndAssertion => {
                    PasskeyLastUsedAtEvidence::Known { timestamp: now }
                }
            },
            observation,
        });
        self
    }

    #[must_use]
    pub fn record_passkey_used(
        mut self,
        credential_fingerprint: &CredentialLabel,
        observation: PasskeyBrowserObservation,
        now: IsoTimestamp,
    ) -> Self {
        if let DeviceCredentialProfile::Passkey(mut passkey) = self.credential
            && &passkey.credential_fingerprint == credential_fingerprint
        {
            passkey.last_used_at = PasskeyLastUsedAtEvidence::Known { timestamp: now };
            passkey.observation = passkey.observation.merge_usage(observation);
            self.credential = DeviceCredentialProfile::Passkey(passkey);
            return self;
        }
        self.credential = DeviceCredentialProfile::Passkey(PasskeyAccessProfile {
            credential_fingerprint: credential_fingerprint.clone(),
            last_used_at: PasskeyLastUsedAtEvidence::Known { timestamp: now },
            observation,
            ..PasskeyAccessProfile::default()
        });
        self
    }

    #[must_use]
    pub fn record_verified_vault_access(
        mut self,
        device_id: &AppId,
        store_id: &StoreId,
        now: IsoTimestamp,
    ) -> Self {
        self.verified_vaults
            .retain(|entry| &entry.device_id != device_id || &entry.store_id != store_id);
        self.verified_vaults.push(VerifiedVaultAccess {
            device_id: device_id.clone(),
            store_id: store_id.clone(),
            verified_at: now,
        });
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AppKey, DeviceIdentityProtection, DeviceKeyProtectionSetup, Keyring, KeyringDirectory,
        KeyringSelection, MemberLabelState, PasskeyDeviceProtectionMode, PasskeyProtectionInput,
        PasskeyRecordMetadata, StoreId, WrappedDeviceIdentity,
    };

    #[test]
    fn selected_vault_links_only_the_keyring_that_owns_its_dek() -> anyhow::Result<()> {
        let personal_key = AppKey::generate()?;
        let work_key = AppKey::generate()?;
        let personal_store = StoreId::generate()?;
        let work_store = StoreId::generate()?;
        let mut personal =
            Keyring::create_with_app_key("Personal", &personal_key, MemberLabelState::Unnamed)?;
        let mut work = Keyring::create_with_app_key("Work", &work_key, MemberLabelState::Unnamed)?;
        let opened_keyring = personal.generate_vault_dek(personal_store.clone())?;
        personal = opened_keyring.keyring;
        let opened_keyring = work.generate_vault_dek(work_store)?;
        work = opened_keyring.keyring;
        let selected_work = work.keyring_id.clone();
        let directory = KeyringDirectory::from_records(
            vec![work, personal],
            KeyringSelection::Selected(selected_work),
        )?;

        let linked = KeyringVaultLinks::from(KeyringVaultLinksRequest {
            directory: &directory,
            store_id: &personal_store,
        })
        .collect();

        assert_eq!(linked.len(), 1);
        assert_eq!(
            linked.first().map(|vault| vault.label.as_str()),
            Some("Personal")
        );
        Ok(())
    }

    #[test]
    fn selected_vault_links_are_empty_when_no_keyring_owns_the_dek() -> anyhow::Result<()> {
        let personal_key = AppKey::generate()?;
        let personal_store = StoreId::generate()?;
        let unknown_store = StoreId::generate()?;
        let mut personal =
            Keyring::create_with_app_key("Personal", &personal_key, MemberLabelState::Unnamed)?;
        let opened_keyring = personal.generate_vault_dek(personal_store)?;
        personal = opened_keyring.keyring;
        let directory = KeyringDirectory::from_records(vec![personal], KeyringSelection::Empty)?;

        assert!(
            KeyringVaultLinks::from(KeyringVaultLinksRequest {
                directory: &directory,
                store_id: &unknown_store,
            })
            .collect()
            .is_empty()
        );
        Ok(())
    }

    #[test]
    fn selected_vault_does_not_grant_a_member_after_its_envelopes_are_revoked() -> anyhow::Result<()>
    {
        let app_key = AppKey::generate()?;
        let store_id = StoreId::generate()?;
        let mut keyring =
            Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        let opened_keyring = keyring.generate_vault_dek(store_id.clone())?;
        keyring = opened_keyring.keyring;
        assert_eq!(
            KeyringVaultAppGrant {
                keyring: &keyring,
                store_id: &store_id,
                app_id: app_key.app_id(),
            }
            .classify(),
            KeyringVaultAppGrantKind::Granted
        );
        let vault = keyring
            .vault_deks
            .iter_mut()
            .find(|vault| vault.store_id == store_id)
            .ok_or_else(|| anyhow::anyhow!("selected vault DEK is missing"))?;
        vault
            .secrets_envelopes
            .retain(|envelope| envelope.app_id != *app_key.app_id());
        vault
            .members_envelopes
            .retain(|envelope| envelope.app_id != *app_key.app_id());

        assert!(keyring.has_app_id(app_key.app_id()));
        assert!(keyring.owns_vault(&store_id));
        assert_eq!(
            KeyringVaultAppGrant {
                keyring: &keyring,
                store_id: &store_id,
                app_id: app_key.app_id(),
            }
            .classify(),
            KeyringVaultAppGrantKind::NotGranted
        );
        Ok(())
    }

    #[test]
    fn classifies_every_persisted_protection_shape() -> anyhow::Result<()> {
        let setup = DeviceKeyProtectionSetup::generate()?;
        let standard_credential = crate::WebAuthnCredentialId::try_from(vec![7; 32])?;
        let standard = WrappedDeviceIdentity::from(PasskeyRecordMetadata {
            credential_id: &standard_credential,
            user_handle: setup.user_handle(),
            prf_input: setup.prf_input(),
        });
        let identity = AppKey::generate()?;
        let wrapped_credential = crate::WebAuthnCredentialId::try_from(vec![8; 32])?;
        let wrapped_output = crate::WebAuthnPrfOutput::try_from(vec![9; 32])?;
        let anti_hacker = DeviceIdentityProtection::from(&identity.secret_string()).with_passkey(
            &PasskeyProtectionInput {
                credential_id: &wrapped_credential,
                user_handle: setup.user_handle(),
                prf_input: setup.prf_input(),
                prf_output: &wrapped_output,
            },
        )?;
        assert_eq!(
            Option::<PasskeyDeviceProtectionMode>::from(&anti_hacker),
            Some(PasskeyDeviceProtectionMode::AntiHacker)
        );

        assert_eq!(
            DeviceAccessProtectionKind::Missing,
            DeviceAccessProtectionKind::Missing
        );
        assert_eq!(
            DeviceAccessProtectionKind::from(&standard),
            DeviceAccessProtectionKind::PasskeyStandard
        );
        assert_eq!(
            DeviceAccessProtectionKind::from(&anti_hacker),
            DeviceAccessProtectionKind::PasskeyAntiHacker
        );
        Ok(())
    }

    #[test]
    fn safe_identifiers_are_stable_and_do_not_embed_source_bytes() -> anyhow::Result<()> {
        use nook_auth2::{
            CredentialFingerprint, UserHandleFingerprint, WebAuthnCredentialId, WebAuthnUserHandle,
        };

        let credential = WebAuthnCredentialId::try_from(b"credential bytes".to_vec())?;
        let handle = WebAuthnUserHandle::try_from(b"user handle".to_vec())?;
        let label = CredentialLabel::from(CredentialFingerprint::from(&credential));
        assert_eq!(
            serde_json::to_string(&label)?,
            r#""passkey_5a39daf437736afd""#
        );
        assert_eq!(
            label,
            CredentialLabel::from(CredentialFingerprint::from(b"credential bytes".as_slice()))
        );
        let user = UserHandleFingerprint::from(&handle);
        assert_eq!(serde_json::to_string(&user)?, r#""user_2a381069f27cda55""#);
        Ok(())
    }

    #[test]
    fn passkey_transports_use_stable_typed_serialization() -> anyhow::Result<()> {
        let transports = [PasskeyTransport::Hybrid, PasskeyTransport::Internal];
        let serialized = serde_json::to_string(&transports)?;
        assert_eq!(serialized, r#"["hybrid","internal"]"#);
        assert_eq!(
            serde_json::from_str::<Vec<PasskeyTransport>>(&serialized)?,
            transports
        );
        Ok(())
    }

    #[test]
    fn device_access_profile_version_is_typed_and_validated_during_decode() -> anyhow::Result<()> {
        let profile = DeviceAccessProfile::default();
        assert_eq!(
            DeviceAccessProfileVersion::try_from(u32::MAX),
            Err(UnsupportedDeviceAccessProfileVersion)
        );
        let serialized = serde_json::to_string(&profile)?;
        let decoded: DeviceAccessProfile = serde_json::from_str(&serialized)?;

        assert_eq!(serialized, r#"{"version":1,"verifiedVaults":[]}"#);
        assert!(
            serde_json::from_str::<DeviceAccessProfileV1>(r#"{"version":2,"verifiedVaults":[]}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<DeviceAccessProfileV1>(r#"{"version":1}"#).is_err());
        assert!(decoded.version.is_current());
        assert_eq!(
            DeviceAccessProfile::decode(&serialized),
            DeviceAccessProfileDecodeResult::Current(Box::new(profile))
        );
        assert_eq!(
            DeviceAccessProfile::decode(r#"{"version":0,"verifiedVaults":[]}"#),
            DeviceAccessProfileDecodeResult::Invalid
        );
        assert_eq!(
            DeviceAccessProfile::decode(r#"{"version":999,"verifiedVaults":[]}"#),
            DeviceAccessProfileDecodeResult::FutureVersion
        );
        assert_eq!(
            DeviceAccessProfile::decode("not-json"),
            DeviceAccessProfileDecodeResult::Invalid
        );
        assert_eq!(
            DeviceAccessProfile::decode(
                r#"{"version":1,"verifiedVaults":[{"storeId":"store-one","verifiedAt":"2026-01-01T00:00:00.000Z"}]}"#,
            ),
            DeviceAccessProfileDecodeResult::Invalid
        );
        assert_eq!(
            DeviceAccessProfile::decode(
                r#"{"version":1,"verifiedVaults":[{"deviceId":"","storeId":"store-one","verifiedAt":"2026-01-01T00:00:00.000Z"}]}"#,
            ),
            DeviceAccessProfileDecodeResult::Invalid
        );
        assert!(matches!(
            DeviceAccessProfile::decode(
                r#"{"version":1,"verifiedVaults":[{"deviceId":"0123456789abcdef","storeId":"store_testtoken11","verifiedAt":"2026-01-01T00:00:00.000Z"}]}"#,
            ),
            DeviceAccessProfileDecodeResult::Current(_)
        ));
        assert_eq!(
            DeviceAccessProfile::decode(
                r#"{"version":1,"verifiedVaults":[{"deviceId":"0123456789abcdef","storeId":"store-one","verifiedAt":"2026-01-01T00:00:00.000Z"}]}"#,
            ),
            DeviceAccessProfileDecodeResult::Invalid
        );
        assert_eq!(
            DeviceAccessProfile::decode(
                r#"{"version":1,"passkey":{"providerLabel":"stale provider"},"verifiedVaults":[]}"#,
            ),
            DeviceAccessProfileDecodeResult::Invalid
        );
        Ok(())
    }

    #[test]
    fn missing_passkey_metadata_rejects_each_ownership_form() {
        let mut profile = DeviceAccessProfile::default();
        assert!(matches!(
            <&PasskeyAccessProfile>::try_from(&profile),
            Err(PasskeyMetadataUnrecorded)
        ));
        assert!(matches!(
            <&mut PasskeyAccessProfile>::try_from(&mut profile),
            Err(PasskeyMetadataUnrecorded)
        ));
        assert!(matches!(
            PasskeyAccessProfile::try_from(profile),
            Err(PasskeyMetadataUnrecorded)
        ));
    }

    #[test]
    fn changing_borrowed_passkey_metadata_updates_the_owned_profile() -> anyhow::Result<()> {
        let mut profile = DeviceAccessProfile::default().set_passkey_name(
            &CredentialLabel::from("passkey:first"),
            "MacBook passkey".to_owned(),
        )?;
        <&mut PasskeyAccessProfile>::try_from(&mut profile)?.provider_label =
            "Bitwarden".to_owned();
        assert_eq!(
            <&PasskeyAccessProfile>::try_from(&profile)?.provider_label,
            "Bitwarden"
        );
        let passkey = PasskeyAccessProfile::try_from(profile)?;
        assert_eq!(passkey.provider_label, "Bitwarden");
        assert_eq!(
            passkey.credential_fingerprint,
            CredentialLabel::from("passkey:first")
        );
        Ok(())
    }

    #[test]
    fn passkey_name_transition_creates_metadata_for_an_empty_profile() -> anyhow::Result<()> {
        let mut profile = DeviceAccessProfile::default();

        profile = profile.set_passkey_name(
            &CredentialLabel::from("passkey:first"),
            "MacBook passkey".to_owned(),
        )?;

        let passkey = <&PasskeyAccessProfile>::try_from(&profile)?;
        assert_eq!(
            passkey.credential_fingerprint,
            CredentialLabel::from("passkey:first")
        );
        assert_eq!(passkey.nook_name, "MacBook passkey");
        Ok(())
    }

    #[test]
    fn passkey_name_transition_preserves_matching_credential_evidence() -> anyhow::Result<()> {
        let mut profile = DeviceAccessProfile::default();
        profile = profile.record_passkey_created(
            &CredentialLabel::from("passkey:first"),
            "Old name",
            observation(),
            timestamp("2026-01-01T00:00:00.000Z"),
            PasskeyCreationCeremony::RegistrationAndAssertion,
        );
        profile = profile.set_passkey_provider_label(
            &CredentialLabel::from("passkey:first"),
            "Proton Pass".to_owned(),
        )?;
        let evidence = <&PasskeyAccessProfile>::try_from(&profile)?.clone();

        profile = profile.set_passkey_name(
            &CredentialLabel::from("passkey:first"),
            "New name".to_owned(),
        )?;

        let renamed = <&PasskeyAccessProfile>::try_from(&profile)?;
        assert_eq!(renamed.nook_name, "New name");
        assert_eq!(renamed.provider_label, evidence.provider_label);
        assert_eq!(renamed.created_at, evidence.created_at);
        assert_eq!(renamed.last_used_at, evidence.last_used_at);
        assert_eq!(renamed.observation, evidence.observation);
        Ok(())
    }

    #[test]
    fn metadata_edits_reject_a_changed_credential_without_mutation() {
        let mut profile = DeviceAccessProfile::default();
        profile = profile.record_passkey_created(
            &CredentialLabel::from("passkey:first"),
            "Original name",
            observation(),
            timestamp("2026-01-01T00:00:00.000Z"),
            PasskeyCreationCeremony::RegistrationOnly,
        );
        let original = profile.clone();

        let result = profile.set_passkey_name(
            &CredentialLabel::from("passkey:other"),
            "Wrong key".to_owned(),
        );

        let Err(rejection) = result else {
            panic!("changed credential must reject");
        };
        assert_eq!(
            rejection.cause,
            DeviceAccessProfileTransitionError::CredentialChanged
        );
        assert_eq!(rejection.profile, original);
        let Err(rejection) = rejection.profile.set_passkey_provider_label(
            &CredentialLabel::from("passkey:other"),
            "Bitwarden".to_owned(),
        ) else {
            panic!("changed credential must reject the provider edit");
        };
        assert_eq!(
            rejection.cause,
            DeviceAccessProfileTransitionError::CredentialChanged
        );
        assert_eq!(rejection.profile, original);
    }

    #[test]
    fn distinguishes_missing_locked_and_unlocked_keyring_sessions() {
        assert_eq!(
            DeviceAccessKeyringState::from(DeviceAccessKeyringObservation {
                session_unlocked: false.into(),
                session_device_id: "",
                persisted_identity: PersistedDeviceIdentityState::NotEstablished,
            }),
            DeviceAccessKeyringState::Missing
        );
        assert_eq!(
            DeviceAccessKeyringState::from(DeviceAccessKeyringObservation {
                session_unlocked: false.into(),
                session_device_id: "",
                persisted_identity: PersistedDeviceIdentityState::Established,
            }),
            DeviceAccessKeyringState::Locked
        );
        assert_eq!(
            DeviceAccessKeyringState::from(DeviceAccessKeyringObservation {
                session_unlocked: false.into(),
                session_device_id: "device-persisted",
                persisted_identity: PersistedDeviceIdentityState::Established,
            }),
            DeviceAccessKeyringState::Locked
        );
        assert_eq!(
            DeviceAccessKeyringState::from(DeviceAccessKeyringObservation {
                session_unlocked: true.into(),
                session_device_id: "device-session",
                persisted_identity: PersistedDeviceIdentityState::Established,
            }),
            DeviceAccessKeyringState::Unlocked
        );
        assert_eq!(
            DeviceAccessKeyringState::from(DeviceAccessKeyringObservation {
                session_unlocked: true.into(),
                session_device_id: "device-companion",
                persisted_identity: PersistedDeviceIdentityState::NotEstablished,
            }),
            DeviceAccessKeyringState::Unlocked
        );
        assert_eq!(
            DeviceAccessKeyringState::from(DeviceAccessKeyringObservation {
                session_unlocked: false.into(),
                session_device_id: "device-companion",
                persisted_identity: PersistedDeviceIdentityState::NotEstablished,
            }),
            DeviceAccessKeyringState::Locked
        );
    }

    #[test]
    fn normalizes_user_provider_labels_without_inventing_provider_keyring() {
        assert_eq!(
            PasskeyAccessProfile::normalize_provider_label("  Proton Pass  "),
            Ok("Proton Pass".to_owned())
        );
        assert_eq!(
            PasskeyAccessProfile::normalize_provider_label("   "),
            Ok(String::new())
        );
        assert_eq!(
            PasskeyAccessProfile::normalize_provider_label(&"x".repeat(81)),
            Err(DeviceAccessProviderLabelError::TooLong)
        );
        assert_eq!(
            PasskeyAccessProfile::normalize_provider_label("Apple\nPasswords"),
            Err(DeviceAccessProviderLabelError::ContainsControlCharacter)
        );
    }

    fn timestamp(value: &str) -> IsoTimestamp {
        IsoTimestamp::from_trusted(value.to_owned())
    }

    fn observation() -> PasskeyBrowserObservation {
        PasskeyBrowserObservation {
            attachment: PasskeyAuthenticatorAttachment::Platform,
            transports: vec![PasskeyTransport::Internal],
            backup_state: PasskeyBackupState::Eligible,
            aaguid: AuthenticatorGuidEvidence::Reported("aaguid-one".to_owned()),
            browser: PasskeyObservedBrowser::Safari,
            platform: PasskeyObservedPlatform::MacOs,
        }
    }

    #[test]
    fn credential_replacement_resets_provider_and_records_creation_evidence() -> anyhow::Result<()>
    {
        let mut profile = DeviceAccessProfile::default();
        profile = profile.record_passkey_created(
            &CredentialLabel::from("passkey:first"),
            "First credential",
            observation(),
            timestamp("2026-01-01T00:00:00.000Z"),
            PasskeyCreationCeremony::RegistrationOnly,
        );
        profile = profile.set_passkey_provider_label(
            &CredentialLabel::from("passkey:first"),
            "Bitwarden".to_owned(),
        )?;

        profile = profile.record_passkey_created(
            &CredentialLabel::from("passkey:replacement"),
            " Replacement credential ",
            observation(),
            timestamp("2026-02-01T00:00:00.000Z"),
            PasskeyCreationCeremony::RegistrationAndAssertion,
        );

        let passkey = <&PasskeyAccessProfile>::try_from(&profile)?;
        assert_eq!(passkey.nook_name, "Replacement credential");
        assert!(passkey.provider_label.is_empty());
        assert_eq!(
            passkey.last_used_at,
            PasskeyLastUsedAtEvidence::Known {
                timestamp: timestamp("2026-02-01T00:00:00.000Z")
            }
        );
        Ok(())
    }

    #[test]
    fn matching_usage_merges_new_observations_without_erasing_creation_evidence()
    -> anyhow::Result<()> {
        let mut profile = DeviceAccessProfile::default();
        profile = profile.record_passkey_created(
            &CredentialLabel::from("passkey:current"),
            "Current credential",
            observation(),
            timestamp("2026-01-01T00:00:00.000Z"),
            PasskeyCreationCeremony::RegistrationOnly,
        );
        profile = profile.record_passkey_used(
            &CredentialLabel::from("passkey:current"),
            PasskeyBrowserObservation {
                backup_state: PasskeyBackupState::BackedUp,
                browser: PasskeyObservedBrowser::Firefox,
                platform: PasskeyObservedPlatform::Linux,
                ..PasskeyBrowserObservation::default()
            },
            timestamp("2026-03-01T00:00:00.000Z"),
        );

        let passkey = <&PasskeyAccessProfile>::try_from(&profile)?;
        assert_eq!(passkey.observation.transports, [PasskeyTransport::Internal]);
        assert_eq!(
            passkey.observation.backup_state,
            PasskeyBackupState::BackedUp
        );
        assert_eq!(passkey.observation.browser, PasskeyObservedBrowser::Firefox);
        assert_eq!(
            passkey.created_at,
            PasskeyCreatedAtEvidence::Known {
                timestamp: timestamp("2026-01-01T00:00:00.000Z")
            }
        );
        Ok(())
    }

    #[test]
    fn verified_access_refreshes_only_the_matching_device_and_vault_pair() -> anyhow::Result<()> {
        let mut profile = DeviceAccessProfile::default();
        let device_a = AppId::parse("0123456789abcdef")?;
        let device_b = AppId::parse("fedcba9876543210")?;
        let store_id = StoreId::parse("store_testtoken11")?;
        let other_store = StoreId::parse("store_testtoken22")?;
        profile = profile.record_verified_vault_access(
            &device_a,
            &store_id,
            timestamp("2026-01-01T00:00:00.000Z"),
        );
        profile = profile.record_verified_vault_access(
            &device_b,
            &store_id,
            timestamp("2026-02-01T00:00:00.000Z"),
        );
        profile = profile.record_verified_vault_access(
            &device_a,
            &other_store,
            timestamp("2026-02-02T00:00:00.000Z"),
        );
        profile = profile.record_verified_vault_access(
            &device_a,
            &store_id,
            timestamp("2026-03-01T00:00:00.000Z"),
        );

        assert_eq!(
            profile.verified_vaults,
            [
                VerifiedVaultAccess {
                    device_id: device_b,
                    store_id: store_id.clone(),
                    verified_at: timestamp("2026-02-01T00:00:00.000Z"),
                },
                VerifiedVaultAccess {
                    device_id: device_a.clone(),
                    store_id: other_store,
                    verified_at: timestamp("2026-02-02T00:00:00.000Z"),
                },
                VerifiedVaultAccess {
                    device_id: device_a,
                    store_id,
                    verified_at: timestamp("2026-03-01T00:00:00.000Z"),
                }
            ]
        );
        Ok(())
    }
}
