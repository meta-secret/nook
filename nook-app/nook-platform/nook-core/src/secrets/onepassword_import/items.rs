#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Ordered vault item conversion and dynamic field interpretation.
mod personal;
mod sections;
mod values;

use super::{OnePasswordImportError, OnePasswordImportPlan};
use crate::secrets::import_support::{
    ImportCardSelection, ImportItemDisposition, ImportMetadata, ImportMetadataEntry,
    ImportSkipReason, ImportText, ImportedCardExpiry, SourceLabelMetadata, YearMonthExpiry,
};
use crate::{LoginSecret, SecretValue, SecureNoteSecret};
use sections::{
    CardFieldRole, FieldLabel, LoginFieldRole, MetadataPolicy, SectionCredential, SectionMetadata,
    SectionRole,
};
use serde::Deserialize;
use serde_json::Value;
use std::{iter, mem};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};
// The 1PUX category is a string identifier even when all its digits
// happen to be numeric. Unknown categories retain skip accounting.
#[derive(Debug, Clone, Copy, Deserialize, strum::EnumString)]
#[serde(from = "String")]
enum OnePasswordCategory {
    #[strum(serialize = "001")]
    Login,
    #[strum(serialize = "002")]
    CreditCard,
    #[strum(serialize = "003")]
    SecureNote,
    #[strum(serialize = "004")]
    Identity,
    #[strum(serialize = "005")]
    Password,
    #[strum(serialize = "101")]
    BankAccount,
    #[strum(serialize = "103")]
    DriverLicense,
    #[strum(serialize = "105")]
    Membership,
    #[strum(serialize = "106")]
    Passport,
    #[strum(serialize = "108")]
    SocialSecurity,
    #[strum(disabled)]
    Unsupported,
}

impl From<String> for OnePasswordCategory {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Unsupported)
    }
}

#[derive(Default, Deserialize)]
#[serde(from = "String")]
enum OnePasswordState {
    Archived,
    #[default]
    Other,
}

impl From<String> for OnePasswordState {
    fn from(state: String) -> Self {
        if state.eq_ignore_ascii_case("archived") {
            Self::Archived
        } else {
            Self::Other
        }
    }
}

#[derive(Deserialize)]
pub(super) struct ExportData {
    accounts: Vec<OnePasswordAccount>,
}

#[derive(Deserialize)]
struct OnePasswordAccount {
    vaults: Vec<OnePasswordVault>,
}

#[derive(Deserialize)]
struct OnePasswordVault {
    #[serde(default)]
    attrs: OnePasswordVaultAttrs,
    #[serde(default)]
    items: Vec<OnePasswordItemEnvelope>,
}

#[derive(Default, Deserialize)]
struct OnePasswordVaultAttrs {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OnePasswordItemEnvelope {
    Direct(OnePasswordItem),
    Wrapped { item: OnePasswordItem },
}

impl From<OnePasswordItemEnvelope> for OnePasswordItem {
    fn from(envelope: OnePasswordItemEnvelope) -> Self {
        match envelope {
            OnePasswordItemEnvelope::Direct(item) | OnePasswordItemEnvelope::Wrapped { item } => {
                item
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OnePasswordItem {
    #[serde(default)]
    state: OnePasswordState,
    category_uuid: OnePasswordCategory,
    #[serde(default)]
    details: OnePasswordDetails,
    #[serde(default)]
    overview: OnePasswordOverview,
}

#[derive(Default, Deserialize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
struct OnePasswordDetails {
    #[serde(default)]
    #[zeroize(skip)]
    login_fields: Vec<OnePasswordLoginField>,
    #[serde(default)]
    notes_plain: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    #[zeroize(skip)]
    sections: Vec<OnePasswordSection>,
}

#[derive(Deserialize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
struct OnePasswordLoginField {
    #[serde(default)]
    value: String,
    #[serde(default)]
    #[zeroize(skip)]
    name: FieldLabel,
    #[serde(default, alias = "type")]
    #[zeroize(skip)]
    field_type: OnePasswordFieldType,
    #[serde(default)]
    #[zeroize(skip)]
    designation: OnePasswordDesignation,
}

#[derive(Deserialize, ZeroizeOnDrop)]
struct OnePasswordSection {
    #[serde(default)]
    title: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    #[zeroize(skip)]
    fields: Vec<OnePasswordField>,
}

#[derive(Deserialize)]
struct ExportedSectionField {
    #[serde(default)]
    title: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    value: Value,
}

#[derive(Deserialize)]
#[serde(from = "ExportedSectionField")]
struct OnePasswordField {
    title: String,
    id: String,
    label: FieldLabel,
    value: Value,
}

impl From<ExportedSectionField> for OnePasswordField {
    fn from(field: ExportedSectionField) -> Self {
        let label = match field.title.trim() {
            "" => FieldLabel::from(field.id.trim()),
            title => FieldLabel::from(title),
        };
        Self {
            title: field.title,
            id: field.id,
            label,
            value: field.value,
        }
    }
}

#[derive(Default, Deserialize)]
struct OnePasswordOverview {
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    urls: Vec<OnePasswordUrl>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct OnePasswordUrl {
    #[serde(default)]
    label: String,
    #[serde(default)]
    url: String,
}

impl Drop for OnePasswordField {
    fn drop(&mut self) {
        self.title.zeroize();
        self.id.zeroize();
        Self::clear_text(&mut self.value);
    }
}

impl OnePasswordField {
    // 1PUX fields may nest concealed text inside compound values.
    fn clear_text(value: &mut Value) {
        match value {
            Value::String(text) => text.zeroize(),
            Value::Array(values) => values.iter_mut().for_each(Self::clear_text),
            Value::Object(fields) => fields.values_mut().for_each(Self::clear_text),
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
}

struct OnePasswordNotes<'a> {
    notes: &'a mut String,
}
impl OnePasswordNotes<'_> {
    fn append(self, metadata: impl IntoIterator<Item = ImportMetadataEntry>) {
        ImportMetadata {
            heading: "1Password",
            entries: iter::once(ImportMetadataEntry {
                key: "format".to_owned().into(),
                value: "1PUX".to_owned().into(),
            })
            .chain(metadata),
        }
        .append_to(self.notes);
    }
}
struct OnePasswordMetadataRequest<'a> {
    primary_url: &'a str,
    sections: SectionMetadata,
}
struct OnePasswordVaultItem<'a> {
    item: OnePasswordItem,
    vault_name: &'a str,
}
impl OnePasswordVaultItem<'_> {
    fn metadata(&self, request: OnePasswordMetadataRequest<'_>) -> Vec<ImportMetadataEntry> {
        let primary_url = request.primary_url;
        let item = &self.item;
        let vault_name = self.vault_name;
        let mut metadata = Vec::new();
        if !vault_name.trim().is_empty() {
            metadata.push(ImportMetadataEntry {
                key: "vault".to_owned().into(),
                value: vault_name.trim().to_owned().into(),
            });
        }
        if let OnePasswordState::Archived = item.state {
            metadata.push(ImportMetadataEntry {
                key: "state".to_owned().into(),
                value: "archived".to_owned().into(),
            });
        }
        if !item.overview.tags.is_empty() {
            metadata.push(ImportMetadataEntry {
                key: "tags".to_owned().into(),
                value: item.overview.tags.join(", ").into(),
            });
        }
        metadata.extend(
            item.overview
                .urls
                .iter()
                .filter(|entry| !entry.url.trim().is_empty() && entry.url.trim() != primary_url)
                .enumerate()
                .map(|(index, entry)| {
                    let label = if entry.label.trim().is_empty() {
                        format!("url[{}]", index + 2)
                    } else {
                        format!("url.{}", entry.label.trim())
                    };
                    ImportMetadataEntry {
                        key: label.into(),
                        value: entry.url.trim().to_owned().into(),
                    }
                }),
        );
        metadata.extend(request.sections.entries);
        metadata
    }
}
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(from = "String")]
enum OnePasswordFieldType {
    Password,
    #[default]
    Other,
}

impl From<String> for OnePasswordFieldType {
    fn from(field: String) -> Self {
        if field.eq_ignore_ascii_case("P") {
            Self::Password
        } else {
            Self::Other
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(from = "String")]
enum OnePasswordDesignation {
    Credential(LoginFieldRole),
    #[default]
    Other,
}

impl From<String> for OnePasswordDesignation {
    fn from(designation: String) -> Self {
        designation.parse().map_or(Self::Other, Self::Credential)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, derive_more::From)]
struct LoginFieldIndex(usize);

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoginSource {
    LoginField(LoginFieldIndex),
    SectionFields,
    ItemPassword,
}

struct LoginSources {
    username: LoginSource,
    password: LoginSource,
}

impl OnePasswordItem {
    fn credential_source(&self, kind: LoginFieldRole) -> LoginSource {
        let fields = &self.details.login_fields;
        let Some((index, field)) = fields
            .iter()
            .enumerate()
            .find(|(_, field)| field.designation == OnePasswordDesignation::Credential(kind))
            .or_else(|| {
                fields.iter().enumerate().find(|(_, field)| {
                    field.name == FieldLabel::Credential(SectionRole::Login(kind))
                        || (kind == LoginFieldRole::Password
                            && matches!(field.field_type, OnePasswordFieldType::Password))
                })
            })
        else {
            return LoginSource::SectionFields;
        };
        match field.value.len() {
            0 => LoginSource::SectionFields,
            _ => LoginSource::LoginField(index.into()),
        }
    }

    fn primary_url(&self) -> String {
        if !self.overview.url.trim().is_empty() {
            return self.overview.url.trim().to_owned();
        }
        self.overview
            .urls
            .iter()
            .find(|entry| !entry.url.trim().is_empty())
            .map_or_else(
                || self.overview.title.trim().to_owned(),
                |entry| entry.url.trim().to_owned(),
            )
    }
}
impl OnePasswordVaultItem<'_> {
    fn login(mut self) -> SecretValue {
        let sources = LoginSources {
            username: self.item.credential_source(LoginFieldRole::Username),
            password: match self.item.details.password.len() {
                0 => self.item.credential_source(LoginFieldRole::Password),
                _ => LoginSource::ItemPassword,
            },
        };
        let mut sections = mem::take(&mut self.item.details.sections);
        let mut select_section = |role| {
            let source = match role {
                LoginFieldRole::Username => sources.username,
                LoginFieldRole::Password => sources.password,
            };
            match source {
                LoginSource::SectionFields => SectionRole::Login(role).credential(&mut sections),
                LoginSource::LoginField(_) | LoginSource::ItemPassword => SectionCredential::Absent,
            }
        };
        let username = select_section(LoginFieldRole::Username);
        let password = select_section(LoginFieldRole::Password);
        let website_url = self.item.primary_url();
        let metadata = self.metadata(OnePasswordMetadataRequest {
            primary_url: &website_url,
            sections: MetadataPolicy::OmitCredentials.collect(sections),
        });
        let metadata = SourceLabelMetadata {
            key: "title",
            label: &self.item.overview.title,
            website_url: &website_url,
        }
        .prepend_to(metadata);
        let details = &mut self.item.details;
        OnePasswordNotes {
            notes: &mut details.notes_plain,
        }
        .append(metadata);

        let mut selected_username = Zeroizing::new(String::new());
        for (index, field) in details.login_fields.iter_mut().enumerate() {
            let source = LoginSource::LoginField(index.into());
            match sources {
                LoginSources { username, password } if username == source && password == source => {
                    // Only a field selected for both roles needs two owned copies.
                    details.password.clone_from(&field.value);
                    mem::swap(&mut *selected_username, &mut field.value);
                }
                LoginSources { username, .. } if username == source => {
                    mem::swap(&mut *selected_username, &mut field.value);
                }
                LoginSources { password, .. } if password == source => {
                    mem::swap(&mut details.password, &mut field.value);
                }
                LoginSources { .. } => {}
            }
        }
        let login = LoginSecret {
            website_url,
            username: mem::take(&mut *selected_username),
            password: mem::take(&mut details.password),
            notes: mem::take(&mut details.notes_plain),
        };
        let login = match username {
            SectionCredential::Present(text) => text.apply_username(login),
            SectionCredential::Absent
            | SectionCredential::Blank
            | SectionCredential::Unsupported => login,
        };
        let login = match password {
            SectionCredential::Present(text) => text.apply_password(login),
            SectionCredential::Absent
            | SectionCredential::Blank
            | SectionCredential::Unsupported => login,
        };
        SecretValue::Login(login)
    }

    fn secure_note(mut self) -> SecretValue {
        let sections = mem::take(&mut self.item.details.sections);
        let metadata = self.metadata(OnePasswordMetadataRequest {
            primary_url: "",
            sections: MetadataPolicy::AllFields.collect(sections),
        });
        let title = self.item.overview.title.trim().to_owned();
        OnePasswordNotes {
            notes: &mut self.item.details.notes_plain,
        }
        .append(metadata);
        SecretValue::SecureNote(SecureNoteSecret {
            title,
            note: mem::take(&mut self.item.details.notes_plain),
        })
    }

    fn credit_card(mut self) -> ImportItemDisposition {
        let mut sections = mem::take(&mut self.item.details.sections);
        let number = match SectionRole::Card(CardFieldRole::Number).credential(&mut sections) {
            SectionCredential::Present(number) => number,
            SectionCredential::Absent
            | SectionCredential::Blank
            | SectionCredential::Unsupported => {
                return ImportItemDisposition::Skipped(ImportSkipReason::InvalidCard);
            }
        };
        let mut optional = |role| match SectionRole::Card(role).credential(&mut sections) {
            SectionCredential::Present(text) => ImportText::Present(text),
            SectionCredential::Absent
            | SectionCredential::Blank
            | SectionCredential::Unsupported => ImportText::Blank,
        };
        let cardholder = optional(CardFieldRole::Cardholder);
        let expiration =
            ImportedCardExpiry::from(YearMonthExpiry::from(optional(CardFieldRole::Expiry)));
        let cvv = optional(CardFieldRole::Cvv);
        let metadata = self.metadata(OnePasswordMetadataRequest {
            primary_url: "",
            sections: MetadataPolicy::OmitCredentials.collect(sections),
        });
        let mut notes = Zeroizing::new(mem::take(&mut self.item.details.notes_plain));
        OnePasswordNotes { notes: &mut notes }.append(metadata);
        number.import_card(ImportCardSelection {
            title: self.item.overview.title.trim(),
            cardholder,
            expiration,
            cvv,
            notes: &notes,
        })
    }
}

impl From<OnePasswordVaultItem<'_>> for ImportItemDisposition {
    fn from(entry: OnePasswordVaultItem<'_>) -> Self {
        let item = &entry.item;

        match item.category_uuid {
            OnePasswordCategory::Login | OnePasswordCategory::Password => {
                Self::Imported(entry.login())
            }
            OnePasswordCategory::SecureNote => Self::Imported(entry.secure_note()),
            OnePasswordCategory::CreditCard => entry.credit_card(),
            OnePasswordCategory::Identity => entry.identity(),
            OnePasswordCategory::Passport => entry.passport(),
            OnePasswordCategory::DriverLicense => entry.driver_license(),
            OnePasswordCategory::BankAccount => entry.bank_account(),
            OnePasswordCategory::SocialSecurity => entry.social_security(),
            OnePasswordCategory::Membership => entry.membership(),
            OnePasswordCategory::Unsupported => Self::Skipped(ImportSkipReason::UnsupportedKind),
        }
    }
}
impl TryFrom<&str> for ExportData {
    type Error = OnePasswordImportError;

    fn try_from(json: &str) -> Result<Self, Self::Error> {
        serde_json::from_str(json)
            .map_err(|error| OnePasswordImportError::InvalidData(error.into()))
    }
}

impl ExportData {
    #[must_use]
    pub(super) fn plan(self) -> OnePasswordImportPlan {
        let mut source_count = 0;
        let mut skipped_unsupported = 0;
        let mut items = Vec::new();
        for account in self.accounts {
            for vault in account.vaults {
                let vault_name = vault.attrs.name;
                source_count += vault.items.len();
                for item in vault.items {
                    let item = OnePasswordItem::from(item);
                    skipped_unsupported += ImportItemDisposition::from(OnePasswordVaultItem {
                        item,
                        vault_name: &vault_name,
                    })
                    .append(&mut items);
                }
            }
        }
        OnePasswordImportPlan {
            items,
            source_count: source_count.into(),
            skipped_unsupported: skipped_unsupported.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ImportedCardExpiry;
    use super::{ExportData, ImportText, OnePasswordCategory, YearMonthExpiry};
    use crate::{CreditCardSecret, LoginSecret, SecretValue};

    #[test]
    fn category_codes_require_the_original_string_shape() -> serde_json::Result<()> {
        assert!(matches!(
            serde_json::from_str::<OnePasswordCategory>(r#""001""#)?,
            OnePasswordCategory::Login
        ));
        assert!(matches!(
            serde_json::from_str::<OnePasswordCategory>(r#""1""#)?,
            OnePasswordCategory::Unsupported
        ));
        for malformed in ["1", "null", r#"{"001":null}"#] {
            assert!(serde_json::from_str::<OnePasswordCategory>(malformed).is_err());
        }
        Ok(())
    }

    #[test]
    fn first_excluded_credentials_are_final_for_logins_and_cards() -> anyhow::Result<()> {
        let data = r#"{"accounts":[{"vaults":[{"items":[
            {"categoryUuid":"001","details":{"sections":[{"fields":[
                {"title":"email","value":" "},{"id":"username","value":"later"},
                {"title":"PASSWORD","value":null},{"id":"password","value":"later"},
                {"title":"Extra","value":"  kept  "}
            ]}]}},
            {"categoryUuid":"002","overview":{"title":"Skipped"},"details":{"sections":[{"fields":[
                {"title":"number","value":" "},{"id":"ccnum","value":"4111111111111111"}
            ]}]}},
            {"categoryUuid":"002","overview":{"title":"Kept"},"details":{"sections":[{"fields":[
                {"id":"ccnum","value":"4111111111111111"},
                {"title":"cvc","value":null},{"title":"cvv","value":"123"}
            ]}]}}
        ]}]}]}"#;
        let plan = ExportData::try_from(data)?.plan();
        assert_eq!(plan.source_count, 3.into());
        assert_eq!(plan.skipped_unsupported, 1.into());
        assert_eq!(
            plan.items,
            [
                SecretValue::Login(LoginSecret {
                    website_url: String::new(),
                    username: String::new(),
                    password: String::new(),
                    notes: "## 1Password\n- format: 1PUX\n- Extra:   kept  ".to_owned(),
                }),
                SecretValue::CreditCard(CreditCardSecret {
                    title: "Kept".to_owned(),
                    cardholder_name: String::new(),
                    number: "4111111111111111".to_owned(),
                    expiration_month: String::new(),
                    expiration_year: String::new(),
                    cvv: String::new(),
                    notes: "## 1Password\n- format: 1PUX".to_owned(),
                })
            ]
        );
        Ok(())
    }

    #[test]
    fn explicit_password_and_designation_preserve_exact_bytes() -> anyhow::Result<()> {
        let data = r#"{"accounts":[{"vaults":[{"attrs":{"name":"Vault"},"items":[{"categoryUuid":"001","overview":{"title":"Title","url":" https://example.com "},"details":{"password":"  sécret 🔑  ","loginFields":[{"name":"username","value":"fallback"},{"designation":"USERNAME","value":"  alice  "},{"designation":"password","value":"ignored"}],"sections":[{"fields":[{"title":"Password","value":"section"},{"title":"PIN","value":"1234"}]}]}}]}]}]}"#;
        let plan = ExportData::try_from(data)?.plan();
        assert_eq!(
            plan.items,
            [SecretValue::Login(LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: "  alice  ".to_owned(),
                password: "  sécret 🔑  ".to_owned(),
                notes: "## 1Password\n- format: 1PUX\n- title: Title\n- vault: Vault\n- PIN: 1234"
                    .to_owned(),
            })]
        );
        Ok(())
    }

    #[test]
    fn empty_designated_value_uses_section_instead_of_later_login_field() -> anyhow::Result<()> {
        let data = r#"{"accounts":[{"vaults":[{"items":[{"categoryUuid":"001","details":{"loginFields":[{"designation":"username","value":""},{"name":"username","value":"later"}],"sections":[{"fields":[{"id":"username","value":"section"}]}]}}]}]}]}"#;
        let plan = ExportData::try_from(data)?.plan();
        assert_eq!(
            plan.items,
            [SecretValue::Login(LoginSecret {
                website_url: String::new(),
                username: "section".to_owned(),
                password: String::new(),
                notes: "## 1Password\n- format: 1PUX".to_owned(),
            })]
        );
        Ok(())
    }

    #[test]
    fn one_login_field_can_supply_both_selected_credentials() -> anyhow::Result<()> {
        let data = r#"{"accounts":[{"vaults":[{"items":[{"categoryUuid":"001","details":{"loginFields":[{"designation":"username","name":"password","value":"  shared  "}]}}]}]}]}"#;
        let plan = ExportData::try_from(data)?.plan();
        assert_eq!(
            plan.items,
            [SecretValue::Login(LoginSecret {
                website_url: String::new(),
                username: "  shared  ".to_owned(),
                password: "  shared  ".to_owned(),
                notes: "## 1Password\n- format: 1PUX".to_owned(),
            })]
        );
        Ok(())
    }

    #[test]
    fn expiry_keeps_six_digit_and_delimited_interpretation() {
        struct ExpiryCase<'a> {
            raw: &'a str,
            month: &'a str,
            year: &'a str,
        }
        for ExpiryCase { raw, month, year } in [
            ExpiryCase {
                raw: "203012",
                month: "12",
                year: "2030",
            },
            ExpiryCase {
                raw: " 20年30 - 12 ",
                month: "12",
                year: "2030",
            },
            ExpiryCase {
                raw: "1234567",
                month: "",
                year: "",
            },
            ExpiryCase {
                raw: "",
                month: "",
                year: "",
            },
            ExpiryCase {
                raw: "12/30",
                month: "12",
                year: "30",
            },
            ExpiryCase {
                raw: " 12 - 30 ",
                month: "12",
                year: "30",
            },
            ExpiryCase {
                raw: "invalid",
                month: "",
                year: "",
            },
        ] {
            assert!(
                ImportedCardExpiry::from(YearMonthExpiry::from(ImportText::from(raw.to_owned())))
                    .eq(&ImportedCardExpiry {
                        month: month.to_owned().into(),
                        year: year.to_owned().into()
                    }),
                "imported card expiry differs"
            );
        }
    }
}
