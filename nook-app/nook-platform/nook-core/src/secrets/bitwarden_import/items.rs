#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Bitwarden plaintext items, nullable text and ordered metadata conversion.
mod identity;
mod passkeys;
use super::super::import_support::{ImportMetadata, SourceLabelMetadata};
use super::{BitwardenImportError, BitwardenImportPlan};
use crate::CreditCardFields;
use crate::secrets::import_support::{ImportItemDisposition, ImportSkipReason};
use crate::{CreditCardSecret, LoginSecret, SecretValue, SecureNoteSecret};
use identity::BitwardenIdentityPayload;
use passkeys::BitwardenPasskeys;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;
use std::mem;
use std::ops::Deref;
#[derive(Debug, Default)]
struct BitwardenText(String);
// Bitwarden owns null/missing text in its foreign export schema.
impl<'de> Deserialize<'de> for BitwardenText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TextVisitor;
        impl Visitor<'_> for TextVisitor {
            type Value = BitwardenText;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("Bitwarden text or null")
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(BitwardenText::default())
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(BitwardenText(value.to_owned()))
            }
            fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
                Ok(BitwardenText(value))
            }
        }
        deserializer.deserialize_any(TextVisitor)
    }
}
// These alternatives describe foreign Bitwarden payload declarations, before
// item conversion classifies unsupported and incomplete exported records.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum BitwardenLoginPayload {
    Login(BitwardenLogin),
    Undeclared(()),
}
impl Default for BitwardenLoginPayload {
    fn default() -> Self {
        Self::Undeclared(())
    }
}
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum BitwardenCardPayload {
    Card(BitwardenCard),
    Undeclared(()),
}
impl Default for BitwardenCardPayload {
    fn default() -> Self {
        Self::Undeclared(())
    }
}
#[derive(Deserialize)]
#[serde(untagged)]
enum BitwardenItemsDeclaration {
    Items(Vec<BitwardenItem>),
    Undeclared(()),
}
impl Default for BitwardenItemsDeclaration {
    fn default() -> Self {
        Self::Undeclared(())
    }
}
impl Deref for BitwardenText {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BitwardenItem {
    #[serde(rename = "type")]
    item_type: u8,
    #[serde(default)]
    name: BitwardenText,
    #[serde(default)]
    notes: BitwardenText,
    #[serde(default)]
    fields: Vec<BitwardenField>,
    #[serde(default)]
    login: BitwardenLoginPayload,
    #[serde(default)]
    card: BitwardenCardPayload,
    #[serde(default)]
    identity: BitwardenIdentityPayload,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BitwardenCard {
    #[serde(default)]
    cardholder_name: BitwardenText,
    #[serde(default)]
    brand: BitwardenText,
    #[serde(default)]
    number: BitwardenText,
    #[serde(default)]
    exp_month: BitwardenText,
    #[serde(default)]
    exp_year: BitwardenText,
    #[serde(default)]
    code: BitwardenText,
}

#[derive(Debug, Deserialize)]
struct BitwardenLogin {
    #[serde(default)]
    username: BitwardenText,
    #[serde(default)]
    password: BitwardenText,
    #[serde(default)]
    totp: BitwardenText,
    #[serde(default)]
    uris: Vec<BitwardenUri>,
    #[serde(default, rename = "fido2Credentials")]
    passkeys: BitwardenPasskeys,
}

#[derive(Debug, Deserialize)]
struct BitwardenField {
    #[serde(default)]
    name: BitwardenText,
    #[serde(default)]
    value: BitwardenText,
}

#[derive(Debug, Deserialize)]
struct BitwardenUri {
    #[serde(default)]
    uri: BitwardenText,
    #[serde(skip)]
    usage: BitwardenUriUse,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum BitwardenUriUse {
    #[default]
    Website,
    Note,
}

#[derive(Deserialize)]
struct BitwardenItemsWire {
    #[serde(default)]
    items: BitwardenItemsDeclaration,
}

pub(super) struct BitwardenItems {
    items: Vec<BitwardenItem>,
}
impl BitwardenItems {
    pub(super) fn parse(json: &str) -> Result<Self, BitwardenImportError> {
        let wire: BitwardenItemsWire = serde_json::from_str(json)?;
        Ok(Self {
            items: match wire.items {
                BitwardenItemsDeclaration::Items(items) => items,
                BitwardenItemsDeclaration::Undeclared(()) => {
                    return Err(BitwardenImportError::InvalidResponse);
                }
            },
        })
    }
    #[must_use]
    pub(super) fn plan(self) -> BitwardenImportPlan {
        let source_count = self.items.len();
        let mut converted = Vec::new();
        let mut skipped_unsupported = 0;
        let mut skipped_passkeys = 0;
        for mut item in self.items {
            let credentials = item.take_passkeys();
            skipped_passkeys += credentials.skipped;
            if credentials.keep_login {
                skipped_unsupported += item.convert().append(&mut converted);
            }
            converted.extend(credentials.records);
        }
        skipped_unsupported += skipped_passkeys;
        BitwardenImportPlan {
            items: converted,
            source_count: source_count.into(),
            skipped_unsupported: skipped_unsupported.into(),
            skipped_passkeys: skipped_passkeys.into(),
        }
    }
}
impl BitwardenItem {
    fn take_passkeys(&mut self) -> passkeys::ConvertedCredentials {
        let (1, BitwardenLoginPayload::Login(login)) = (self.item_type, &mut self.login) else {
            return passkeys::ConvertedCredentials::default();
        };
        let mut credentials = mem::take(&mut login.passkeys).convert(&login.username);
        // A provider may repeat the passkey's account and site on an
        // otherwise empty login. Preserve independent user-entered data.
        credentials.keep_login = credentials.records.is_empty() && credentials.skipped == 0
            || !login.password.is_empty()
            || !login.totp.trim().is_empty()
            || login.uris.iter().filter(|entry| !entry.uri.trim().is_empty()).nth(1).is_some()
            || !self.notes.trim().is_empty()
            || self.fields.iter().any(|field| !field.value.trim().is_empty())
            || !login.username.trim().is_empty() && !credentials.records.iter().any(|value| {
                matches!(value, SecretValue::Passkey(key) if key.user_name == login.username.0)
            });
        credentials
    }

    fn login(self) -> ImportItemDisposition {
        let BitwardenLoginPayload::Login(login) = self.login else {
            return ImportItemDisposition::Skipped(ImportSkipReason::IncompletePayload);
        };
        ImportItemDisposition::Imported(SecretValue::Login(Self::login_fields(
            &self.name,
            &self.name,
            self.notes,
            self.fields,
            login,
        )))
    }

    fn login_fields(
        name: &str,
        fallback_url: &str,
        notes: BitwardenText,
        fields: Vec<BitwardenField>,
        login: BitwardenLogin,
    ) -> LoginSecret {
        let uris = login
            .uris
            .into_iter()
            .filter(|entry| !entry.uri.trim().is_empty())
            .collect::<Vec<_>>();
        let website_position = uris
            .iter()
            .position(|entry| entry.usage == BitwardenUriUse::Website);
        let website_url = website_position
            .and_then(|i| uris.get(i))
            .map_or(fallback_url, |entry| entry.uri.trim())
            .trim()
            .to_owned();
        let mut metadata = Vec::new();
        if let Ok(name) = (SourceLabelMetadata {
            key: "name",
            label: name,
            website_url: &website_url,
        })
        .entry()
        {
            metadata.push(name);
        }
        metadata.push(("totp".to_owned(), login.totp.0));
        metadata.extend(
            uris.into_iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != website_position)
                .map(|(index, entry)| (format!("uri[{}]", index + 1), entry.uri.trim().to_owned())),
        );
        metadata.extend(BitwardenFields { fields }.metadata());
        let mut notes = notes.0;
        BitwardenNotes { notes: &mut notes }.append(metadata);

        LoginSecret {
            website_url,
            username: login.username.0,
            password: login.password.0,
            notes,
        }
    }
}
impl BitwardenItem {
    fn card(self) -> ImportItemDisposition {
        let BitwardenCardPayload::Card(card) = self.card else {
            return ImportItemDisposition::Skipped(ImportSkipReason::IncompletePayload);
        };
        let mut notes = self.notes.0;
        let mut metadata = BitwardenFields {
            fields: self.fields,
        }
        .metadata();
        if !card.brand.trim().is_empty() {
            metadata.insert(0, ("brand".to_owned(), card.brand.0));
        }
        BitwardenNotes { notes: &mut notes }.append(metadata);
        CreditCardSecret::from_fields(CreditCardFields {
            title: self.name.trim(),
            cardholder_name: card.cardholder_name.trim(),
            number: card.number.trim(),
            expiration_month: card.exp_month.trim(),
            expiration_year: card.exp_year.trim(),
            cvv: card.code.trim(),
            notes: &notes,
        })
        .map_or(
            ImportItemDisposition::Skipped(ImportSkipReason::InvalidCard),
            |card| ImportItemDisposition::Imported(SecretValue::CreditCard(card)),
        )
    }
}
impl BitwardenItem {
    fn convert(self) -> ImportItemDisposition {
        match self.item_type {
            1 => self.login(),
            2 => {
                let mut notes = self.notes.0;
                BitwardenNotes { notes: &mut notes }.append(
                    BitwardenFields {
                        fields: self.fields,
                    }
                    .metadata(),
                );
                ImportItemDisposition::Imported(SecretValue::SecureNote(SecureNoteSecret {
                    title: self.name.trim().to_owned(),
                    note: notes,
                }))
            }
            3 => self.card(),
            4 => self.identity.disposition(&self.name),
            _ => ImportItemDisposition::Skipped(ImportSkipReason::UnsupportedKind),
        }
    }
}
struct BitwardenFields {
    fields: Vec<BitwardenField>,
}
impl BitwardenFields {
    fn metadata(self) -> Vec<(String, String)> {
        self.fields
            .into_iter()
            .enumerate()
            .map(|(index, field)| {
                let name = field.name.trim();
                let key = if name.is_empty() {
                    format!("field[{}]", index + 1)
                } else {
                    format!("field.{name}")
                };
                (key, field.value.0)
            })
            .collect()
    }
}
struct BitwardenNotes<'a> {
    notes: &'a mut String,
}
impl BitwardenNotes<'_> {
    fn append(self, metadata: impl IntoIterator<Item = (String, String)>) {
        ImportMetadata {
            heading: "Bitwarden",
            entries: metadata,
        }
        .append_to(self.notes);
    }
}

/// Authenticated sync fields retain the provider URI ordering and eligibility.
pub(super) struct OpenedLoginFields {
    pub(super) non_fillable_label: String,
    pub(super) name: String,
    pub(super) notes: String,
    pub(super) username: String,
    pub(super) password: String,
    pub(super) totp: String,
    pub(super) uris: Vec<(BitwardenUriUse, String)>,
    pub(super) custom: Vec<(String, String)>,
}

impl OpenedLoginFields {
    pub(super) fn into_login(self) -> LoginSecret {
        BitwardenItem::login_fields(
            &self.name,
            &self.non_fillable_label,
            BitwardenText(self.notes),
            self.custom
                .into_iter()
                .map(|(name, value)| BitwardenField {
                    name: BitwardenText(name),
                    value: BitwardenText(value),
                })
                .collect(),
            BitwardenLogin {
                username: BitwardenText(self.username),
                password: BitwardenText(self.password),
                totp: BitwardenText(self.totp),
                uris: self
                    .uris
                    .into_iter()
                    .map(|(usage, uri)| BitwardenUri {
                        usage,
                        uri: BitwardenText(uri),
                    })
                    .collect(),
                passkeys: BitwardenPasskeys::default(),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{BitwardenItems, BitwardenText};
    use crate::SecretValue;

    #[test]
    fn nullable_text_preserves_exact_strings_and_rejects_other_shapes() -> anyhow::Result<()> {
        assert_eq!(serde_json::from_str::<BitwardenText>("null")?.0, "");
        assert_eq!(
            serde_json::from_str::<BitwardenText>(r#""  sécret 🔑  ""#)?.0,
            "  sécret 🔑  "
        );
        for json in ["false", "42", "[]", "{}"] {
            assert!(serde_json::from_str::<BitwardenText>(json).is_err());
        }
        Ok(())
    }

    #[test]
    fn login_conversion_keeps_credential_bytes_and_trimmed_url() -> anyhow::Result<()> {
        let json = r#"{"items":[{"type":1,"name":"Title","login":{"username":"  alice  ","password":"  sécret 🔑  ","uris":[{"uri":"  https://example.com  "}]}}]}"#;
        let plan = BitwardenItems::parse(json)?.plan();
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected one login")
        };
        assert_eq!(login.username, "  alice  ");
        assert_eq!(login.password, "  sécret 🔑  ");
        assert_eq!(login.website_url, "https://example.com");
        assert_eq!(login.notes, "## Bitwarden\n- name: Title");
        Ok(())
    }
}
