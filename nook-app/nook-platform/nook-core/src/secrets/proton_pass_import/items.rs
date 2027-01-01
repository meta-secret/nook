#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Decoded Proton Pass vaults and ordered item metadata conversion.
mod identity;
mod passkeys;
#[derive(Debug, PartialEq, Eq)]
enum ExportFieldExclusion {
    EmptyText,
    UnsupportedValue,
}
use super::super::import_support::{ImportMetadata, ImportMetadataEntry, SourceLabelMetadata};
use super::{ProtonPassImportError, ProtonPassImportPlan, ProtonPassPasskeySkips};
use crate::secrets::import_support::{
    ImportItemDisposition, ImportSkipReason, ImportedCardDetails, ImportedCardExpiry,
};
use crate::{LoginSecret, SecretValue, SecureNoteSecret};
use identity::ProtonPassIdentityContent;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Number;
use std::{collections::BTreeMap, mem, str};
#[derive(Deserialize)]
pub(super) struct ProtonPassExport {
    vaults: BTreeMap<String, ProtonPassVault>,
}

#[derive(Deserialize)]
struct ProtonPassVault {
    #[serde(default)]
    name: String,
    #[serde(default)]
    items: Vec<ProtonPassItem>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(from = "u8")]
enum ProtonPassState {
    #[default]
    Ordinary,
    Trashed,
}

impl From<u8> for ProtonPassState {
    fn from(state: u8) -> Self {
        match state {
            2 => Self::Trashed,
            _ => Self::Ordinary,
        }
    }
}

// Proton's type fields are strings. Reject maps and numeric variant indices
// while still counting unknown item types as unsupported.
#[derive(Debug, Clone, Copy, Deserialize, strum::EnumString)]
#[serde(from = "String")]
#[strum(serialize_all = "camelCase")]
enum ProtonPassItemKind {
    Login,
    Note,
    CreditCard,
    Identity,
    #[strum(disabled)]
    Unsupported,
}

impl From<String> for ProtonPassItemKind {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Unsupported)
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, strum::EnumString)]
#[serde(from = "String")]
#[strum(serialize_all = "lowercase")]
enum ProtonPassFieldKind {
    Totp,
    Timestamp,
    Text,
    Hidden,
    #[default]
    #[strum(disabled)]
    Unsupported,
}

impl From<String> for ProtonPassFieldKind {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Unsupported)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProtonPassItem {
    data: ProtonPassItemData,
    #[serde(default)]
    state: ProtonPassState,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    files: Vec<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProtonPassItemData {
    #[serde(default)]
    metadata: ProtonPassMetadata,
    #[serde(default)]
    extra_fields: Vec<ProtonPassField>,
    #[serde(rename = "type")]
    item_type: ProtonPassItemKind,
    #[serde(default)]
    content: ProtonPassContent,
}

#[derive(Default, Deserialize, zeroize::ZeroizeOnDrop)]
struct ProtonPassMetadata {
    #[serde(default)]
    name: String,
    #[serde(default)]
    note: String,
}

#[derive(Default, Deserialize, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
struct ProtonPassContent {
    #[serde(default)]
    item_email: String,
    #[serde(default)]
    item_username: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    urls: Vec<String>,
    #[serde(default)]
    #[zeroize(skip)]
    totp_uri: SecretString,
    #[serde(default)]
    #[zeroize(skip)]
    passkeys: passkeys::ProtonPasskeys,
    #[serde(default)]
    cardholder_name: String,
    #[serde(default)]
    number: String,
    #[serde(default)]
    expiration_date: String,
    #[serde(default)]
    verification_number: String,
    #[serde(default)]
    pin: String,
    #[serde(flatten)]
    #[zeroize(skip)]
    identity: ProtonPassIdentityContent,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProtonPassField {
    #[serde(default)]
    field_name: String,
    #[serde(rename = "type", default)]
    field_type: ProtonPassFieldKind,
    #[serde(default)]
    data: ProtonPassFieldContent,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ProtonPassFieldContent {
    Object(ProtonPassFieldData),
    Unsupported(IgnoredAny),
}
impl Default for ProtonPassFieldContent {
    fn default() -> Self {
        Self::Unsupported(IgnoredAny)
    }
}
/// Only recognized scalar field content enters imported metadata.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProtonPassFieldData {
    #[serde(default)]
    content: ProtonPassFieldScalar,
    #[serde(default)]
    totp_uri: ProtonPassFieldScalar,
    #[serde(default)]
    timestamp: ProtonPassFieldScalar,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum ProtonPassFieldScalar {
    Text(SecretString),
    Number(Number),
    Unsupported(IgnoredAny),
}
impl Default for ProtonPassFieldScalar {
    fn default() -> Self {
        Self::Unsupported(IgnoredAny)
    }
}
impl ProtonPassFieldScalar {
    fn text(&self) -> Result<String, ExportFieldExclusion> {
        match self {
            Self::Text(value) if !value.expose_secret().trim().is_empty() => {
                Ok(value.expose_secret().to_owned())
            }
            Self::Number(value) => Ok(value.to_string()),
            Self::Text(_) => Err(ExportFieldExclusion::EmptyText),
            Self::Unsupported(_) => Err(ExportFieldExclusion::UnsupportedValue),
        }
    }
}
impl ProtonPassField {
    fn value(&self) -> Result<String, ExportFieldExclusion> {
        let ProtonPassFieldContent::Object(data) = &self.data else {
            return Err(ExportFieldExclusion::UnsupportedValue);
        };
        match self.field_type {
            ProtonPassFieldKind::Totp => data.totp_uri.text(),
            ProtonPassFieldKind::Timestamp => data.timestamp.text(),
            ProtonPassFieldKind::Text | ProtonPassFieldKind::Hidden => data.content.text(),
            ProtonPassFieldKind::Unsupported => Err(ExportFieldExclusion::UnsupportedValue),
        }
    }
}
struct ProtonPassNotes<'a> {
    notes: &'a mut String,
}
impl ProtonPassNotes<'_> {
    fn append(self, metadata: impl IntoIterator<Item = ImportMetadataEntry>) {
        ImportMetadata {
            heading: "Proton Pass",
            entries: metadata,
        }
        .append_to(self.notes);
    }
}
struct ProtonPassMetadataSelection<'a> {
    primary_url: &'a str,
    username: &'a str,
}
struct ProtonPassVaultItem<'a> {
    item: ProtonPassItem,
    vault_name: &'a str,
}
impl ProtonPassVaultItem<'_> {
    fn metadata(&self, selection: &ProtonPassMetadataSelection<'_>) -> Vec<ImportMetadataEntry> {
        let item = &self.item;
        let vault_name = self.vault_name;
        let primary_url = selection.primary_url;
        let selected_username = selection.username;
        let mut metadata = Vec::new();
        if !vault_name.trim().is_empty() {
            metadata.push(ImportMetadataEntry {
                key: "vault".to_owned().into(),
                value: vault_name.trim().to_owned().into(),
            });
        }
        if let ProtonPassState::Trashed = item.state {
            metadata.push(ImportMetadataEntry {
                key: "state".to_owned().into(),
                value: "trashed".to_owned().into(),
            });
        }
        if item.pinned {
            metadata.push(ImportMetadataEntry {
                key: "pinned".to_owned().into(),
                value: "true".to_owned().into(),
            });
        }
        let content = &item.data.content;
        if !content.item_email.trim().is_empty() && content.item_email.trim() != selected_username {
            metadata.push(ImportMetadataEntry {
                key: "email".to_owned().into(),
                value: content.item_email.trim().to_owned().into(),
            });
        }
        if !content.totp_uri.expose_secret().trim().is_empty() {
            metadata.push(ImportMetadataEntry {
                key: "totp".to_owned().into(),
                value: content.totp_uri.expose_secret().to_owned().into(),
            });
        }
        metadata.extend(
            content
                .urls
                .iter()
                .filter(|url| !url.trim().is_empty() && url.trim() != primary_url)
                .enumerate()
                .map(|(index, url)| ImportMetadataEntry {
                    key: format!("url[{}]", index + 2).into(),
                    value: url.trim().to_owned().into(),
                }),
        );
        metadata.extend(
            item.data
                .extra_fields
                .iter()
                .enumerate()
                .filter_map(|(index, field)| {
                    let value = field.value().ok()?;
                    let name = if field.field_name.trim().is_empty() {
                        format!("field[{}]", index + 1)
                    } else {
                        format!("field.{}", field.field_name.trim())
                    };
                    Some(ImportMetadataEntry {
                        key: name.into(),
                        value: value.into(),
                    })
                }),
        );
        if !item.files.is_empty() {
            metadata.push(ImportMetadataEntry {
                key: "attachments_skipped".to_owned().into(),
                value: item.files.len().to_string().into(),
            });
        }
        metadata
    }
}
impl ProtonPassVaultItem<'_> {
    fn login(mut self) -> SecretValue {
        let item = &self.item;

        let content = &item.data.content;
        let website_url = content
            .urls
            .iter()
            .find(|url| !url.trim().is_empty())
            .map_or_else(
                || item.data.metadata.name.trim().to_owned(),
                |url| url.trim().to_owned(),
            );
        let username = [
            content.item_username.as_str(),
            content.username.as_str(),
            content.item_email.as_str(),
        ]
        .into_iter()
        .find(|candidate| !candidate.trim().is_empty())
        .map_or("", str::trim);
        let mut metadata = self.metadata(&ProtonPassMetadataSelection {
            primary_url: website_url.as_str(),
            username,
        });
        if let Ok(name) = ImportMetadataEntry::try_from(SourceLabelMetadata {
            key: "name",
            label: &item.data.metadata.name,
            website_url: website_url.as_str(),
        }) {
            metadata.insert(0, name);
        }
        let username = username.to_owned();
        let mut notes = mem::take(&mut self.item.data.metadata.note);
        let content = &mut self.item.data.content;
        ProtonPassNotes { notes: &mut notes }.append(metadata);
        SecretValue::Login(LoginSecret {
            website_url,
            username,
            password: mem::take(&mut content.password),
            notes,
        })
    }
}
impl ProtonPassVaultItem<'_> {
    fn note(mut self) -> SecretValue {
        let item = &self.item;

        let metadata = self.metadata(&ProtonPassMetadataSelection {
            primary_url: "",
            username: "",
        });
        let title = item.data.metadata.name.trim().to_owned();
        let mut note = mem::take(&mut self.item.data.metadata.note);
        ProtonPassNotes { notes: &mut note }.append(metadata);
        SecretValue::SecureNote(SecureNoteSecret { title, note })
    }
}
impl ProtonPassVaultItem<'_> {
    fn credit_card(mut self) -> ImportItemDisposition {
        let item = &self.item;

        let content = &item.data.content;
        let expiration = ImportedCardExpiry::from(ProtonPassExpiration {
            raw: &content.expiration_date,
        });
        let mut metadata = self.metadata(&ProtonPassMetadataSelection {
            primary_url: "",
            username: "",
        });
        if !content.pin.trim().is_empty() {
            metadata.push(ImportMetadataEntry {
                key: "pin".to_owned().into(),
                value: content.pin.trim().to_owned().into(),
            });
        }
        let mut notes = zeroize::Zeroizing::new(mem::take(&mut self.item.data.metadata.note));
        let content = &self.item.data.content;
        ProtonPassNotes { notes: &mut notes }.append(metadata);
        expiration.import_card(&ImportedCardDetails {
            title: self.item.data.metadata.name.trim(),
            cardholder_name: content.cardholder_name.trim(),
            number: content.number.trim(),
            cvv: content.verification_number.trim(),
            notes: &notes,
        })
    }
}
struct ProtonPassExpiration<'a> {
    raw: &'a str,
}
impl From<ProtonPassExpiration<'_>> for ImportedCardExpiry {
    fn from(expiry: ProtonPassExpiration<'_>) -> Self {
        let trimmed = expiry.raw.trim();
        if let Some((year, month)) = trimmed.split_once('-') {
            return Self {
                month: month.trim().to_owned().into(),
                year: year.trim().to_owned().into(),
            };
        }
        if let Some((month, year)) = trimmed.split_once('/') {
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
impl TryFrom<&str> for ProtonPassExport {
    type Error = ProtonPassImportError;

    fn try_from(json: &str) -> Result<Self, Self::Error> {
        serde_json::from_str(json).map_err(|_| ProtonPassImportError::InvalidData)
    }
}

impl ProtonPassExport {
    #[must_use]
    pub(super) fn plan(self) -> ProtonPassImportPlan {
        let mut source_count = 0;
        let mut skipped_unsupported = 0;
        let mut passkey_skips = ProtonPassPasskeySkips::default();
        let mut items = Vec::new();
        for vault in self.vaults.into_values() {
            source_count += vault.items.len();
            for item in vault.items {
                let mut item = ProtonPassVaultItem {
                    item,
                    vault_name: &vault.name,
                };
                let disposition = match item.item.data.item_type {
                    ProtonPassItemKind::Login => {
                        let keys = mem::take(&mut item.item.data.content.passkeys);
                        let converted = passkeys::Converted::from(keys);
                        if converted.keep_login(&item.item.data) {
                            items.push(item.login());
                        }
                        items.extend(converted.records);
                        passkey_skips = passkey_skips.absorb(converted.skips);
                        continue;
                    }
                    ProtonPassItemKind::Note => ImportItemDisposition::Imported(item.note()),
                    ProtonPassItemKind::CreditCard => item.credit_card(),
                    ProtonPassItemKind::Identity => item.identity(),
                    ProtonPassItemKind::Unsupported => {
                        ImportItemDisposition::Skipped(ImportSkipReason::UnsupportedKind)
                    }
                };
                skipped_unsupported += disposition.append(&mut items);
            }
        }
        passkey_skips.log();
        ProtonPassImportPlan {
            items,
            source_count: source_count.into(),
            skipped_unsupported: crate::SecretImportUnsupportedRecordCount::from(
                skipped_unsupported,
            )
            .plus(passkey_skips.total()),
            passkey_skips,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ImportedCardExpiry;
    use super::{ProtonPassExpiration, ProtonPassExport, ProtonPassField, ProtonPassItemKind};
    use crate::SecretValue;

    #[test]
    fn item_labels_preserve_case_and_reject_non_strings() -> serde_json::Result<()> {
        assert!(matches!(
            serde_json::from_str::<ProtonPassItemKind>(r#""creditCard""#)?,
            ProtonPassItemKind::CreditCard
        ));
        assert!(matches!(
            serde_json::from_str::<ProtonPassItemKind>(r#""CreditCard""#)?,
            ProtonPassItemKind::Unsupported
        ));
        for malformed in ["0", "null", r#"{"login":null}"#] {
            assert!(serde_json::from_str::<ProtonPassItemKind>(malformed).is_err());
        }
        Ok(())
    }

    #[test]
    fn dynamic_fields_keep_type_selection_and_exact_text() -> anyhow::Result<()> {
        for (json, expected) in [
            (
                r#"{"type":"hidden","data":{"content":"  secret  "}}"#,
                Some("  secret  "),
            ),
            (
                r#"{"type":"totp","data":{"content":"ignored","totpUri":"otp"}}"#,
                Some("otp"),
            ),
            (
                r#"{"type":"timestamp","data":{"timestamp":123}}"#,
                Some("123"),
            ),
            (r#"{"type":"unknown","data":{"content":"secret"}}"#, None),
            (r#"{"type":"text","data":{"content":false}}"#, None),
            (r#"{"type":"text","data":null}"#, None),
            (r#"{"type":"text","data":42}"#, None),
            (r#"{"type":"text","data":true}"#, None),
            (r#"{"type":"text","data":"ignored"}"#, None),
            (r#"{"type":"text","data":[]}"#, None),
            (r#"{"type":"text","data":{"content":" "}}"#, None),
        ] {
            let field: ProtonPassField = serde_json::from_str(json)?;
            assert_eq!(field.value().ok().as_deref(), expected);
        }
        Ok(())
    }

    #[test]
    fn vault_key_order_item_order_and_unsupported_counts_are_preserved() -> anyhow::Result<()> {
        let json = r#"{"vaults":{"z":{"items":[{"data":{"type":"note","metadata":{"name":"last"}}}]},"a":{"items":[{"data":{"type":"note","metadata":{"name":"first"}}},{"data":{"type":"unknown"}},{"data":{"type":"note","metadata":{"name":"second"}}}]}}}"#;
        let plan = ProtonPassExport::try_from(json)?.plan();
        assert_eq!(plan.source_count, 4.into());
        assert_eq!(plan.skipped_unsupported, 1.into());
        for (item, expected) in plan.items.iter().zip(["first", "second", "last"]) {
            let SecretValue::SecureNote(note) = item else {
                anyhow::bail!("expected note")
            };
            assert_eq!(note.title, expected);
        }
        assert_eq!(plan.items.len(), 3);
        Ok(())
    }

    #[test]
    fn username_precedence_trims_selection_but_preserves_password_bytes() -> anyhow::Result<()> {
        let json = r#"{"vaults":{"a":{"name":"Vault","items":[{"data":{"type":"login","metadata":{"name":"Title"},"content":{"itemUsername":"  alice  ","username":"legacy","itemEmail":"email","password":"  sécret 🔑  ","urls":[" https://example.com "]}}}]}}}"#;
        let plan = ProtonPassExport::try_from(json)?.plan();
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected login")
        };
        assert_eq!(login.username, "alice");
        assert_eq!(login.password, "  sécret 🔑  ");
        assert_eq!(
            login.notes,
            "## Proton Pass\n- name: Title\n- vault: Vault\n- email: email"
        );
        Ok(())
    }

    #[test]
    fn expiration_keeps_hyphen_before_slash_order() {
        for (raw, month, year) in [
            ("2030-12", "12", "2030"),
            ("12/30", "12", "30"),
            ("2030-12/01", "12/01", "2030"),
            ("invalid", "", ""),
        ] {
            assert!(
                ImportedCardExpiry::from(ProtonPassExpiration { raw }).eq(&ImportedCardExpiry {
                    month: month.to_owned().into(),
                    year: year.to_owned().into()
                }),
                "imported card expiry differs"
            );
        }
    }
    #[test]
    fn unsupported_custom_data_does_not_discard_valid_export_items() -> anyhow::Result<()> {
        let plan = ProtonPassExport::try_from(r#"{"vaults":{"a":{"items":[{"data":{"type":"note","metadata":{"name":"Kept"},"extraFields":[{"fieldName":"ignored","type":"text","data":null},{"fieldName":"array","type":"text","data":[1]},{"fieldName":"scalar","type":"text","data":true},{"fieldName":"known","type":"text","data":{"content":"retained"}}]}}]}}}"#)?.plan();
        let [SecretValue::SecureNote(note)] = plan.items.as_slice() else {
            anyhow::bail!("expected retained note")
        };
        assert_eq!(note.title, "Kept");
        assert!(note.note.contains("retained"));
        assert!(!note.note.contains("ignored"));
        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        Ok(())
    }
}
