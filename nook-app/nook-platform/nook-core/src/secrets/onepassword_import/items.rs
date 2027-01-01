#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Ordered vault item conversion and dynamic field interpretation.
mod personal;
#[derive(Debug, PartialEq, Eq)]
enum ExportFieldExclusion {
    EmptyText,
    UnsupportedValue,
}
use super::super::import_support::{ImportMetadata, ImportMetadataEntry, SourceLabelMetadata};
use super::{OnePasswordImportError, OnePasswordImportPlan};
use crate::secrets::import_support::{
    ImportItemDisposition, ImportSkipReason, ImportedCardDetails, ImportedCardExpiry,
};
use crate::{LoginSecret, SecretValue, SecureNoteSecret};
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
    name: String,
    #[serde(default, alias = "type")]
    #[zeroize(skip)]
    field_type: OnePasswordFieldType,
    #[serde(default)]
    #[zeroize(skip)]
    designation: OnePasswordDesignation,
}

#[derive(Deserialize)]
struct OnePasswordSection {
    #[serde(default)]
    title: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    fields: Vec<OnePasswordField>,
}

#[derive(Deserialize)]
struct OnePasswordField {
    #[serde(default)]
    title: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    value: Value,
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

struct OnePasswordFieldValue<'a> {
    value: &'a Value,
}
impl OnePasswordFieldValue<'_> {
    fn text(&self) -> Result<String, ExportFieldExclusion> {
        match self.value {
            Value::Null => Err(ExportFieldExclusion::UnsupportedValue),
            Value::String(value) => {
                if value.trim().is_empty() {
                    Err(ExportFieldExclusion::EmptyText)
                } else {
                    Ok(value.clone())
                }
            }
            Value::Bool(value) => Ok(value.to_string()),
            Value::Number(value) => Ok(value.to_string()),
            Value::Array(values) => {
                let values = values
                    .iter()
                    .filter_map(|value| OnePasswordFieldValue { value }.text().ok())
                    .collect::<Vec<_>>();
                if values.is_empty() {
                    Err(ExportFieldExclusion::EmptyText)
                } else {
                    Ok(values.join(", "))
                }
            }
            Value::Object(values) => {
                const WRAPPED_VALUE_KEYS: [&str; 13] = [
                    "concealed",
                    "string",
                    "email",
                    "url",
                    "totp",
                    "oneTimePassword",
                    "phone",
                    "date",
                    "monthYear",
                    "menu",
                    "reference",
                    "address",
                    "creditCardNumber",
                ];
                WRAPPED_VALUE_KEYS
                    .iter()
                    .find_map(|key| {
                        values
                            .get(*key)
                            .and_then(|value| OnePasswordFieldValue { value }.text().ok())
                    })
                    .or_else(|| serde_json::to_string(self.value).ok())
                    .ok_or(ExportFieldExclusion::UnsupportedValue)
            }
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
impl OnePasswordField {
    fn normalized_name(&self) -> String {
        let name = if self.title.trim().is_empty() {
            self.id.trim()
        } else {
            self.title.trim()
        };
        name.to_ascii_lowercase()
    }
}
#[derive(Clone, Copy)]
enum OnePasswordMetadataPolicy {
    OmitCredentials,
    AllFields,
}
struct OnePasswordSections<'a> {
    sections: &'a [OnePasswordSection],
}
impl OnePasswordSections<'_> {
    fn metadata(&self, policy: OnePasswordMetadataPolicy) -> Vec<ImportMetadataEntry> {
        self.sections
            .iter()
            .flat_map(|section| {
                let section_name = if section.title.trim().is_empty() {
                    section.name.trim()
                } else {
                    section.title.trim()
                };
                section
                    .fields
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, field)| {
                        if matches!(policy, OnePasswordMetadataPolicy::OmitCredentials)
                            && [
                                "username",
                                "email",
                                "password",
                                "cardholder",
                                "cardholder name",
                                "name on card",
                                "number",
                                "card number",
                                "credit card number",
                                "ccnum",
                                "expiry",
                                "expires",
                                "expiration",
                                "expiry date",
                                "valid thru",
                                "cvv",
                                "cvc",
                                "security code",
                                "verification number",
                            ]
                            .contains(&field.normalized_name().as_str())
                        {
                            return None;
                        }
                        let value = OnePasswordFieldValue {
                            value: &field.value,
                        }
                        .text()
                        .ok()?;
                        let field_name = if field.title.trim().is_empty() {
                            if field.id.trim().is_empty() {
                                format!("field[{}]", index + 1)
                            } else {
                                field.id.trim().to_owned()
                            }
                        } else {
                            field.title.trim().to_owned()
                        };
                        let key = if section_name.is_empty() {
                            field_name
                        } else {
                            format!("{section_name}.{field_name}")
                        };
                        Some(ImportMetadataEntry {
                            key: key.into(),
                            value: value.into(),
                        })
                    })
            })
            .collect()
    }
    fn credential(&self, names: &[&str]) -> String {
        self.sections
            .iter()
            .flat_map(|section| section.fields.iter())
            .find(|field| names.contains(&field.normalized_name().as_str()))
            .and_then(|field| {
                OnePasswordFieldValue {
                    value: &field.value,
                }
                .text()
                .ok()
            })
            .unwrap_or_default()
    }
}
struct OnePasswordMetadataRequest<'a> {
    primary_url: &'a str,
    policy: OnePasswordMetadataPolicy,
}
struct OnePasswordVaultItem<'a> {
    item: OnePasswordItem,
    vault_name: &'a str,
}
impl OnePasswordVaultItem<'_> {
    fn metadata(&self, request: &OnePasswordMetadataRequest<'_>) -> Vec<ImportMetadataEntry> {
        let primary_url = request.primary_url;
        let policy = request.policy;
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
        metadata.extend(
            OnePasswordSections {
                sections: &item.details.sections,
            }
            .metadata(policy),
        );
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
    Credential(OnePasswordCredential),
    #[default]
    Other,
}

impl From<String> for OnePasswordDesignation {
    fn from(designation: String) -> Self {
        designation.parse().map_or(Self::Other, Self::Credential)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumString)]
#[strum(ascii_case_insensitive)]
enum OnePasswordCredential {
    Username,
    Password,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnePasswordCredentialSource {
    LoginField(usize),
    SectionFields,
    ItemPassword,
}
impl OnePasswordItem {
    fn credential_source(&self, kind: OnePasswordCredential) -> OnePasswordCredentialSource {
        let fallback_names: &[&str] = match kind {
            OnePasswordCredential::Username => &["username", "email"],
            OnePasswordCredential::Password => &["password"],
        };
        let index = self
            .details
            .login_fields
            .iter()
            .position(|field| field.designation == OnePasswordDesignation::Credential(kind))
            .or_else(|| {
                self.details.login_fields.iter().position(|field| {
                    fallback_names.contains(&field.name.trim().to_ascii_lowercase().as_str())
                        || matches!(
                            (kind, field.field_type),
                            (
                                OnePasswordCredential::Password,
                                OnePasswordFieldType::Password
                            )
                        )
                })
            })
            .filter(|index| {
                self.details
                    .login_fields
                    .get(*index)
                    .is_some_and(|field| !field.value.is_empty())
            });
        match index {
            Some(index) => OnePasswordCredentialSource::LoginField(index),
            None => OnePasswordCredentialSource::SectionFields,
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
        let item = &self.item;

        let website_url = item.primary_url();
        let username_index = item.credential_source(OnePasswordCredential::Username);
        let password_index = if item.details.password.is_empty() {
            item.credential_source(OnePasswordCredential::Password)
        } else {
            OnePasswordCredentialSource::ItemPassword
        };
        let mut username = if username_index == OnePasswordCredentialSource::SectionFields {
            OnePasswordSections {
                sections: &item.details.sections,
            }
            .credential(&["username", "email"])
        } else {
            String::new()
        };
        let section_password = if item.details.password.is_empty()
            && password_index == OnePasswordCredentialSource::SectionFields
        {
            OnePasswordSections {
                sections: &item.details.sections,
            }
            .credential(&["password"])
        } else {
            String::new()
        };
        let mut metadata = self.metadata(&OnePasswordMetadataRequest {
            primary_url: website_url.as_str(),
            policy: OnePasswordMetadataPolicy::OmitCredentials,
        });
        if let Ok(title) = ImportMetadataEntry::try_from(SourceLabelMetadata {
            key: "title",
            label: &item.overview.title,
            website_url: website_url.as_str(),
        }) {
            metadata.insert(0, title);
        }
        let mut notes = mem::take(&mut self.item.details.notes_plain);
        let mut password = if self.item.details.password.is_empty() {
            section_password
        } else {
            mem::take(&mut self.item.details.password)
        };
        for (index, field) in self.item.details.login_fields.iter_mut().enumerate() {
            if username_index == OnePasswordCredentialSource::LoginField(index) {
                // A single field may intentionally be both designated username and password fallback.
                if password_index == OnePasswordCredentialSource::LoginField(index) {
                    password.clone_from(&field.value);
                }
                username = mem::take(&mut field.value);
            } else if password_index == OnePasswordCredentialSource::LoginField(index) {
                password = mem::take(&mut field.value);
            }
        }
        OnePasswordNotes { notes: &mut notes }.append(metadata);
        SecretValue::Login(LoginSecret {
            website_url,
            username,
            password,
            notes,
        })
    }
}
impl OnePasswordVaultItem<'_> {
    fn secure_note(mut self) -> SecretValue {
        let item = &self.item;

        let metadata = self.metadata(&OnePasswordMetadataRequest {
            primary_url: "",
            policy: OnePasswordMetadataPolicy::AllFields,
        });
        let title = item.overview.title.trim().to_owned();
        let mut note = mem::take(&mut self.item.details.notes_plain);
        OnePasswordNotes { notes: &mut note }.append(metadata);
        SecretValue::SecureNote(SecureNoteSecret { title, note })
    }
}
impl OnePasswordVaultItem<'_> {
    fn credit_card(mut self) -> ImportItemDisposition {
        let item = &self.item;

        let cardholder = Zeroizing::new(
            OnePasswordSections {
                sections: &item.details.sections,
            }
            .credential(&["cardholder", "cardholder name", "name on card"]),
        );
        let number = Zeroizing::new(
            OnePasswordSections {
                sections: &item.details.sections,
            }
            .credential(&["number", "card number", "credit card number", "ccnum"]),
        );
        let expiry = Zeroizing::new(
            OnePasswordSections {
                sections: &item.details.sections,
            }
            .credential(&[
                "expiry",
                "expires",
                "expiration",
                "expiry date",
                "valid thru",
            ]),
        );
        let expiration = ImportedCardExpiry::from(OnePasswordExpiry { raw: &expiry });
        let cvv = Zeroizing::new(
            OnePasswordSections {
                sections: &item.details.sections,
            }
            .credential(&["cvv", "cvc", "security code", "verification number"]),
        );
        let metadata = self.metadata(&OnePasswordMetadataRequest {
            primary_url: "",
            policy: OnePasswordMetadataPolicy::OmitCredentials,
        });
        let mut notes = Zeroizing::new(mem::take(&mut self.item.details.notes_plain));
        OnePasswordNotes { notes: &mut notes }.append(metadata);
        expiration.import_card(&ImportedCardDetails {
            title: self.item.overview.title.trim(),
            cardholder_name: cardholder.trim(),
            number: number.trim(),
            cvv: cvv.trim(),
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
struct OnePasswordExpiry<'a> {
    raw: &'a str,
}
impl From<OnePasswordExpiry<'_>> for ImportedCardExpiry {
    fn from(expiry: OnePasswordExpiry<'_>) -> Self {
        let digits = Zeroizing::new(
            expiry
                .raw
                .chars()
                .filter(char::is_ascii_digit)
                .collect::<String>(),
        );
        if digits.len() == 6 {
            return Self {
                month: digits.chars().skip(4).collect::<String>().into(),
                year: digits.chars().take(4).collect::<String>().into(),
            };
        }
        if let Some((month, year)) = expiry.raw.split_once(['/', '-']) {
            return Self {
                month: month.trim().to_owned().into(),
                year: year.trim().to_owned().into(),
            };
        }
        Self {
            month: String::new().into(),
            year: String::new().into(),
        }
    }
}
impl TryFrom<&str> for ExportData {
    type Error = OnePasswordImportError;

    fn try_from(json: &str) -> Result<Self, Self::Error> {
        serde_json::from_str(json).map_err(|_| OnePasswordImportError::InvalidData)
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
    use super::{ExportData, OnePasswordCategory, OnePasswordExpiry, OnePasswordFieldValue};
    use crate::SecretValue;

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
    fn dynamic_fields_preserve_wrapper_precedence_and_recursive_values() -> anyhow::Result<()> {
        for (json, expected) in [
            (
                r#"{"string":"second","concealed":"  first  "}"#,
                Some("  first  "),
            ),
            (r#"{"concealed":" ","string":"second"}"#, Some("second")),
            (
                r#"[null," ",false,7,{"email":"alice"}]"#,
                Some("false, 7, alice"),
            ),
            (r#"{"unknown":"value"}"#, Some(r#"{"unknown":"value"}"#)),
            ("null", None),
            ("[]", None),
        ] {
            let value = serde_json::from_str(json)?;
            assert_eq!(
                OnePasswordFieldValue { value: &value }
                    .text()
                    .ok()
                    .as_deref(),
                expected
            );
        }
        Ok(())
    }

    #[test]
    fn explicit_password_and_designation_preserve_exact_bytes() -> anyhow::Result<()> {
        let data = r#"{"accounts":[{"vaults":[{"attrs":{"name":"Vault"},"items":[{"categoryUuid":"001","overview":{"title":"Title","url":" https://example.com "},"details":{"password":"  sécret 🔑  ","loginFields":[{"name":"username","value":"fallback"},{"designation":"USERNAME","value":"  alice  "},{"designation":"password","value":"ignored"}],"sections":[{"fields":[{"title":"Password","value":"section"},{"title":"PIN","value":"1234"}]}]}}]}]}]}"#;
        let plan = ExportData::try_from(data)?.plan();
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected one login")
        };
        assert_eq!(login.username, "  alice  ");
        assert_eq!(login.password, "  sécret 🔑  ");
        assert_eq!(login.website_url, "https://example.com");
        assert_eq!(
            login.notes,
            "## 1Password\n- format: 1PUX\n- title: Title\n- vault: Vault\n- PIN: 1234"
        );
        Ok(())
    }

    #[test]
    fn empty_designated_value_uses_section_instead_of_later_login_field() -> anyhow::Result<()> {
        let data = r#"{"accounts":[{"vaults":[{"items":[{"categoryUuid":"001","details":{"loginFields":[{"designation":"username","value":""},{"name":"username","value":"later"}],"sections":[{"fields":[{"id":"username","value":"section"}]}]}}]}]}]}"#;
        let plan = ExportData::try_from(data)?.plan();
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected one login")
        };
        assert_eq!(login.username, "section");
        Ok(())
    }

    #[test]
    fn one_login_field_can_supply_both_selected_credentials() -> anyhow::Result<()> {
        let data = r#"{"accounts":[{"vaults":[{"items":[{"categoryUuid":"001","details":{"loginFields":[{"designation":"username","name":"password","value":"  shared  "}]}}]}]}]}"#;
        let plan = ExportData::try_from(data)?.plan();
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected one login")
        };
        assert_eq!(login.username, "  shared  ");
        assert_eq!(login.password, "  shared  ");
        Ok(())
    }

    #[test]
    fn expiry_keeps_six_digit_and_delimited_interpretation() {
        for (raw, month, year) in [
            ("203012", "12", "2030"),
            ("12/30", "12", "30"),
            (" 12 - 30 ", "12", "30"),
            ("invalid", "", ""),
        ] {
            assert!(
                ImportedCardExpiry::from(OnePasswordExpiry { raw }).eq(&ImportedCardExpiry {
                    month: month.to_owned().into(),
                    year: year.to_owned().into()
                }),
                "imported card expiry differs"
            );
        }
    }
}
