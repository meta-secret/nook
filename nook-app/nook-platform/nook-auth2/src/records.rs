#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Typed vault row tags and opaque on-disk record shapes.
//!
//! User secrets, auth rows, join rows, and member rows all cross the vault YAML
//! boundary as `StoredSecretRecord`. `SecretValue` plaintext payloads live in
//! `nook-core`; this crate only needs the record tag and ciphertext/JSON row
//! wrapper used by authentication metadata.

// The signed row pins this Serde callback path.
use self::RecordTypeDeclarationV1 as RecordTypeDeclaration;
use crate::{AgeArmoredCiphertext, SecretId, ValidationError};
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use serde::de::value;
use serde::{Deserialize, Serialize};
use std::fmt;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = SecretType)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, tsify::Tsify)]
#[tsify(rename = "SecretTypeWire")]
#[serde(rename_all = "kebab-case")]
pub enum SecretTypeV1 {
    Login,
    ApiKey,
    SeedPhrase,
    SecureNote,
    Passkey,
    Authenticator,
    CreditCard,
    FileAttachment,
    Person,
    Address,
    IdentityDocument,
    InternationalAccount,
    DomesticAccount,
}

pub type SecretType = Current<SecretTypeVersions>;

impl Versioned for SecretTypeV1 {
    type Family = SecretTypeVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum SecretTypeVersions {
    V1(SecretTypeV1),
}

impl From<SecretTypeV1> for SecretTypeVersions {
    fn from(value: SecretTypeV1) -> Self {
        Self::V1(value)
    }
}

impl VersionFamily for SecretTypeVersions {
    type Current = SecretTypeV1;
    const ID: ObjectId = ObjectId::SecretType;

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

/// Vault section that owns a secret type: credentials and keys, or personal data
/// used to fill identity, address, and payment forms.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SecretCategory {
    Secrets,
    PersonalData,
}

/// A rejected type tag can contain arbitrary untrusted text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Unknown secret type")]
pub struct UnknownSecretType;

impl SecretTypeV1 {
    pub fn parse(value: &str) -> Result<Self, UnknownSecretType> {
        let tag = value::StrDeserializer::<value::Error>::new(value);
        Self::deserialize(tag).map_err(|_untrusted_tag| UnknownSecretType)
    }
}

impl fmt::Display for SecretTypeV1 {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Login => formatter.write_str("login"),
            Self::ApiKey => formatter.write_str("api-key"),
            Self::SeedPhrase => formatter.write_str("seed-phrase"),
            Self::SecureNote => formatter.write_str("secure-note"),
            Self::Passkey => formatter.write_str("passkey"),
            Self::Authenticator => formatter.write_str("authenticator"),
            Self::CreditCard => formatter.write_str("credit-card"),
            Self::FileAttachment => formatter.write_str("file-attachment"),
            Self::Person => formatter.write_str("person"),
            Self::Address => formatter.write_str("address"),
            Self::IdentityDocument => formatter.write_str("identity-document"),
            Self::InternationalAccount => formatter.write_str("international-account"),
            Self::DomesticAccount => formatter.write_str("domestic-account"),
        }
    }
}

impl From<SecretTypeV1> for SecretCategory {
    /// Vault section that lists and creates this secret type.
    fn from(kind: SecretTypeV1) -> Self {
        match kind {
            SecretTypeV1::Login
            | SecretTypeV1::ApiKey
            | SecretTypeV1::SeedPhrase
            | SecretTypeV1::SecureNote
            | SecretTypeV1::Passkey
            | SecretTypeV1::Authenticator
            | SecretTypeV1::FileAttachment => Self::Secrets,
            SecretTypeV1::Person
            | SecretTypeV1::Address
            | SecretTypeV1::IdentityDocument
            | SecretTypeV1::InternationalAccount
            | SecretTypeV1::DomesticAccount
            | SecretTypeV1::CreditCard => Self::PersonalData,
        }
    }
}

/// Opaque on-disk payload — user secrets are age-armored YAML; auth/join/member rows use JSON or nested armor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, tsify::Tsify, derive_more::From)]
#[tsify(type = "string")]
#[serde(transparent)]
pub struct StoredRecordPayload(String);

impl TryFrom<&StoredRecordPayload> for AgeArmoredCiphertext {
    type Error = ValidationError;

    fn try_from(StoredRecordPayload(payload): &StoredRecordPayload) -> Result<Self, Self::Error> {
        Self::parse(payload)
    }
}

impl TryFrom<&StoredRecordPayload> for crate::SentinelShareEnvelope {
    type Error = crate::MultiDeviceError;

    fn try_from(StoredRecordPayload(payload): &StoredRecordPayload) -> Result<Self, Self::Error> {
        Self::parse_sentinel_share_envelope(payload)
    }
}

impl TryFrom<&StoredRecordPayload> for crate::AuthEnvelopes {
    type Error = crate::MultiDeviceError;

    fn try_from(StoredRecordPayload(payload): &StoredRecordPayload) -> Result<Self, Self::Error> {
        Self::parse(payload)
    }
}

impl TryFrom<&StoredRecordPayload> for crate::JoinRequest {
    type Error = crate::MultiDeviceError;

    fn try_from(StoredRecordPayload(payload): &StoredRecordPayload) -> Result<Self, Self::Error> {
        Self::parse_json(payload)
    }
}

impl StoredRecordPayload {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for StoredRecordPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for StoredRecordPayload {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// A signed scalar secret tag, omitted for metadata rows.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum RecordTypeDeclarationV1 {
    Secret(SecretTypeV1),
    #[default]
    Undeclared,
}

impl Versioned for RecordTypeDeclarationV1 {
    type Family = RecordTypeDeclarationVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

/// Extensible projections encode the secret kind with its own version.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    content = "secret",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum RecordTypeDeclarationV2 {
    Secret(SecretTypeVersions),
    Undeclared,
}

impl Versioned for RecordTypeDeclarationV2 {
    type Family = RecordTypeDeclarationVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum RecordTypeDeclarationVersions {
    V2(RecordTypeDeclarationV2),
}

impl From<RecordTypeDeclarationV1> for RecordTypeDeclarationVersions {
    fn from(value: RecordTypeDeclarationV1) -> Self {
        Self::V2(match value {
            RecordTypeDeclarationV1::Secret(kind) => RecordTypeDeclarationV2::Secret(kind.into()),
            RecordTypeDeclarationV1::Undeclared => RecordTypeDeclarationV2::Undeclared,
        })
    }
}

impl From<RecordTypeDeclarationV2> for RecordTypeDeclarationVersions {
    fn from(value: RecordTypeDeclarationV2) -> Self {
        Self::V2(value)
    }
}

impl VersionFamily for RecordTypeDeclarationVersions {
    type Current = RecordTypeDeclarationV2;
    const ID: ObjectId = ObjectId::RecordTypeDeclaration;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(current) = self;
        match current {
            RecordTypeDeclarationV2::Secret(kind) => {
                RecordTypeDeclarationV2::Secret(kind.curr().into())
            }
            RecordTypeDeclarationV2::Undeclared => RecordTypeDeclarationV2::Undeclared,
        }
    }
}

/// Project the resolved family onto the scalar field stored in signed rows.
/// A current declaration alone does not implement a version downgrade.
impl From<RecordTypeDeclarationVersions> for RecordTypeDeclarationV1 {
    fn from(declaration: RecordTypeDeclarationVersions) -> Self {
        match declaration.curr() {
            RecordTypeDeclarationV2::Secret(kind) => Self::Secret(kind.curr()),
            RecordTypeDeclarationV2::Undeclared => Self::Undeclared,
        }
    }
}

impl RecordTypeDeclarationV1 {
    pub fn is_undeclared(&self) -> bool {
        matches!(self, Self::Undeclared)
    }
}

/// One record on disk — label is plaintext, `value` is an opaque encrypted or JSON payload.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, tsify::Tsify)]
pub struct StoredSecretRecord {
    #[serde(rename = "id")]
    pub key: SecretId,
    #[serde(
        rename = "type",
        default,
        skip_serializing_if = "RecordTypeDeclaration::is_undeclared"
    )]
    // Preserve the existing optional scalar TS wire field; the Rust state is explicit.
    #[tsify(optional, type = "SecretTypeWire")]
    pub secret_type: RecordTypeDeclarationV1,
    #[serde(rename = "data")]
    pub value: StoredRecordPayload,
}

impl StoredSecretRecord {
    /// Resolve the scalar declaration independently while retaining the original opaque payload.
    #[must_use]
    pub fn curr(mut self) -> Self {
        self.secret_type = RecordTypeDeclarationVersions::from(self.secret_type).into();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AgeArmoredCiphertext;
    use nook_app_common::{Migration, MigrationError};

    #[test]
    fn record_declaration_rejects_unknown_migrations() -> anyhow::Result<()> {
        let declaration = RecordTypeDeclarationV1::Secret(SecretTypeV1::ApiKey);
        let wrong_source = Migration {
            from: RecordTypeDeclarationV1::VERSION,
            to: RecordTypeDeclarationV2::VERSION,
        };
        assert!(matches!(
            RecordTypeDeclarationVersions::from(declaration).migrate(wrong_source),
            Err(MigrationError::SourceMismatch {
                declared: RecordTypeDeclarationV1::VERSION,
                actual: RecordTypeDeclarationV2::VERSION
            })
        ));
        let unknown_target = Migration {
            from: RecordTypeDeclarationV2::VERSION,
            to: ObjectVersion::new(3),
        };
        assert!(matches!(
            RecordTypeDeclarationVersions::from(declaration).migrate(unknown_target),
            Err(MigrationError::Unsupported(request)) if request == unknown_target
        ));
        assert_eq!(serde_json::to_string(&declaration)?, r#""api-key""#);
        Ok(())
    }

    #[test]
    fn signed_scalar_projects_the_current_nested_secret_type() {
        let original = RecordTypeDeclarationV1::Secret(SecretTypeV1::ApiKey);
        let current: RecordTypeDeclarationV2 = RecordTypeDeclarationVersions::from(original).curr();
        let nested = SecretTypeVersions::V1(SecretTypeV1::ApiKey);
        assert_eq!(current, RecordTypeDeclarationV2::Secret(nested));
        let family = RecordTypeDeclarationVersions::V2(current);
        assert_eq!(RecordTypeDeclarationV1::from(family), original);
    }

    #[test]
    fn scalar_projection_uses_only_current_tagged_versions() -> anyhow::Result<()> {
        let original = RecordTypeDeclarationV1::Secret(SecretTypeV1::ApiKey);
        let current = RecordTypeDeclarationVersions::from(original);
        assert!(
            serde_json::from_str::<RecordTypeDeclarationVersions>(
                r#"{"version":"V1","data":"api-key"}"#
            )
            .is_err()
        );
        let encoded = serde_json::to_string(&current)?;
        assert_eq!(
            encoded,
            r#"{"version":"V2","data":{"kind":"secret","secret":{"version":"V1","data":"api-key"}}}"#
        );
        let decoded: RecordTypeDeclarationVersions = serde_json::from_str(&encoded)?;
        assert_eq!(RecordTypeDeclarationV1::from(decoded), original);
        Ok(())
    }

    #[test]
    fn secret_type_parse_display_and_serde_roundtrip() -> anyhow::Result<()> {
        let cases = [
            ("login", SecretType::Login),
            ("api-key", SecretType::ApiKey),
            ("seed-phrase", SecretType::SeedPhrase),
            ("secure-note", SecretType::SecureNote),
            ("passkey", SecretType::Passkey),
            ("authenticator", SecretType::Authenticator),
            ("credit-card", SecretType::CreditCard),
            ("file-attachment", SecretType::FileAttachment),
            ("person", SecretType::Person),
            ("address", SecretType::Address),
            ("identity-document", SecretType::IdentityDocument),
            ("international-account", SecretType::InternationalAccount),
            ("domestic-account", SecretType::DomesticAccount),
        ];
        for (tag, expected) in cases {
            assert_eq!(SecretType::parse(tag)?, expected);
            let encoded = serde_json::to_string(&expected)?;
            assert_eq!(encoded, serde_json::to_string(tag)?);
            assert_eq!(serde_json::from_str::<SecretType>(&encoded)?, expected);
        }
        assert!(SecretType::parse("totp").is_err());
        assert!(SecretType::parse("identity_document").is_err());
        assert!(SecretType::parse("bank-account").is_err());
        Ok(())
    }

    #[test]
    fn secret_type_category_splits_personal_data_from_secrets() -> anyhow::Result<()> {
        let personal = [
            SecretType::Person,
            SecretType::Address,
            SecretType::IdentityDocument,
            SecretType::InternationalAccount,
            SecretType::DomesticAccount,
            SecretType::CreditCard,
        ];
        let secrets = [
            SecretType::Login,
            SecretType::ApiKey,
            SecretType::SeedPhrase,
            SecretType::SecureNote,
            SecretType::Passkey,
            SecretType::Authenticator,
            SecretType::FileAttachment,
        ];
        for secret_type in personal {
            assert_eq!(
                SecretCategory::from(secret_type),
                SecretCategory::PersonalData
            );
        }
        for secret_type in secrets {
            assert_eq!(SecretCategory::from(secret_type), SecretCategory::Secrets);
        }
        assert_eq!(
            serde_json::to_string(&SecretCategory::PersonalData)?,
            "\"personal-data\""
        );
        assert_eq!(
            serde_json::from_str::<SecretCategory>("\"secrets\"")?,
            SecretCategory::Secrets
        );
        Ok(())
    }

    #[test]
    fn stored_record_payload_wraps_trusted_and_armored_values() -> anyhow::Result<()> {
        let trusted = StoredRecordPayload::from("opaque-json".to_owned());
        assert_eq!(trusted.as_str(), "opaque-json");
        assert_eq!(trusted.as_ref(), "opaque-json");
        assert_eq!(trusted.to_string(), "opaque-json");
        assert_eq!(trusted.clone().into_inner(), "opaque-json");

        let armor = "-----BEGIN AGE ENCRYPTED FILE-----\nabc\n-----END AGE ENCRYPTED FILE-----";
        let armored = AgeArmoredCiphertext::parse(armor)?;
        let payload = StoredRecordPayload::from(armored);
        assert_eq!(payload.as_str(), armor);
        Ok(())
    }

    #[test]
    fn stored_secret_record_uses_disk_field_names() -> anyhow::Result<()> {
        let record = StoredSecretRecord {
            key: SecretId::from_vault_record("secret_abcdefghijk"),
            secret_type: RecordTypeDeclaration::Secret(SecretType::ApiKey),
            value: StoredRecordPayload::from("ciphertext".to_owned()),
        };

        let encoded = serde_json::to_value(&record)?;
        assert!(encoded.get("id").is_some());
        assert!(encoded.get("type").is_some());
        assert!(encoded.get("data").is_some());

        let decoded: StoredSecretRecord = serde_json::from_value(encoded)?;
        let current = decoded.curr();
        assert_eq!(current, record);
        assert_eq!(
            StoredSecretRecord::try_from(crate::VaultMetaRecord::try_from(&current)?)?,
            record
        );

        let auth_row = StoredSecretRecord {
            key: SecretId::from_vault_record("0123456789abcdef"),
            secret_type: RecordTypeDeclaration::Undeclared,
            value: StoredRecordPayload::from("{}".to_owned()),
        };
        let encoded_auth_row = serde_json::to_value(&auth_row)?;
        assert!(encoded_auth_row.get("type").is_none());
        assert_eq!(
            serde_json::from_value::<StoredSecretRecord>(encoded_auth_row)?.curr(),
            auth_row
        );
        let explicit_null =
            serde_json::json!({"id": "0123456789abcdef", "type": null, "data": "{}"});
        assert_eq!(
            serde_json::from_value::<StoredSecretRecord>(explicit_null)?,
            auth_row
        );
        let unknown_type =
            serde_json::json!({"id": "0123456789abcdef", "type": "unknown", "data": "{}"});
        assert!(serde_json::from_value::<StoredSecretRecord>(unknown_type).is_err());
        Ok(())
    }
}
