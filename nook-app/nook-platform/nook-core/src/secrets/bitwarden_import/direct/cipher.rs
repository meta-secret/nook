//! Provider-owned encrypted wire data. Keep ciphertext opaque until admission.
use super::super::{
    encryption::BitwardenEncryptionKey,
    items::{BitwardenUriUse, OpenedLoginFields},
};
use super::{BitwardenDirectImportError as Error, ProviderId};
use crate::LoginSecret;
use serde::{
    Deserialize, Deserializer,
    de::{self, IgnoredAny, SeqAccess, Visitor},
};
use std::{fmt, mem};
use url::Url;
use zeroize::Zeroizing;

const MAX_RECORDS: usize = 100_000;

pub(super) struct CipherBatch(pub(super) Vec<Cipher>);

impl<'de> Deserialize<'de> for CipherBatch {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BatchVisitor;
        impl<'de> Visitor<'de> for BatchVisitor {
            type Value = CipherBatch;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a bounded array of Bitwarden ciphers")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut rows = Vec::new();
                while let Some(row) = seq.next_element()? {
                    if rows.len() == MAX_RECORDS {
                        return Err(de::Error::custom("too many records"));
                    }
                    rows.push(row);
                }
                Ok(CipherBatch(rows))
            }
        }
        deserializer.deserialize_seq(BatchVisitor)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Cipher {
    id: Option<String>,
    #[serde(rename = "type")]
    kind: u32,
    organization_id: Option<String>,
    deleted_date: Option<String>,
    archived_date: Option<String>,
    partial_data: Option<IgnoredAny>,
    view_password: Option<bool>,
    reprompt: Option<u32>,
    attachments: Option<Vec<IgnoredAny>>,
    key: Option<String>,
    name: Option<String>,
    notes: Option<String>,
    fields: Option<Vec<CustomField>>,
    login: Option<Login>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Login {
    username: Option<String>,
    password: Option<String>,
    totp: Option<String>,
    uris: Option<Vec<Uri>>,
    fido2_credentials: Option<Vec<IgnoredAny>>,
}

#[derive(Deserialize)]
struct Uri {
    uri: Option<String>,
    #[serde(rename = "match")]
    match_rule: Option<u32>,
}
#[derive(Deserialize)]
struct CustomField {
    name: Option<String>,
    value: Option<String>,
}

pub(super) enum CipherDisposition {
    Deleted,
    Organization,
    Unsupported,
    Login(LoginSecret),
}

impl Cipher {
    pub(super) fn open(self, account: &BitwardenEncryptionKey) -> Result<CipherDisposition, Error> {
        if self.deleted_date.is_some() {
            return Ok(CipherDisposition::Deleted);
        }
        if self.organization_id.is_some() {
            return Ok(CipherDisposition::Organization);
        }
        if self.archived_date.is_some()
            || self.kind != 1
            || self.view_password == Some(false)
            || self.reprompt.is_some_and(|rule| rule != 0)
            || self.partial_data.is_some()
            || self.attachments.is_some_and(|files| !files.is_empty())
        {
            return Ok(CipherDisposition::Unsupported);
        }
        // The server omits these fields for newer opaque blobs. Never treat
        // an envelope lacking authorized login data as an empty credential.
        let (Some(name), Some(login)) = (self.name, self.login) else {
            return Ok(CipherDisposition::Unsupported);
        };
        if login.fido2_credentials.is_some_and(|keys| !keys.is_empty()) {
            return Ok(CipherDisposition::Unsupported);
        }
        let Some(id) = self.id.as_deref().and_then(ProviderId::parse) else {
            return Ok(CipherDisposition::Unsupported);
        };
        let item_key = self
            .key
            .as_deref()
            .map(|wrapped| account.unwrap_key(wrapped))
            .transpose()
            .map_err(|_| Error::DecryptionFailed)?;
        let key = item_key.as_ref().unwrap_or(account);
        let open = |field: Option<String>| -> Result<Zeroizing<String>, Error> {
            match field {
                Some(encoded) => key.decrypt(&encoded).map_err(|_| Error::DecryptionFailed),
                None => Ok(Zeroizing::new(String::new())),
            }
        };
        let mut name = open(Some(name))?;
        let mut notes = open(self.notes)?;
        let mut username = open(login.username)?;
        let mut password = open(login.password)?;
        let mut totp = open(login.totp)?;
        let uris = login
            .uris
            .into_iter()
            .flatten()
            .map(|entry| {
                let uri = open(entry.uri)?;
                // An inherited rule lives on the source client. Only an explicit
                // base-domain web URI can safely become a Nook autofill target.
                let usage = if entry.match_rule == Some(0)
                    && Url::parse(uri.trim())
                        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
                {
                    BitwardenUriUse::Website
                } else {
                    BitwardenUriUse::Note
                };
                Ok((usage, uri))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let fields = self
            .fields
            .into_iter()
            .flatten()
            .map(|field| Ok((open(field.name)?, open(field.value)?)))
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(CipherDisposition::Login(
            OpenedLoginFields {
                non_fillable_label: id.non_fillable_label(),
                name: mem::take(&mut *name),
                notes: mem::take(&mut *notes),
                username: mem::take(&mut *username),
                password: mem::take(&mut *password),
                totp: mem::take(&mut *totp),
                uris: uris
                    .into_iter()
                    .map(|(usage, mut uri)| (usage, mem::take(&mut *uri)))
                    .collect(),
                custom: fields
                    .into_iter()
                    .map(|(mut name, mut value)| (mem::take(&mut *name), mem::take(&mut *value)))
                    .collect(),
            }
            .into_login(),
        ))
    }
}
