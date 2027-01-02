#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Enrollment-code payloads for one-step QR-based device joins.

use crate::{
    EnrollmentKeyDerivationIterations, IsoTimestamp, ProviderSecretText, S3KeyPrefix,
    SigningSeedHex, SymmetricKeyError, ValidationError, ValidationResult,
};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use strum::{EnumString, IntoStaticStr};

use crate::errors::{EnrollmentError, EnrollmentField, EnrollmentResult};

mod code;
mod providers;
pub(crate) use code::EnrollmentTransfer;
pub use code::{
    CheckedEnrollmentEnvelope, CheckedEnrollmentIssuance, EnrollmentIssuance, EnrollmentLinkInput,
};
pub use providers::EnrollmentProviders;

/// The account an OAuth sign-in names. It outlives the sign-in, so a later
/// sign-in that names none keeps the one known before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, tsify::Tsify)]
#[serde(tag = "state", content = "email", rename_all = "snake_case")]
pub enum OAuthAccountIdentity {
    Unknown,
    Email(String),
}

/// The companion handoff of an OAuth provider: this browser's sign-in and the
/// provider's shared target, as its row holds them. Nook-core validates the
/// target again when the companion turns the code into its provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "preset", rename_all = "kebab-case", deny_unknown_fields)]
pub enum OAuthFileEnrollment {
    GoogleDrive {
        access_token: ProviderSecretText,
        expires_at: IsoTimestamp,
        account: OAuthAccountIdentity,
        folder_id: String,
    },
    #[serde(rename = "icloud")]
    ICloud {
        web_auth_token: ProviderSecretText,
        account: OAuthAccountIdentity,
        share_target: String,
    },
}

impl OAuthFileEnrollment {
    /// The shared target is required; the token is never blank by its type.
    fn check(&self) -> EnrollmentResult<()> {
        let target = match self {
            Self::GoogleDrive { folder_id, .. } => folder_id,
            Self::ICloud { share_target, .. } => share_target,
        };
        match target.trim() {
            "" => Err(EnrollmentError::MalformedOauthFileProvider),
            _ => Ok(()),
        }
    }
}

/// Where an S3 invite's objects live: everything the joiner needs except the
/// key that signs its requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct S3EnrollmentLocation {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub key_prefix: S3KeyPrefix,
}

/// The key an S3 invite gives the joiner: one the inviter chose, carried
/// inside the passphrase-encrypted code, or none, so the new device adds
/// its own. The secret is never blank by its type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum S3EnrollmentKey {
    Included {
        access_key_id: String,
        secret_access_key: ProviderSecretText,
    },
    JoinerProvides,
}

/// An S3 invite: the location and the key choice for it. Nook-core builds it
/// from a validated provider row and validates every field again when the
/// joiner projects it back into one; this crate only checks that the required
/// fields are present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct S3EnrollmentConnection {
    pub location: S3EnrollmentLocation,
    pub key: S3EnrollmentKey,
}

impl S3EnrollmentConnection {
    fn check(&self) -> EnrollmentResult<()> {
        let location = &self.location;
        let key_id = match &self.key {
            S3EnrollmentKey::Included { access_key_id, .. } => vec![access_key_id.as_str()],
            S3EnrollmentKey::JoinerProvides => Vec::new(),
        };
        let required = [
            location.endpoint.as_str(),
            location.region.as_str(),
            location.bucket.as_str(),
        ];
        match required
            .into_iter()
            .chain(key_id)
            .find(|field| field.trim().is_empty())
        {
            Some(_) => Err(EnrollmentError::MalformedS3Provider),
            None => Ok(()),
        }
    }
}

/// The token a GitHub invite gives the joiner: one the inviter chose, carried
/// inside the encrypted code, or none, so the new device adds its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GithubEnrollmentToken {
    Included { pat: ProviderSecretText },
    JoinerProvides,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum PersonalEnrollmentProviderData {
    Local,
    Github {
        token: GithubEnrollmentToken,
        repo: String,
    },
    #[serde(rename = "oauth-file")]
    OauthFile(OAuthFileEnrollment),
    S3(S3EnrollmentConnection),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, EnumString, IntoStaticStr)]
#[serde(try_from = "String", into = "&'static str")]
pub enum SharedProviderType {
    #[strum(serialize = "oauth-file")]
    OauthFile,
}

impl TryFrom<String> for SharedProviderType {
    type Error = strum::ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.trim().parse()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, EnumString, IntoStaticStr)]
#[serde(try_from = "String", into = "&'static str")]
pub enum SharedOAuthPreset {
    #[strum(serialize = "google-drive")]
    GoogleDrive,
}

impl TryFrom<String> for SharedOAuthPreset {
    type Error = strum::ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, EnumString, IntoStaticStr)]
#[serde(try_from = "String", into = "&'static str")]
pub enum JoinerIdentityKind {
    #[strum(serialize = "email")]
    Email,
}

impl TryFrom<String> for JoinerIdentityKind {
    type Error = strum::ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.trim().parse()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SharedEnrollmentProviderData {
    #[serde(rename = "shared-provider-grant")]
    GoogleDrive {
        sync_provider_type: SharedProviderType,
        oauth_preset: SharedOAuthPreset,
        joiner_identity_kind: JoinerIdentityKind,
        /// Authorized Google account (email) the joining device signs in with.
        /// Drive access comes from the folder's permissions, not from this field.
        joiner_identity: String,
        /// Shared Drive folder id the joiner syncs under with their own OAuth token.
        storage_target_id: String,
    },
    /// Credential-free `CloudKit` share handoff. The target contains only the
    /// stable share/zone location; the recipient authenticates with the
    /// authorized iCloud account named by `joiner_identity` before accepting it.
    #[serde(rename = "icloud-shared")]
    ICloud {
        joiner_identity: String,
        storage_target_id: String,
    },
}

/// An encrypted handoff can carry provider credentials. A shared handoff
/// cannot be constructed from this payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PersonalEnrollmentProvider {
    data: PersonalEnrollmentProviderData,
}

/// Only shared destinations and joiner identities are representable here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SharedEnrollmentProvider {
    data: SharedEnrollmentProviderData,
}

impl PersonalEnrollmentProvider {
    #[must_use]
    pub fn local() -> Self {
        Self {
            data: PersonalEnrollmentProviderData::Local,
        }
    }

    #[must_use]
    pub fn github(token: GithubEnrollmentToken, repo: String) -> Self {
        Self {
            data: PersonalEnrollmentProviderData::Github { token, repo },
        }
    }
}

/// An S3 location and its key choice travel together.
impl From<S3EnrollmentConnection> for PersonalEnrollmentProvider {
    fn from(connection: S3EnrollmentConnection) -> Self {
        Self {
            data: PersonalEnrollmentProviderData::S3(connection),
        }
    }
}

/// Transfer this browser's sign-in only for the same-browser companion.
impl From<OAuthFileEnrollment> for PersonalEnrollmentProvider {
    fn from(enrollment: OAuthFileEnrollment) -> Self {
        Self {
            data: PersonalEnrollmentProviderData::OauthFile(enrollment),
        }
    }
}

impl SharedEnrollmentProvider {
    /// A Google Drive grant takes only the joiner's account and folder ID.
    ///
    /// ```compile_fail,E0061
    /// use nook_auth2::SharedEnrollmentProvider;
    /// SharedEnrollmentProvider::google_drive(
    ///     "joiner@example.com".to_owned(),
    ///     "shared-folder".to_owned(),
    ///     "owner-oauth-token".to_owned(),
    /// );
    /// ```
    #[must_use]
    pub fn google_drive(joiner_identity: String, storage_target_id: String) -> Self {
        Self {
            data: SharedEnrollmentProviderData::GoogleDrive {
                sync_provider_type: SharedProviderType::OauthFile,
                oauth_preset: SharedOAuthPreset::GoogleDrive,
                joiner_identity_kind: JoinerIdentityKind::Email,
                joiner_identity,
                storage_target_id,
            },
        }
    }

    #[must_use]
    pub fn icloud(joiner_identity: String, storage_target_id: String) -> Self {
        Self {
            data: SharedEnrollmentProviderData::ICloud {
                joiner_identity,
                storage_target_id,
            },
        }
    }
}

/// The onboarding tag selects the corresponding provider payload.
///
/// ```compile_fail,E0308
/// use nook_auth2::{EnrollmentProvider, PersonalEnrollmentProvider};
/// let personal = PersonalEnrollmentProvider::local();
/// let grant = EnrollmentProvider::SharedProviderGrant(personal);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, derive_more::From)]
#[serde(
    tag = "onboardingType",
    content = "provider",
    rename_all = "kebab-case"
)]
pub enum EnrollmentProvider {
    PersonalCredentialTransfer(PersonalEnrollmentProvider),
    SharedProviderGrant(SharedEnrollmentProvider),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnrollmentProviderDataRef<'a> {
    Personal(&'a PersonalEnrollmentProviderData),
    Shared(&'a SharedEnrollmentProviderData),
}

impl<'a> From<&'a EnrollmentProvider> for EnrollmentProviderDataRef<'a> {
    fn from(provider: &'a EnrollmentProvider) -> Self {
        match provider {
            EnrollmentProvider::PersonalCredentialTransfer(provider) => {
                Self::Personal(&provider.data)
            }
            EnrollmentProvider::SharedProviderGrant(provider) => Self::Shared(&provider.data),
        }
    }
}

/// The enrollment code invites the installation into a keyring. Its provider
/// grants access to the control log without naming a vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrollmentKeyringTarget {
    #[serde(rename = "identity_id")]
    pub keyring_id: crate::KeyringId,
    pub label: String,
}

impl EnrollmentKeyringTarget {
    fn check(&self) -> Result<(), EnrollmentField> {
        self.keyring_id
            .check_encoding()
            .map_err(EnrollmentField::IdentityId)?;
        if self.label.trim().is_empty() {
            return Err(EnrollmentField::IdentityLabel);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn fixture(label: &str) -> Self {
        Self {
            keyring_id: crate::KeyringId::test_fixture(),
            label: label.to_owned(),
        }
    }
}

/// Ed25519 seed of a one-time invite key. The issuing member records the
/// matching public key in the keyring log; the code's holder proves the
/// invite by signing its own keys with this seed. Redacted in `Debug`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct InviteSigningSeed(SigningSeedHex);

impl TryFrom<String> for InviteSigningSeed {
    type Error = ValidationError;

    fn try_from(value: String) -> ValidationResult<Self> {
        SigningSeedHex::try_from(value)
            .map(Self)
            .map_err(ValidationError::for_invite_seed)
    }
}

impl InviteSigningSeed {
    pub fn generate() -> ValidationResult<Self> {
        Ok(SigningSeedHex::generate()
            .map(Self)
            .map_err(SymmetricKeyError::Random)?)
    }
}

impl TryFrom<&InviteSigningSeed> for SigningKey {
    type Error = ValidationError;

    fn try_from(InviteSigningSeed(seed): &InviteSigningSeed) -> ValidationResult<Self> {
        Self::try_from(seed).map_err(ValidationError::for_invite_seed)
    }
}

/// One vault an invite opens with the DEK pair at its current key epoch.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "EnrollmentInviteVaultFields")]
pub struct EnrollmentInviteVault {
    pub store_id: crate::StoreId,
    pub key_epoch: crate::KeyringVaultEventId,
    pub keys: crate::VaultKeys,
}

// Keep the flat wire shape private to this invitation. VaultKeys has no general decoder.
#[derive(Deserialize)]
#[serde(rename = "EnrollmentInviteVault")]
struct EnrollmentInviteVaultFields {
    store_id: crate::StoreId,
    key_epoch: crate::KeyringVaultEventId,
    secrets_key: crate::SymmetricKey,
    members_key: crate::SymmetricKey,
}

impl From<EnrollmentInviteVaultFields> for EnrollmentInviteVault {
    fn from(fields: EnrollmentInviteVaultFields) -> Self {
        Self {
            store_id: fields.store_id,
            key_epoch: fields.key_epoch,
            keys: crate::VaultKeys {
                secrets_key: fields.secrets_key,
                members_key: fields.members_key,
            },
        }
    }
}

/// One-time invitation into a keyring, carried inside the passphrase-
/// encrypted enrollment code. The joiner signs itself into the keyring with
/// the seed and takes every owned vault's DEK from here, with no approval.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EnrollmentInvite {
    pub invite_id: crate::KeyringInviteId,
    pub signing_seed: InviteSigningSeed,
    pub vaults: Vec<EnrollmentInviteVault>,
}

impl EnrollmentInvite {
    /// A suggested one-time passphrase: four independent, uniform draws from
    /// the 17,576-word Orchard Street Long list (about 56.4 bits), joined with hyphens.
    pub fn generate_passphrase() -> Result<String, crate::RecoveryPassphraseError> {
        let mut words = [""; 4];
        for word in &mut words {
            *word = crate::RecoveryWord::generate()?.text();
        }
        Ok(words.join("-"))
    }

    /// An invite opening one vault, for round-trip tests.
    #[cfg(test)]
    pub(crate) fn fixture() -> crate::ValidationResult<Self> {
        Ok(Self {
            invite_id: crate::KeyringInviteId::parse("inv_abcdefghijk")?,
            signing_seed: InviteSigningSeed::generate()?,
            vaults: vec![EnrollmentInviteVault {
                store_id: crate::StoreId::parse("store_abcdefghijk")?,
                key_epoch: crate::KeyringVaultEventId::parse(
                    "sha256u:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                )?,
                keys: crate::VaultKeys {
                    secrets_key: crate::SymmetricKey::generate()?,
                    members_key: crate::SymmetricKey::generate()?,
                },
            }],
        })
    }

    fn check(&self) -> EnrollmentResult<()> {
        let mut stores = self
            .vaults
            .iter()
            .map(|vault| &vault.store_id)
            .collect::<Vec<_>>();
        stores.sort();
        stores.dedup();
        if stores.len() != self.vaults.len() {
            return Err(EnrollmentError::MissingField {
                field: EnrollmentField::InviteVaults,
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollmentIssueInput {
    pub providers: EnrollmentProviders,
    pub keyring: EnrollmentKeyringTarget,
    pub invite: EnrollmentInvite,
    pub entry_id: String,
    pub issued_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecryptedEnrollmentPayload {
    pub providers: EnrollmentProviders,
    pub keyring: EnrollmentKeyringTarget,
    pub invite: EnrollmentInvite,
    pub entry_id: String,
    pub issued_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "label", rename_all = "snake_case")]
pub enum EnrollmentEntryLabel {
    Unlabeled,
    Labeled(String),
}

// Unknown algorithm names survive only until checked admission reports the
// protocol's dedicated error. They cannot be re-encoded as supported methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, strum::EnumString)]
#[serde(from = "String")]
pub enum EnrollmentKdf {
    #[strum(serialize = "pbkdf2-sha256")]
    #[serde(rename = "pbkdf2-sha256")]
    Pbkdf2Sha256,
    #[strum(disabled)]
    #[serde(skip_serializing)]
    Unsupported(strum::ParseError),
}

impl From<String> for EnrollmentKdf {
    fn from(value: String) -> Self {
        match value.parse() {
            Ok(algorithm) => algorithm,
            Err(error) => Self::Unsupported(error),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, strum::EnumString)]
#[serde(from = "String")]
pub enum EnrollmentCipher {
    #[strum(serialize = "aes-gcm-256")]
    #[serde(rename = "aes-gcm-256")]
    AesGcm256,
    #[strum(disabled)]
    #[serde(skip_serializing)]
    Unsupported(strum::ParseError),
}

impl From<String> for EnrollmentCipher {
    fn from(value: String) -> Self {
        match value.parse() {
            Ok(algorithm) => algorithm,
            Err(error) => Self::Unsupported(error),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrollmentCodeEnvelope {
    pub entry_id: String,
    pub entry_label: EnrollmentEntryLabel,
    pub issued_at: String,
    pub kdf: EnrollmentKdf,
    pub iterations: EnrollmentKeyDerivationIterations,
    pub salt: String,
    pub cipher: EnrollmentCipher,
    pub iv: String,
    pub ct: String,
}

/// Incoming plaintext has one fixed shape. Vault keys are never serializable
/// through it, even inside the crate.
#[derive(Deserialize)]
pub(crate) struct EnrollmentProviderPayload {
    pub(crate) providers: EnrollmentProviders,
    #[serde(rename = "identity")]
    pub(crate) keyring: EnrollmentKeyringTarget,
    pub(crate) invite: EnrollmentInvite,
}

impl EnrollmentProvider {
    fn validate(&self) -> EnrollmentResult<()> {
        use EnrollmentProviderDataRef::{Personal, Shared};

        match EnrollmentProviderDataRef::from(self) {
            Personal(PersonalEnrollmentProviderData::Local) => Ok(()),
            // A carried token is never blank by its type. Both token choices need a repository.
            Personal(PersonalEnrollmentProviderData::Github { repo, .. }) => match repo.len() {
                0 => Err(EnrollmentError::MalformedGithubProvider),
                _ => Ok(()),
            },
            Personal(PersonalEnrollmentProviderData::OauthFile(enrollment)) => enrollment.check(),
            Personal(PersonalEnrollmentProviderData::S3(connection)) => connection.check(),
            Shared(SharedEnrollmentProviderData::GoogleDrive {
                sync_provider_type: SharedProviderType::OauthFile,
                oauth_preset: SharedOAuthPreset::GoogleDrive,
                joiner_identity_kind: JoinerIdentityKind::Email,
                joiner_identity,
                storage_target_id,
            }) => {
                EnrollmentEmail {
                    value: joiner_identity,
                }
                .check_plausibility()?;
                match storage_target_id.trim() {
                    "" => Err(EnrollmentError::MalformedSharedProviderGrant(
                        crate::SharedGrantError::Invalid,
                    )),
                    _ => Ok(()),
                }
            }
            Shared(SharedEnrollmentProviderData::ICloud {
                joiner_identity,
                storage_target_id,
            }) => {
                EnrollmentEmail {
                    value: joiner_identity,
                }
                .check_plausibility()?;
                match storage_target_id.trim().strip_prefix("icloud-share-v1:") {
                    Some(_) => Ok(()),
                    None => Err(EnrollmentError::MalformedSharedProviderGrant(
                        crate::SharedGrantError::Invalid,
                    )),
                }
            }
        }
    }
}
/// Borrowed joiner-email input. Plausibility preserves the enrollment check;
/// it does not establish mailbox ownership or full email syntax validation.
pub struct EnrollmentEmail<'a> {
    pub value: &'a str,
}
impl EnrollmentEmail<'_> {
    pub fn check_plausibility(self) -> EnrollmentResult<()> {
        self.validate()
            .map_err(crate::SharedGrantError::Account)
            .map_err(EnrollmentError::MalformedSharedProviderGrant)
    }

    pub fn validate(self) -> crate::ValidationResult<()> {
        let trimmed = self.value.trim();
        let Some((local, domain)) = trimmed.split_once('@') else {
            return Err(crate::ValidationError::SharedJoinerIdentityInvalid);
        };
        if !local.is_empty()
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
            && !trimmed.chars().any(char::is_whitespace)
        {
            Ok(())
        } else {
            Err(crate::ValidationError::SharedJoinerIdentityInvalid)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{
        EnrollmentEmail, EnrollmentProvider, GithubEnrollmentToken, OAuthAccountIdentity,
        OAuthFileEnrollment, PersonalEnrollmentProvider, SharedEnrollmentProvider,
    };
    use crate::{EnrollmentError, IsoTimestamp, ProviderSecretText};
    use serde_json::json;

    #[test]
    fn shared_targets_keep_their_wire_shape() -> serde_json::Result<()> {
        let drive = EnrollmentProvider::from(SharedEnrollmentProvider::google_drive(
            "joiner@example.com".into(),
            "folder".into(),
        ));
        let drive_wire = serde_json::to_value(&drive)?;
        assert_eq!(
            drive_wire,
            json!({
                "onboardingType": "shared-provider-grant",
                "provider": {
                    "type": "shared-provider-grant",
                    "sync_provider_type": "oauth-file",
                    "oauth_preset": "google-drive",
                    "joiner_identity_kind": "email",
                    "joiner_identity": "joiner@example.com",
                    "storage_target_id": "folder",
                }
            })
        );
        assert_eq!(
            serde_json::from_value::<EnrollmentProvider>(drive_wire)?,
            drive
        );

        let icloud = EnrollmentProvider::from(SharedEnrollmentProvider::icloud(
            "joiner@example.com".into(),
            "icloud-share-v1:target".into(),
        ));
        let icloud_wire = serde_json::to_value(&icloud)?;
        assert_eq!(
            icloud_wire,
            json!({
                "onboardingType": "shared-provider-grant",
                "provider": {
                    "type": "icloud-shared",
                    "joiner_identity": "joiner@example.com",
                    "storage_target_id": "icloud-share-v1:target",
                }
            })
        );
        assert_eq!(
            serde_json::from_value::<EnrollmentProvider>(icloud_wire)?,
            icloud
        );
        Ok(())
    }

    #[test]
    fn onboarding_tags_reject_the_other_provider_kind() {
        let shared_with_credentials = json!({
            "onboardingType": "shared-provider-grant",
            "provider": {
                "type": "oauth-file",
                "preset": "google-drive",
                "access_token": "TEST-ONLY-drive-token",
                "expires_at": "2030-01-01T00:00:00Z",
                "account": { "state": "unknown" },
                "folder_id": "folder",
            }
        });
        let personal_with_shared_target = json!({
            "onboardingType": "personal-credential-transfer",
            "provider": {
                "type": "icloud-shared",
                "joiner_identity": "joiner@example.com",
                "storage_target_id": "icloud-share-v1:target",
            }
        });
        for mismatched in [shared_with_credentials, personal_with_shared_target] {
            assert!(serde_json::from_value::<EnrollmentProvider>(mismatched).is_err());
        }
    }

    #[test]
    fn shared_drive_requires_its_provider_preset_and_email_kind() -> anyhow::Result<()> {
        let grant = SharedEnrollmentProvider::google_drive("a@b.c".into(), "folder".into());
        for (name, invalid) in [
            ("sync_provider_type", "github"),
            ("oauth_preset", "icloud"),
            ("joiner_identity_kind", "phone"),
        ] {
            let mut wire = serde_json::to_value(&grant)?;
            *wire
                .get_mut(name)
                .ok_or_else(|| anyhow::anyhow!("missing grant field"))? = invalid.into();
            assert!(serde_json::from_value::<SharedEnrollmentProvider>(wire).is_err());
        }
        Ok(())
    }

    #[test]
    fn joiner_email_keeps_the_existing_permissive_plausibility_boundary() {
        for value in ["a@b.c", "  a@b.c  ", "a@b@c.d", "a@b..c"] {
            assert!(EnrollmentEmail { value }.check_plausibility().is_ok());
        }
        for value in [
            "", "a", "@b.c", "a@b", "a@.b", "a@b.", "a b@c.d", "a@b.c\td",
        ] {
            assert!(matches!(
                EnrollmentEmail { value }.check_plausibility(),
                Err(EnrollmentError::MalformedSharedProviderGrant(_))
            ));
        }
    }

    #[test]
    fn provider_validation_keeps_raw_github_and_trimmed_shared_target_checks() -> anyhow::Result<()>
    {
        let token = || -> anyhow::Result<GithubEnrollmentToken> {
            Ok(GithubEnrollmentToken::Included {
                pat: ProviderSecretText::try_from("github_pat_TEST-ONLY".to_owned())?,
            })
        };
        EnrollmentProvider::from(PersonalEnrollmentProvider::github(token()?, " ".to_owned()))
            .validate()?;
        let missing =
            EnrollmentProvider::from(PersonalEnrollmentProvider::github(token()?, String::new()));
        assert!(matches!(
            missing.validate(),
            Err(EnrollmentError::MalformedGithubProvider)
        ));
        EnrollmentProvider::from(SharedEnrollmentProvider::google_drive(
            " a@b.c ".to_owned(),
            " folder ".to_owned(),
        ))
        .validate()?;
        let missing_target = EnrollmentProvider::from(SharedEnrollmentProvider::google_drive(
            "a@b.c".to_owned(),
            " ".to_owned(),
        ));
        assert!(matches!(
            missing_target.validate(),
            Err(EnrollmentError::MalformedSharedProviderGrant(_))
        ));
        // Enrollment checks this prefix; parsing the share target belongs elsewhere.
        EnrollmentProvider::from(SharedEnrollmentProvider::icloud(
            "member@icloud.com".to_owned(),
            "  icloud-share-v1:anything  ".to_owned(),
        ))
        .validate()?;
        let wrong_case = EnrollmentProvider::from(SharedEnrollmentProvider::icloud(
            "member@icloud.com".to_owned(),
            "ICloud-share-v1:anything".to_owned(),
        ));
        assert!(matches!(
            wrong_case.validate(),
            Err(EnrollmentError::MalformedSharedProviderGrant(_))
        ));
        // The invite names the authorized iCloud account the new device uses.
        let missing_account = EnrollmentProvider::from(SharedEnrollmentProvider::icloud(
            " ".to_owned(),
            "icloud-share-v1:anything".to_owned(),
        ));
        assert!(matches!(
            missing_account.validate(),
            Err(EnrollmentError::MalformedSharedProviderGrant(_))
        ));
        Ok(())
    }

    impl OAuthFileEnrollment {
        fn google_drive_fixture(folder_id: &str) -> anyhow::Result<Self> {
            Ok(Self::GoogleDrive {
                access_token: ProviderSecretText::try_from("TEST-ONLY-drive-token".to_owned())?,
                expires_at: IsoTimestamp::parse("2030-01-01T00:00:00Z")?,
                account: OAuthAccountIdentity::Email("owner@example.com".to_owned()),
                folder_id: folder_id.to_owned(),
            })
        }

        fn icloud_fixture(share_target: &str) -> anyhow::Result<Self> {
            Ok(Self::ICloud {
                web_auth_token: ProviderSecretText::try_from("TEST-ONLY-icloud-token".to_owned())?,
                account: OAuthAccountIdentity::Unknown,
                share_target: share_target.to_owned(),
            })
        }
    }

    #[test]
    fn an_oauth_handoff_needs_its_shared_target_and_round_trips_by_preset() -> anyhow::Result<()> {
        for enrollment in [
            OAuthFileEnrollment::google_drive_fixture("folder-1")?,
            OAuthFileEnrollment::icloud_fixture("icloud-share-v1:{}")?,
        ] {
            let provider = EnrollmentProvider::from(PersonalEnrollmentProvider::from(enrollment));
            provider.validate()?;
            let wire = serde_json::to_value(&provider)?;
            assert_eq!(
                serde_json::from_value::<EnrollmentProvider>(wire)?,
                provider
            );
            assert!(!format!("{provider:?}").contains("TEST-ONLY"));
        }
        assert_eq!(
            serde_json::to_value(EnrollmentProvider::from(PersonalEnrollmentProvider::from(
                OAuthFileEnrollment::google_drive_fixture("folder-1")?
            )))?,
            json!({
                "onboardingType": "personal-credential-transfer",
                "provider": {
                    "type": "oauth-file",
                    "preset": "google-drive",
                    "access_token": "TEST-ONLY-drive-token",
                    "expires_at": "2030-01-01T00:00:00Z",
                    "account": { "state": "email", "email": "owner@example.com" },
                    "folder_id": "folder-1",
                }
            })
        );
        for missing in [
            OAuthFileEnrollment::google_drive_fixture(" ")?,
            OAuthFileEnrollment::icloud_fixture("")?,
        ] {
            assert!(matches!(
                EnrollmentProvider::from(PersonalEnrollmentProvider::from(missing)).validate(),
                Err(EnrollmentError::MalformedOauthFileProvider)
            ));
        }
        // An older handoff with a refresh token or a file slot is not this shape.
        let older = json!({
            "onboardingType": "personal-credential-transfer",
            "provider": {
                "type": "oauth-file",
                "preset": "google-drive",
                "access_token": "TEST-ONLY-drive-token",
                "expires_at": "2030-01-01T00:00:00Z",
                "account": { "state": "unknown" },
                "folder_id": "folder-1",
                "refresh": { "state": "not_issued" },
            }
        });
        assert!(serde_json::from_value::<EnrollmentProvider>(older).is_err());
        let blank_token = json!({
            "onboardingType": "personal-credential-transfer",
            "provider": {
                "type": "oauth-file",
                "preset": "icloud",
                "web_auth_token": " ",
                "account": { "state": "unknown" },
                "share_target": "icloud-share-v1:{}",
            }
        });
        assert!(serde_json::from_value::<EnrollmentProvider>(blank_token).is_err());
        Ok(())
    }
}
