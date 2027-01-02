#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Decoded Proton Pass vaults and ordered item metadata conversion.
mod fields;
mod identity;
mod passkeys;

use super::super::import_support::{ImportMetadata, ImportMetadataEntry, SourceLabelMetadata};
use super::{ProtonPassImportPlan, ProtonPassPasskeySkips};
use crate::secrets::import_support::{
    ImportItemDisposition, ImportSkipReason, ImportText, ImportedCardDetails, ImportedCardExpiry,
};
use crate::{LoginSecret, SecretValue, SecureNoteSecret};
use fields::ExtraFieldMetadata;
use identity::ProtonPassIdentityContent;
use nook_auth2::JsonInputError;
use serde::Deserialize;
use serde::de::IgnoredAny;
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
    extra_fields: ExtraFieldMetadata,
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
    totp_uri: ImportText,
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
    totp_uri: ImportText,
    extra_fields: ExtraFieldMetadata,
}
struct ProtonPassVaultItem<'a> {
    item: ProtonPassItem,
    vault_name: &'a str,
}
impl ProtonPassVaultItem<'_> {
    fn metadata(&self, selection: ProtonPassMetadataSelection<'_>) -> Vec<ImportMetadataEntry> {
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
        if let ImportText::Present(uri) = selection.totp_uri {
            metadata.push(ImportMetadataEntry {
                key: "totp".to_owned().into(),
                value: ImportText::Present(uri),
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
        metadata.extend(selection.extra_fields.entries);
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
        let extra_fields = mem::take(&mut self.item.data.extra_fields);
        let totp_uri = mem::take(&mut self.item.data.content.totp_uri);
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
        let metadata = self.metadata(ProtonPassMetadataSelection {
            primary_url: &website_url,
            username,
            totp_uri,
            extra_fields,
        });
        let metadata = SourceLabelMetadata {
            key: "name",
            label: &item.data.metadata.name,
            website_url: &website_url,
        }
        .prepend_to(metadata);
        let username = username.to_owned();
        ProtonPassNotes {
            notes: &mut self.item.data.metadata.note,
        }
        .append(metadata);
        SecretValue::Login(LoginSecret {
            website_url,
            username,
            password: mem::take(&mut self.item.data.content.password),
            notes: mem::take(&mut self.item.data.metadata.note),
        })
    }
}
impl ProtonPassVaultItem<'_> {
    fn note(mut self) -> SecretValue {
        let extra_fields = mem::take(&mut self.item.data.extra_fields);
        let totp_uri = mem::take(&mut self.item.data.content.totp_uri);
        let item = &self.item;

        let metadata = self.metadata(ProtonPassMetadataSelection {
            primary_url: "",
            username: "",
            totp_uri,
            extra_fields,
        });
        let title = item.data.metadata.name.trim().to_owned();
        ProtonPassNotes {
            notes: &mut self.item.data.metadata.note,
        }
        .append(metadata);
        SecretValue::SecureNote(SecureNoteSecret {
            title,
            note: mem::take(&mut self.item.data.metadata.note),
        })
    }
}
impl ProtonPassVaultItem<'_> {
    fn credit_card(mut self) -> ImportItemDisposition {
        let extra_fields = mem::take(&mut self.item.data.extra_fields);
        let totp_uri = mem::take(&mut self.item.data.content.totp_uri);
        let item = &self.item;

        let content = &item.data.content;
        let expiration = ImportedCardExpiry::from(ProtonPassExpiration {
            raw: &content.expiration_date,
        });
        let mut metadata = self.metadata(ProtonPassMetadataSelection {
            primary_url: "",
            username: "",
            totp_uri,
            extra_fields,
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
    type Error = JsonInputError;

    fn try_from(json: &str) -> Result<Self, Self::Error> {
        serde_json::from_str(json).map_err(JsonInputError::from)
    }
}

impl ProtonPassVaultItem<'_> {
    #[must_use]
    fn add_to_plan(mut self, mut plan: ProtonPassImportPlan) -> ProtonPassImportPlan {
        let disposition = match self.item.data.item_type {
            ProtonPassItemKind::Login => {
                let keys = mem::take(&mut self.item.data.content.passkeys);
                let converted = passkeys::Converted::from(keys);
                match converted.login_retention(&self.item.data) {
                    passkeys::LoginRetention::Keep => plan.items.push(self.login()),
                    passkeys::LoginRetention::PasskeysOnly => {}
                }
                plan.items.extend(converted.records);
                plan.passkey_skips = plan.passkey_skips.absorb(converted.skips);
                return plan;
            }
            ProtonPassItemKind::Note => ImportItemDisposition::Imported(self.note()),
            ProtonPassItemKind::CreditCard => self.credit_card(),
            ProtonPassItemKind::Identity => self.identity(),
            ProtonPassItemKind::Unsupported => {
                ImportItemDisposition::Skipped(ImportSkipReason::UnsupportedKind)
            }
        };
        let skipped = disposition.append(&mut plan.items);
        plan.skipped_unsupported = plan.skipped_unsupported.plus(skipped.into());
        plan
    }
}

impl ProtonPassExport {
    #[must_use]
    pub(super) fn plan(self) -> ProtonPassImportPlan {
        let mut plan = ProtonPassImportPlan {
            items: Vec::new(),
            source_count: 0.into(),
            skipped_unsupported: 0.into(),
            passkey_skips: ProtonPassPasskeySkips::default(),
        };
        for vault in self.vaults.into_values() {
            plan.source_count = plan.source_count.plus(vault.items.len().into());
            for item in vault.items {
                plan = ProtonPassVaultItem {
                    item,
                    vault_name: &vault.name,
                }
                .add_to_plan(plan);
            }
        }
        plan.passkey_skips.log();
        plan.skipped_unsupported = plan.skipped_unsupported.plus(plan.passkey_skips.total());
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::ImportedCardExpiry;
    use super::{ProtonPassExpiration, ProtonPassExport, ProtonPassItemKind};
    use crate::{LoginSecret, SecretValue, SecureNoteSecret};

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
    fn vault_key_order_item_order_and_unsupported_counts_are_preserved() -> anyhow::Result<()> {
        let json = r#"{"vaults":{"z":{"items":[{"data":{"type":"note","metadata":{"name":"last"}}}]},"a":{"items":[{"data":{"type":"note","metadata":{"name":"first"}}},{"data":{"type":"unknown"}},{"data":{"type":"note","metadata":{"name":"second"}}}]}}}"#;
        let plan = ProtonPassExport::try_from(json)?.plan();
        assert_eq!(plan.source_count, 4.into());
        assert_eq!(plan.skipped_unsupported, 1.into());
        assert_eq!(
            plan.items,
            ["first", "second", "last"].map(|title| SecretValue::SecureNote(SecureNoteSecret {
                title: title.to_owned(),
                note: String::new(),
            }))
        );
        Ok(())
    }

    #[test]
    fn username_precedence_trims_selection_but_preserves_password_bytes() -> anyhow::Result<()> {
        let json = r#"{"vaults":{"a":{"name":"Vault","items":[{"data":{"type":"login","metadata":{"name":"Title"},"content":{"itemUsername":"  alice  ","username":"legacy","itemEmail":"email","password":"  sécret 🔑  ","urls":[" https://example.com "]}}}]}}}"#;
        let plan = ProtonPassExport::try_from(json)?.plan();
        assert_eq!(
            plan.items,
            [SecretValue::Login(LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: "alice".to_owned(),
                password: "  sécret 🔑  ".to_owned(),
                notes: "## Proton Pass\n- name: Title\n- vault: Vault\n- email: email".to_owned(),
            })]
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
        assert_eq!(
            plan.items,
            [SecretValue::SecureNote(SecureNoteSecret {
                title: "Kept".to_owned(),
                note: "## Proton Pass\n- field.known: retained".to_owned(),
            })]
        );
        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        Ok(())
    }
}
