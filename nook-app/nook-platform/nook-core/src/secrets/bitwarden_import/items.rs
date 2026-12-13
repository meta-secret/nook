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
use serde::Deserialize;
use std::mem;
use std::ops::Deref;
// Bitwarden encodes missing text as null or omits the field entirely.
// There is no discriminator in this foreign scalar.
#[derive(Default, Deserialize, zeroize::ZeroizeOnDrop)]
#[serde(untagged)]
enum BitwardenText {
    Text(String),
    #[default]
    Empty,
}

impl From<BitwardenText> for String {
    fn from(mut value: BitwardenText) -> Self {
        match &mut value {
            BitwardenText::Text(text) => mem::take(text),
            BitwardenText::Empty => Self::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(from = "u8")]
enum BitwardenItemKind {
    Login,
    Note,
    Card,
    Identity,
    Unsupported,
}

impl From<u8> for BitwardenItemKind {
    fn from(code: u8) -> Self {
        match code {
            1 => Self::Login,
            2 => Self::Note,
            3 => Self::Card,
            4 => Self::Identity,
            _ => Self::Unsupported,
        }
    }
}

// These alternatives describe foreign Bitwarden payload declarations, before
// item conversion classifies unsupported and incomplete exported records.
#[derive(Deserialize)]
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
#[derive(Deserialize)]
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
        match self {
            Self::Text(text) => text,
            Self::Empty => "",
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BitwardenItem {
    #[serde(rename = "type")]
    item_type: BitwardenItemKind,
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

#[derive(Deserialize)]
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

#[derive(Deserialize)]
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

#[derive(Deserialize)]
struct BitwardenField {
    #[serde(default)]
    name: BitwardenText,
    #[serde(default)]
    value: BitwardenText,
}

#[derive(Deserialize)]
struct BitwardenUri {
    #[serde(default)]
    uri: BitwardenText,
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
        let wire: BitwardenItemsWire =
            serde_json::from_str(json).map_err(|_| BitwardenImportError::InvalidJson)?;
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
        let (BitwardenItemKind::Login, BitwardenLoginPayload::Login(login)) =
            (self.item_type, &mut self.login)
        else {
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
                matches!(value, SecretValue::Passkey(key) if key.user_name == &*login.username)
            });
        credentials
    }

    fn login(self) -> ImportItemDisposition {
        let BitwardenLoginPayload::Login(login) = self.login else {
            return ImportItemDisposition::Skipped(ImportSkipReason::IncompletePayload);
        };
        let uris = login
            .uris
            .into_iter()
            .map(|entry| entry.uri.trim().to_owned())
            .filter(|uri| !uri.is_empty())
            .collect::<Vec<_>>();
        let website_url = uris
            .first()
            .cloned()
            .unwrap_or_else(|| self.name.trim().to_owned());
        let mut metadata = Vec::new();
        if let Ok(name) = (SourceLabelMetadata {
            key: "name",
            label: &self.name,
            website_url: &website_url,
        })
        .entry()
        {
            metadata.push(name);
        }
        metadata.push(("totp".to_owned(), String::from(login.totp)));
        metadata.extend(
            uris.into_iter()
                .skip(1)
                .enumerate()
                .map(|(index, uri)| (format!("uri[{}]", index + 2), uri)),
        );
        metadata.extend(
            BitwardenFields {
                fields: self.fields,
            }
            .metadata(),
        );
        let mut notes = String::from(self.notes);
        BitwardenNotes { notes: &mut notes }.append(metadata);

        ImportItemDisposition::Imported(SecretValue::Login(LoginSecret {
            website_url: website_url.trim().to_owned(),
            username: String::from(login.username),
            password: String::from(login.password),
            notes,
        }))
    }
}
impl BitwardenItem {
    fn card(self) -> ImportItemDisposition {
        let BitwardenCardPayload::Card(card) = self.card else {
            return ImportItemDisposition::Skipped(ImportSkipReason::IncompletePayload);
        };
        let mut notes = zeroize::Zeroizing::new(String::from(self.notes));
        let mut metadata = BitwardenFields {
            fields: self.fields,
        }
        .metadata();
        if !card.brand.trim().is_empty() {
            metadata.insert(0, ("brand".to_owned(), String::from(card.brand)));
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
            BitwardenItemKind::Login => self.login(),
            BitwardenItemKind::Note => {
                let mut notes = String::from(self.notes);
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
            BitwardenItemKind::Card => self.card(),
            BitwardenItemKind::Identity => self.identity.disposition(&self.name),
            BitwardenItemKind::Unsupported => {
                ImportItemDisposition::Skipped(ImportSkipReason::UnsupportedKind)
            }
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
                (key, String::from(field.value))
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

#[cfg(test)]
mod tests {
    use super::{BitwardenItems, BitwardenText};
    use crate::SecretValue;

    #[test]
    fn nullable_text_preserves_exact_strings_and_rejects_other_shapes() -> anyhow::Result<()> {
        assert_eq!(
            String::from(serde_json::from_str::<BitwardenText>("null")?),
            ""
        );
        assert_eq!(
            String::from(serde_json::from_str::<BitwardenText>(r#""  sécret 🔑  ""#)?),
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
