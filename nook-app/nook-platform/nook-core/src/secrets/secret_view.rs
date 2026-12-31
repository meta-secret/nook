//! Display and search helpers for vault secrets — shared by WASM, mobile, and CLI.

use crate::errors::SecretPayloadError;
use crate::vault_wire::SecretPayloadYaml;
use crate::{
    AddressFields, AddressSecret, CreditCardFields, DomesticAccountFields, DomesticAccountSecret,
    IdentityDocumentFields, IdentityDocumentSecret, InternationalAccountFields,
    InternationalAccountSecret, PersonFields, PersonSecret, ValidationError,
};
use crate::{
    ApiKeySecret, AuthenticatorSecret, CreditCardSecret, FileAttachmentByteCount, LoginSecret,
    SecretId, SecretRecord, SecretValue, SecureNoteSecret, SeedPhraseSecret,
};
use serde::{Deserialize, Serialize};
use std::fmt;
use url::Url;

mod login_website_host;
mod secret_presentation;
pub use login_website_host::{LoginHostMatch, LoginWebsiteHost};
pub use secret_presentation::{
    AuthenticatorGroupKeyRequest, LoginHostMatchRequest, SecretGroupKey, WebsiteHost,
    WebsiteHostError,
};
mod focused_login_fill;
mod passkey_details;
mod personal_data_forms;
mod personal_data_items;
mod personal_data_view;
mod personal_fill;
mod secret_record_presentation;
pub use focused_login_fill::{
    CredentialKind, FocusedLoginFillCredential, FocusedLoginFillError, FocusedLoginFillOrigin,
    FocusedLoginFillProjection,
};
pub use passkey_details::{
    PasskeyBackupStatus, PasskeyDetails, PasskeyDiscoverability, PasskeyKeyAlgorithm,
    PasskeyPublicKeyFingerprint,
};
pub use personal_data_forms::{
    AddressSecretForm, DomesticAccountSecretForm, IdentityDocumentSecretForm,
    InternationalAccountSecretForm, PersonSecretForm,
};
pub use personal_data_items::{
    AddressListItem, DomesticAccountListItem, IdentityDocumentListItem,
    InternationalAccountListItem, PersonListItem,
};
pub use personal_data_view::{
    AddressView, DomesticAccountView, IdentityDocumentView, InternationalAccountView, PersonView,
    PersonalDataView,
};
pub use personal_fill::{
    PersonalFieldGroup, PersonalFieldKind, PersonalFillError, PersonalFillProjection,
    PersonalFillRecordType, PersonalFillValue, PersonalFillValues,
};

/// Number of words exposed by a seed-phrase list projection.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct SeedPhraseWordCount(usize);

impl From<usize> for SeedPhraseWordCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<SeedPhraseWordCount> for usize {
    fn from(value: SeedPhraseWordCount) -> Self {
        value.0
    }
}

/// Number of backup codes exposed by an authenticator list projection.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct AuthenticatorBackupCodeCount(usize);

impl From<usize> for AuthenticatorBackupCodeCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<AuthenticatorBackupCodeCount> for usize {
    fn from(value: AuthenticatorBackupCodeCount) -> Self {
        value.0
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum SecretListItemData {
    Login {
        website_url: String,
        username: String,
    },
    ApiKey {
        website_url: String,
        expires_at: String,
    },
    SeedPhrase {
        name: String,
        word_count: SeedPhraseWordCount,
    },
    SecureNote {
        title: String,
    },
    Passkey {
        rp_id: String,
        rp_name: String,
        user_name: String,
        user_display_name: String,
    },
    Authenticator {
        issuer: String,
        account: String,
        website_url: String,
        backup_code_count: AuthenticatorBackupCodeCount,
    },
    CreditCard {
        title: String,
        cardholder_name: String,
        last4: String,
        expiration_month: String,
        expiration_year: String,
    },
    FileAttachment {
        title: String,
        file_name: String,
        mime_type: String,
        size_bytes: FileAttachmentByteCount,
    },
    Person(PersonListItem),
    Address(AddressListItem),
    IdentityDocument(IdentityDocumentListItem),
    InternationalAccount(InternationalAccountListItem),
    DomesticAccount(DomesticAccountListItem),
}

impl fmt::Debug for SecretListItemData {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretListItemData([REDACTED])")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecretListItem {
    pub id: SecretId,
    pub data: SecretListItemData,
}

#[derive(Clone, PartialEq, Eq, zeroize::ZeroizeOnDrop)]
pub struct LoginSecretForm {
    pub website_url: String,
    pub username: String,
    pub password: String,
    pub notes: String,
}

impl fmt::Debug for LoginSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LoginSecretForm([REDACTED])")
    }
}

#[derive(Clone, PartialEq, Eq, zeroize::ZeroizeOnDrop)]
pub struct ApiKeySecretForm {
    pub website_url: String,
    pub key: String,
    pub expires_at: String,
}

impl fmt::Debug for ApiKeySecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ApiKeySecretForm([REDACTED])")
    }
}

#[derive(Clone, PartialEq, Eq, zeroize::ZeroizeOnDrop)]
pub struct SeedPhraseSecretForm {
    pub name: String,
    pub seed: String,
}

impl fmt::Debug for SeedPhraseSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SeedPhraseSecretForm([REDACTED])")
    }
}

#[derive(Clone, PartialEq, Eq, zeroize::ZeroizeOnDrop)]
pub struct SecureNoteSecretForm {
    pub title: String,
    pub note: String,
}

impl fmt::Debug for SecureNoteSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecureNoteSecretForm([REDACTED])")
    }
}

#[derive(Clone, PartialEq, Eq, zeroize::ZeroizeOnDrop)]
pub struct AuthenticatorSecretForm {
    pub issuer: String,
    pub account: String,
    pub website_url: String,
    pub totp_secret: String,
    pub algorithm: String,
    pub digits: String,
    pub period: String,
    pub backup_codes: String,
}

impl fmt::Debug for AuthenticatorSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AuthenticatorSecretForm([REDACTED])")
    }
}

#[derive(Clone, PartialEq, Eq, zeroize::ZeroizeOnDrop)]
pub struct CreditCardSecretForm {
    pub title: String,
    pub cardholder_name: String,
    pub number: String,
    pub expiration_month: String,
    pub expiration_year: String,
    pub cvv: String,
    pub notes: String,
}

impl fmt::Debug for CreditCardSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CreditCardSecretForm([REDACTED])")
    }
}

#[derive(Clone, PartialEq, Eq, zeroize::ZeroizeOnDrop)]
pub struct FileAttachmentSecretForm {
    pub title: String,
    pub file_name: String,
    pub mime_type: String,
    pub size_bytes: FileAttachmentByteCount,
    pub content_base64: String,
}

impl fmt::Debug for FileAttachmentSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FileAttachmentSecretForm([REDACTED])")
    }
}

/// Secret creation input with variant-specific fields.
///
/// A host must choose exactly one secret kind instead of populating a flat bag
/// containing fields for every supported secret type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretFormFields {
    Login(LoginSecretForm),
    ApiKey(ApiKeySecretForm),
    SeedPhrase(SeedPhraseSecretForm),
    SecureNote(SecureNoteSecretForm),
    Authenticator(AuthenticatorSecretForm),
    CreditCard(CreditCardSecretForm),
    FileAttachment(FileAttachmentSecretForm),
    Person(PersonSecretForm),
    Address(AddressSecretForm),
    IdentityDocument(IdentityDocumentSecretForm),
    InternationalAccount(InternationalAccountSecretForm),
    DomesticAccount(DomesticAccountSecretForm),
}

impl From<&SecretFormFields> for nook_auth2::SecretTypeV1 {
    fn from(form: &SecretFormFields) -> Self {
        match form {
            SecretFormFields::Login(_) => Self::Login,
            SecretFormFields::ApiKey(_) => Self::ApiKey,
            SecretFormFields::SeedPhrase(_) => Self::SeedPhrase,
            SecretFormFields::SecureNote(_) => Self::SecureNote,
            SecretFormFields::Authenticator(_) => Self::Authenticator,
            SecretFormFields::CreditCard(_) => Self::CreditCard,
            SecretFormFields::FileAttachment(_) => Self::FileAttachment,
            SecretFormFields::Person(_) => Self::Person,
            SecretFormFields::Address(_) => Self::Address,
            SecretFormFields::IdentityDocument(_) => Self::IdentityDocument,
            SecretFormFields::InternationalAccount(_) => Self::InternationalAccount,
            SecretFormFields::DomesticAccount(_) => Self::DomesticAccount,
        }
    }
}

/// Build a validated YAML payload from variant-specific form input.
impl TryFrom<&SecretFormFields> for SecretPayloadYaml {
    type Error = SecretPayloadError;

    fn try_from(fields: &SecretFormFields) -> Result<Self, Self::Error> {
        let value = match fields {
            SecretFormFields::Login(fields) => SecretValue::Login(LoginSecret {
                website_url: fields.website_url.clone(),
                username: fields.username.clone(),
                password: fields.password.clone(),
                notes: fields.notes.clone(),
            }),
            SecretFormFields::ApiKey(fields) => SecretValue::ApiKey(ApiKeySecret {
                website_url: fields.website_url.clone(),
                key: fields.key.clone(),
                expires_at: fields.expires_at.clone(),
            }),
            SecretFormFields::SeedPhrase(fields) => {
                SeedPhraseSecret::validate_bip39_mnemonic(&fields.seed)?;
                SecretValue::SeedPhrase(SeedPhraseSecret {
                    name: fields.name.clone(),
                    seed: fields.seed.clone(),
                })
            }
            SecretFormFields::SecureNote(fields) => {
                if fields.note.trim().is_empty() {
                    return Err(ValidationError::SecretDataRequired.into());
                }
                SecretValue::SecureNote(SecureNoteSecret {
                    title: fields.title.clone(),
                    note: fields.note.clone(),
                })
            }
            SecretFormFields::Authenticator(fields) => {
                let value = AuthenticatorSecret::from_form_fields(
                    &fields.issuer,
                    &fields.account,
                    &fields.totp_secret,
                    &fields.algorithm,
                    &fields.digits,
                    &fields.period,
                    &fields.backup_codes,
                    &fields.website_url,
                )?;
                SecretValue::Authenticator(value)
            }
            SecretFormFields::CreditCard(fields) => {
                let value = CreditCardSecret::try_from(CreditCardFields {
                    title: &fields.title,
                    cardholder_name: &fields.cardholder_name,
                    number: &fields.number,
                    expiration_month: &fields.expiration_month,
                    expiration_year: &fields.expiration_year,
                    cvv: &fields.cvv,
                    notes: &fields.notes,
                })?;
                SecretValue::CreditCard(value)
            }
            SecretFormFields::FileAttachment(fields) => {
                let title = if fields.title.trim().is_empty() {
                    fields.file_name.clone()
                } else {
                    fields.title.clone()
                };
                let value = crate::FileAttachmentSecret {
                    title,
                    file_name: fields.file_name.clone(),
                    mime_type: if fields.mime_type.trim().is_empty() {
                        "application/octet-stream".to_owned()
                    } else {
                        fields.mime_type.clone()
                    },
                    size_bytes: fields.size_bytes,
                    content_base64: fields.content_base64.clone(),
                };
                SecretValue::FileAttachment(value)
            }
            SecretFormFields::Person(form) => {
                SecretValue::Person(PersonSecret::try_from(PersonFields::from(form))?)
            }
            SecretFormFields::Address(form) => {
                SecretValue::Address(AddressSecret::try_from(AddressFields::from(form))?)
            }
            SecretFormFields::IdentityDocument(form) => SecretValue::IdentityDocument(
                IdentityDocumentSecret::try_from(IdentityDocumentFields::from(form))?,
            ),
            SecretFormFields::InternationalAccount(form) => SecretValue::InternationalAccount(
                InternationalAccountSecret::try_from(InternationalAccountFields::from(form))?,
            ),
            SecretFormFields::DomesticAccount(form) => SecretValue::DomesticAccount(
                DomesticAccountSecret::try_from(DomesticAccountFields::from(form))?,
            ),
        };
        Self::try_from(&value)
    }
}

#[cfg(test)]
#[allow(clippy::unnecessary_wraps)]
mod tests {
    use crate::ValidationError;
    use crate::errors::SecretPayloadError;
    use base64::Engine as Base64Engine;

    use super::*;
    use crate::{SecretId, SecretType};
    use base64::engine::general_purpose;

    impl From<SecretValue> for SecretRecord {
        fn from(data: SecretValue) -> Self {
            Self {
                id: SecretId::from_vault_record("secret_personal"),
                secret_type: SecretType::from(&data),
                data,
            }
        }
    }

    #[test]
    fn build_secret_yaml_from_credit_card_form_validates_number() -> anyhow::Result<()> {
        let yaml =
            SecretPayloadYaml::try_from(&SecretFormFields::CreditCard(CreditCardSecretForm {
                title: "Debit".to_owned(),
                cardholder_name: String::new(),
                number: "4111111111111111".to_owned(),
                expiration_month: String::new(),
                expiration_year: String::new(),
                cvv: String::new(),
                notes: String::new(),
            }))?;
        let value = SecretValue::from_yaml(SecretType::CreditCard, &yaml)?;
        let SecretValue::CreditCard(card) = value else {
            panic!("expected credit card");
        };
        assert_eq!(card.number, "4111111111111111");

        let err =
            SecretPayloadYaml::try_from(&SecretFormFields::CreditCard(CreditCardSecretForm {
                title: "Bad".to_owned(),
                cardholder_name: String::new(),
                number: "4111111111111112".to_owned(),
                expiration_month: String::new(),
                expiration_year: String::new(),
                cvv: String::new(),
                notes: String::new(),
            }));
        assert!(err.is_err());
        Ok(())
    }

    #[test]
    fn build_secret_yaml_from_secure_note_form_requires_content() {
        let result =
            SecretPayloadYaml::try_from(&SecretFormFields::SecureNote(SecureNoteSecretForm {
                title: "Empty note".to_owned(),
                note: " \n\t ".to_owned(),
            }));

        assert!(matches!(
            result,
            Err(SecretPayloadError::Validation(
                ValidationError::SecretDataRequired
            ))
        ));
    }

    #[test]
    fn build_secret_yaml_round_trips_login_fields() -> anyhow::Result<()> {
        let fields = SecretFormFields::Login(LoginSecretForm {
            website_url: "https://example.com".to_owned(),
            username: "bob".to_owned(),
            password: "pw".to_owned(),
            notes: "note".to_owned(),
        });
        let diagnostic = format!("{fields:?}");
        assert!(!diagnostic.contains("bob"));
        assert!(!diagnostic.contains("pw"));
        assert!(diagnostic.contains("[REDACTED]"));
        let yaml = SecretPayloadYaml::try_from(&fields)?;
        let parsed = SecretValue::from_yaml(SecretType::Login, &yaml)?;
        match parsed {
            SecretValue::Login(value) => {
                assert_eq!(value.username, "bob");
                assert_eq!(value.password, "pw");
            }
            _ => panic!("expected login"),
        }
        Ok(())
    }

    #[test]
    fn build_secret_yaml_round_trips_api_key_from_flat_form() -> anyhow::Result<()> {
        let fields = SecretFormFields::ApiKey(ApiKeySecretForm {
            website_url: "https://api.example.com".to_owned(),
            key: "tok123".to_owned(),
            expires_at: "2030-01-01".to_owned(),
        });
        let yaml = SecretPayloadYaml::try_from(&fields)?;
        let parsed = SecretValue::from_yaml(SecretType::ApiKey, &yaml)?;
        match parsed {
            SecretValue::ApiKey(value) => {
                assert_eq!(value.website_url, "https://api.example.com");
                assert_eq!(value.key, "tok123");
                assert_eq!(value.expires_at, "2030-01-01");
            }
            _ => panic!("expected api key"),
        }
        Ok(())
    }

    #[test]
    fn build_secret_yaml_validates_seed_phrase() {
        let fields = SecretFormFields::SeedPhrase(SeedPhraseSecretForm {
            name: "Main".to_owned(),
            seed: "invalid phrase".to_owned(),
        });
        assert!(SecretPayloadYaml::try_from(&fields).is_err());
    }

    #[test]
    fn build_secret_yaml_accepts_authenticator_uri() -> anyhow::Result<()> {
        let fields = SecretFormFields::Authenticator(AuthenticatorSecretForm {
            issuer: String::new(),
            account: String::new(),
            website_url: String::new(),
            totp_secret: "otpauth://totp/Example:alice?secret=JBSWY3DPEHPK3PXP&issuer=Example"
                .to_owned(),
            algorithm: String::new(),
            digits: String::new(),
            period: String::new(),
            backup_codes: "one\ntwo".to_owned(),
        });
        let yaml = SecretPayloadYaml::try_from(&fields)?;
        let parsed = SecretValue::from_yaml(SecretType::Authenticator, &yaml)?;
        match parsed {
            SecretValue::Authenticator(value) => {
                assert_eq!(value.issuer, "Example");
                assert_eq!(value.account, "alice");
                assert_eq!(value.backup_codes, ["one", "two"]);
            }
            _ => panic!("expected authenticator"),
        }
        Ok(())
    }
    #[test]
    fn build_secret_yaml_round_trips_file_attachment_and_hides_content_in_list()
    -> anyhow::Result<()> {
        let content = Base64Engine::encode(&general_purpose::STANDARD, b"secret-bytes");
        let fields = SecretFormFields::FileAttachment(FileAttachmentSecretForm {
            title: String::new(),
            file_name: "notes.txt".to_owned(),
            mime_type: "text/plain".to_owned(),
            size_bytes: 12_u64.into(),
            content_base64: content,
        });
        let yaml = SecretPayloadYaml::try_from(&fields)?;
        let parsed = SecretValue::from_yaml(SecretType::FileAttachment, &yaml)?;
        let SecretValue::FileAttachment(value) = parsed else {
            panic!("expected file attachment");
        };
        assert_eq!(value.title, "notes.txt");
        assert_eq!(value.file_name, "notes.txt");
        assert_eq!(u64::from(value.size_bytes), 12);

        let record = SecretRecord {
            id: SecretId::from_vault_record("secret_file"),
            secret_type: SecretType::FileAttachment,
            data: SecretValue::FileAttachment(value),
        };
        let item = SecretListItem::from(&record);
        assert_eq!(SecretType::from(&item), SecretType::FileAttachment);
        assert_eq!(item.summary(), "notes.txt");
        assert_eq!(
            item.data,
            SecretListItemData::FileAttachment {
                title: "notes.txt".to_owned(),
                file_name: "notes.txt".to_owned(),
                mime_type: "text/plain".to_owned(),
                size_bytes: 12_u64.into(),
            }
        );
        assert!(!format!("{item:?}").contains("secret-bytes"));
        Ok(())
    }
}
