#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Bitwarden plaintext items, nullable text and ordered metadata conversion.
mod identity;
mod passkeys;
use super::super::import_support::{ImportMetadata, ImportMetadataEntry, SourceLabelMetadata};
use super::{BitwardenImportError, BitwardenImportPlan};
use crate::CreditCardFields;
use crate::secrets::import_support::{ImportItemDisposition, ImportSkipReason};
use crate::{
    CreditCardSecret, LoginSecret, SecretImportUnsupportedRecordCount, SecretValue,
    SecureNoteSecret,
};
use identity::BitwardenIdentityPayload;
use nook_auth2::JsonInputError;
use passkeys::{BitwardenPasskeys, ConvertedCredentials};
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

struct BitwardenLoginRecord {
    description: BitwardenDescription,
    login: BitwardenLogin,
}

/// The wire declaration is the only place where the discriminant and
/// payload can disagree. No downstream branch accepts unrelated fields.
#[derive(Deserialize)]
#[serde(from = "BitwardenWireItem")]
enum BitwardenItem {
    Login(BitwardenLoginRecord),
    Note(BitwardenDescription),
    Card {
        description: BitwardenDescription,
        card: BitwardenCard,
    },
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
                BitwardenLoginPayload::Login(login) => {
                    Self::Login(BitwardenLoginRecord { description, login })
                }
                BitwardenLoginPayload::Undeclared(()) => {
                    Self::Skipped(ImportSkipReason::IncompletePayload)
                }
            },
            BitwardenItemKind::Note => Self::Note(description),
            BitwardenItemKind::Card => match card {
                BitwardenCardPayload::Card(card) => Self::Card { description, card },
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

    fn try_from(json: &str) -> Result<Self, Self::Error> {
        let wire: BitwardenItemsWire = serde_json::from_str(json).map_err(JsonInputError::from)?;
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
        let mut skipped_passkeys = SecretImportUnsupportedRecordCount::default();
        for item in self.items {
            let disposition = match item {
                BitwardenItem::Login(login) => {
                    skipped_passkeys =
                        skipped_passkeys.plus(login.classify().append(&mut converted));
                    continue;
                }
                BitwardenItem::Card { description, card } => description.card(card),
                BitwardenItem::Note(description) => {
                    ImportItemDisposition::Imported(description.note())
                }
                BitwardenItem::Identity { name, identity } => identity.disposition(&name),
                BitwardenItem::Skipped(reason) => ImportItemDisposition::Skipped(reason),
            };
            skipped_unsupported += disposition.append(&mut converted);
        }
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
    Independent {
        login: LoginSecret,
        credentials: ConvertedCredentials,
    },
    PasskeysOnly(ConvertedCredentials),
}
impl BitwardenLoginDisposition {
    #[must_use]
    fn append(self, items: &mut Vec<SecretValue>) -> SecretImportUnsupportedRecordCount {
        let credentials = match self {
            Self::Independent { login, credentials } => {
                items.push(SecretValue::Login(login));
                credentials
            }
            Self::PasskeysOnly(credentials) => credentials,
        };
        items.extend(credentials.records.into_iter().map(SecretValue::Passkey));
        credentials.skipped.into()
    }
}
impl BitwardenLoginRecord {
    fn classify(self) -> BitwardenLoginDisposition {
        let Self {
            mut description,
            mut login,
        } = self;
        let credentials = login.passkeys.convert(&login.username);
        let mut sites = login
            .uris
            .iter()
            .map(|entry| entry.uri.trim())
            .filter(|site| !site.is_empty())
            .peekable();
        let website_url = sites.next().unwrap_or_else(|| description.name.trim());
        let extra_field = description
            .fields
            .iter()
            .find(|field| !field.value.trim().is_empty());
        let repeated = credentials
            .records
            .iter()
            .find(|key| key.user_name == *login.username);
        // Without a credential declaration even an empty login remains a
        // login. A passkey may repeat its account and the first site.
        if let ([_, ..], _) | ([], 1..) = (credentials.records.as_slice(), credentials.skipped)
            && let ("", "", "", None, None) = (
                login.password.as_str(),
                login.totp.trim(),
                description.notes.trim(),
                sites.peek(),
                extra_field,
            )
            && let ("", _) | (_, Some(_)) = (login.username.trim(), repeated)
        {
            return BitwardenLoginDisposition::PasskeysOnly(credentials);
        }

        let mut metadata = Vec::new();
        if let Ok(name) = ImportMetadataEntry::try_from(SourceLabelMetadata {
            key: "name",
            label: &description.name,
            website_url,
        }) {
            metadata.push(name);
        }
        metadata.push(ImportMetadataEntry {
            key: "totp".to_owned().into(),
            value: mem::take(&mut *login.totp).into(),
        });
        metadata.extend(sites.enumerate().map(|(index, uri)| ImportMetadataEntry {
            key: format!("uri[{}]", index + 2).into(),
            value: uri.to_owned().into(),
        }));
        metadata.extend(Vec::from(BitwardenFields {
            fields: description.fields,
        }));
        let mut login = LoginSecret {
            website_url: website_url.to_owned(),
            username: mem::take(&mut *login.username),
            password: mem::take(&mut *login.password),
            notes: mem::take(&mut *description.notes),
        };
        BitwardenNotes {
            notes: &mut login.notes,
        }
        .append(metadata);
        BitwardenLoginDisposition::Independent { login, credentials }
    }
}
impl BitwardenDescription {
    fn note(mut self) -> SecretValue {
        BitwardenNotes {
            notes: &mut self.notes,
        }
        .append(Vec::from(BitwardenFields {
            fields: self.fields,
        }));
        SecretValue::SecureNote(SecureNoteSecret {
            title: self.name.trim().to_owned(),
            note: mem::take(&mut *self.notes),
        })
    }
    fn card(self, mut card: BitwardenCard) -> ImportItemDisposition {
        let mut notes = self.notes;
        let mut metadata = Vec::from(BitwardenFields {
            fields: self.fields,
        });
        if !card.brand.trim().is_empty() {
            metadata.insert(
                0,
                ImportMetadataEntry {
                    key: "brand".to_owned().into(),
                    value: mem::take(&mut *card.brand).into(),
                },
            );
        }
        BitwardenNotes { notes: &mut notes }.append(metadata);
        CreditCardSecret::try_from(CreditCardFields {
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
impl From<BitwardenFields> for Vec<ImportMetadataEntry> {
    fn from(input: BitwardenFields) -> Self {
        input
            .fields
            .into_iter()
            .enumerate()
            .map(|(index, mut field)| {
                let name = field.name.trim();
                let key = if name.is_empty() {
                    format!("field[{}]", index + 1)
                } else {
                    format!("field.{name}")
                };
                ImportMetadataEntry {
                    key: key.into(),
                    value: mem::take(&mut *field.value).into(),
                }
            })
            .collect()
    }
}
struct BitwardenNotes<'a> {
    notes: &'a mut String,
}
impl BitwardenNotes<'_> {
    fn append(self, metadata: impl IntoIterator<Item = ImportMetadataEntry>) {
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

    #[test]
    fn login_conversion_keeps_credential_bytes_and_trimmed_url() -> anyhow::Result<()> {
        let json = r#"{"items":[{"type":1,"name":"Title","login":{"username":"  alice  ","password":"  sécret 🔑  ","uris":[{"uri":"  https://example.com  "}]}}]}"#;
        let plan = BitwardenItems::try_from(json)?.plan();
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
