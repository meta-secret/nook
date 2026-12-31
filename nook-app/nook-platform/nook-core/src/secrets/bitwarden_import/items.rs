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
use zeroize::Zeroizing;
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
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BitwardenWireItem {
    #[serde(rename = "type")]
    item_type: BitwardenItemKind,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    name: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    notes: Zeroizing<String>,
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
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    cardholder_name: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    brand: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    number: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    exp_month: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    exp_year: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    code: Zeroizing<String>,
}

#[derive(Deserialize)]
struct BitwardenLogin {
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    username: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    password: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    totp: Zeroizing<String>,
    #[serde(default)]
    uris: Vec<BitwardenUri>,
    #[serde(default, rename = "fido2Credentials")]
    passkeys: BitwardenPasskeys,
}

#[derive(Deserialize)]
struct BitwardenField {
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    name: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    value: Zeroizing<String>,
}

#[derive(Deserialize)]
struct BitwardenUri {
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    uri: Zeroizing<String>,
}

#[derive(Deserialize)]
struct BitwardenItemsWire {
    #[serde(default)]
    items: BitwardenItemsDeclaration,
}

impl BitwardenItemsWire {
    // Null and omitted text mean empty. Other JSON types must never be coerced.
    fn nullable_text<'de, D: serde::Deserializer<'de>>(
        input: D,
    ) -> Result<Zeroizing<String>, D::Error> {
        let text = Option::<String>::deserialize(input)?;
        Ok(Zeroizing::new(text.unwrap_or_default()))
    }
}

struct BitwardenDescription {
    name: Zeroizing<String>,
    notes: Zeroizing<String>,
    fields: Vec<BitwardenField>,
}

/// The wire declaration is the only place where the discriminant and
/// payload can disagree. No downstream branch accepts unrelated fields.
#[derive(Deserialize)]
#[serde(from = "BitwardenWireItem")]
enum BitwardenItem {
    Login(BitwardenDescription, BitwardenLogin),
    Note(BitwardenDescription),
    Card(BitwardenDescription, BitwardenCard),
    Identity {
        name: Zeroizing<String>,
        identity: Box<identity::BitwardenIdentity>,
    },
    Skipped(ImportSkipReason),
}

impl From<BitwardenWireItem> for BitwardenItem {
    fn from(wire: BitwardenWireItem) -> Self {
        let BitwardenWireItem {
            item_type,
            name,
            notes,
            fields,
            login,
            card,
            identity,
        } = wire;
        let description = BitwardenDescription {
            name,
            notes,
            fields,
        };
        match item_type {
            BitwardenItemKind::Login => match login {
                BitwardenLoginPayload::Login(login) => Self::Login(description, login),
                BitwardenLoginPayload::Undeclared(()) => {
                    Self::Skipped(ImportSkipReason::IncompletePayload)
                }
            },
            BitwardenItemKind::Note => Self::Note(description),
            BitwardenItemKind::Card => match card {
                BitwardenCardPayload::Card(card) => Self::Card(description, card),
                BitwardenCardPayload::Undeclared(()) => {
                    Self::Skipped(ImportSkipReason::IncompletePayload)
                }
            },
            BitwardenItemKind::Identity => match identity {
                BitwardenIdentityPayload::Identity(identity) => Self::Identity {
                    name: description.name,
                    identity,
                },
                BitwardenIdentityPayload::Undeclared(()) => {
                    Self::Skipped(ImportSkipReason::IncompletePayload)
                }
            },
            BitwardenItemKind::Unsupported => Self::Skipped(ImportSkipReason::UnsupportedKind),
        }
    }
}
pub(super) struct BitwardenItems {
    items: Vec<BitwardenItem>,
}
impl TryFrom<&str> for BitwardenItems {
    type Error = BitwardenImportError;
    fn try_from(json: &str) -> Result<Self, BitwardenImportError> {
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
}
impl BitwardenItems {
    #[must_use]
    pub(super) fn plan(self) -> BitwardenImportPlan {
        let source_count = self.items.len();
        let mut converted = Vec::new();
        let mut skipped_unsupported = 0;
        let mut skipped_passkeys = 0;
        for item in self.items {
            let disposition = match item {
                BitwardenItem::Login(description, mut login) => {
                    let credentials = mem::take(&mut login.passkeys).convert(&login.username);
                    skipped_passkeys += credentials.skipped;
                    if let BitwardenLoginDisposition::Independent(login) =
                        description.classify(login, &credentials)
                    {
                        converted.push(SecretValue::Login(login));
                    }
                    converted.extend(credentials.records);
                    continue;
                }
                BitwardenItem::Card(description, card) => description.card(card),
                BitwardenItem::Note(description) => {
                    ImportItemDisposition::Imported(description.note())
                }
                BitwardenItem::Identity { name, identity } => identity.disposition(&name),
                BitwardenItem::Skipped(reason) => ImportItemDisposition::Skipped(reason),
            };
            skipped_unsupported += disposition.append(&mut converted);
        }
        let skipped_passkeys = skipped_passkeys.into();
        BitwardenImportPlan {
            items: converted,
            source_count: source_count.into(),
            skipped_unsupported: crate::SecretImportUnsupportedRecordCount::from(
                skipped_unsupported,
            )
            .plus(skipped_passkeys),
            skipped_passkeys,
        }
    }
}

enum BitwardenLoginDisposition {
    Independent(LoginSecret),
    PasskeysOnly,
}

impl BitwardenDescription {
    fn classify(
        self,
        login: BitwardenLogin,
        credentials: &passkeys::ConvertedCredentials,
    ) -> BitwardenLoginDisposition {
        // Only omit a login when a passkey is present and the account and
        // site are the only information repeated from that passkey.
        let passkeys = match (credentials.records.as_slice(), credentials.skipped) {
            ([], 0) => return BitwardenLoginDisposition::Independent(self.login(login)),
            (records, _) => records,
        };
        let mut sites = login
            .uris
            .iter()
            .map(|entry| entry.uri.trim())
            .filter(|site| !site.is_empty());
        let extra_field = self
            .fields
            .iter()
            .find(|field| !field.value.trim().is_empty());
        if let ("", "", "", None, None) = (
            login.password.as_str(),
            login.totp.trim(),
            self.notes.trim(),
            sites.nth(1),
            extra_field,
        ) {
            let repeated = passkeys.iter().find_map(|value| match value {
                SecretValue::Passkey(key) if key.user_name == *login.username => Some(key),
                _ => None,
            });
            if let ("", _) | (_, Some(_)) = (login.username.trim(), repeated) {
                return BitwardenLoginDisposition::PasskeysOnly;
            }
        }
        BitwardenLoginDisposition::Independent(self.login(login))
    }
    fn login(mut self, mut login: BitwardenLogin) -> LoginSecret {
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
        metadata.push(("totp".to_owned(), mem::take(&mut *login.totp)));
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
        let mut notes = mem::take(&mut *self.notes);
        BitwardenNotes { notes: &mut notes }.append(metadata);

        LoginSecret {
            website_url: website_url.trim().to_owned(),
            username: mem::take(&mut *login.username),
            password: mem::take(&mut *login.password),
            notes,
        }
    }

    fn note(mut self) -> SecretValue {
        BitwardenNotes {
            notes: &mut self.notes,
        }
        .append(
            BitwardenFields {
                fields: self.fields,
            }
            .metadata(),
        );
        SecretValue::SecureNote(SecureNoteSecret {
            title: self.name.trim().to_owned(),
            note: mem::take(&mut *self.notes),
        })
    }
    fn card(self, mut card: BitwardenCard) -> ImportItemDisposition {
        let mut notes = self.notes;
        let mut metadata = BitwardenFields {
            fields: self.fields,
        }
        .metadata();
        if !card.brand.trim().is_empty() {
            metadata.insert(0, ("brand".to_owned(), mem::take(&mut *card.brand)));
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

struct BitwardenFields {
    fields: Vec<BitwardenField>,
}
impl BitwardenFields {
    fn metadata(self) -> Vec<(String, String)> {
        self.fields
            .into_iter()
            .enumerate()
            .map(|(index, mut field)| {
                let name = field.name.trim();
                let key = if name.is_empty() {
                    format!("field[{}]", index + 1)
                } else {
                    format!("field.{name}")
                };
                (key, mem::take(&mut *field.value))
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
    use super::BitwardenItems;
    use crate::SecretValue;

    #[test]
    fn nullable_text_preserves_exact_strings_and_rejects_other_shapes() -> anyhow::Result<()> {
        let json = r#"{"items":[{"type":1,"name":"Example","notes":null,"login":{"username":null,"password":"  sécret 🔑  ","totp":null,"uris":[{"uri":null}]}}]}"#;
        let plan = BitwardenItems::try_from(json)?.plan();
        assert!(
            matches!(plan.items.as_slice(),[SecretValue::Login(login)] if login.website_url=="Example" && login.username.is_empty() && login.notes.is_empty() && login.password=="  sécret 🔑  ")
        );
        for malformed in ["false", "42", "[]", "{}"] {
            let export =
                format!(r#"{{"items":[{{"type":1,"login":{{"password":{malformed}}}}}]}}"#);
            assert!(BitwardenItems::try_from(export.as_str()).is_err());
        }
        Ok(())
    }
}
