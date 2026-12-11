//! Independent reader of the login subset of Proton Pass item-v1.proto.
//! <https://github.com/ProtonMail/WebClients/blob/main/packages/pass/types/protobuf/protos/item-v1.proto>

use super::ProtonImportError as Error;
use nook_core::LoginSecret;
use prost::encoding::{WireType, decode_key};
use prost::{Message, decode_length_delimiter};
use sha2::{Digest, Sha256};
use std::{fmt::Write, mem};
use zeroize::{Zeroize, ZeroizeOnDrop};

const MAX_BYTES: usize = 1024 * 1024;
const MAX_URLS: usize = 1024;

pub(super) struct LoginContent;

impl LoginContent {
    pub(super) fn decode(plaintext: &[u8], stable_id: &str) -> Result<Option<LoginSecret>, Error> {
        if plaintext.len() > MAX_BYTES {
            return Err(Error::LimitExceeded);
        }
        if stable_id.is_empty() {
            return Err(Error::InvalidResponse);
        }
        let mut item = Item::decode(plaintext).map_err(|_| Error::InvalidResponse)?;
        let metadata = item.metadata.as_mut().ok_or(Error::InvalidResponse)?;
        let mut content = item.content.as_deref().ok_or(Error::InvalidResponse)?;
        // Content is a oneof. Never reinterpret another item type as a login,
        // including when a second conflicting variant follows the first.
        let (tag, wire) = decode_key(&mut content).map_err(|_| Error::InvalidResponse)?;
        if wire != WireType::LengthDelimited
            || decode_length_delimiter(&mut content).map_err(|_| Error::InvalidResponse)?
                != content.len()
        {
            return Err(Error::InvalidResponse);
        }
        if tag != 3 {
            return Ok(None);
        }
        let mut login = Login::decode(content).map_err(|_| Error::InvalidResponse)?;
        if login.rules.len().max(login.urls.len()) > MAX_URLS {
            return Err(Error::LimitExceeded);
        }
        if !item.extras.is_empty()
            || item
                .platform
                .as_ref()
                .and_then(|platform| platform.android.as_ref())
                .is_some_and(|android| !android.apps.is_empty())
            || !login.passkeys.is_empty()
            || [&login.username, &login.email, &login.password, &login.totp]
                .iter()
                .all(|s| s.is_empty())
        {
            return Ok(None);
        }
        login.take_secret(metadata, stable_id).map(Some)
    }
}

#[derive(Message, Zeroize, ZeroizeOnDrop)]
#[prost(skip_debug)]
struct Item {
    #[prost(message, optional, tag = "1")]
    metadata: Option<Metadata>,
    #[prost(bytes = "vec", optional, tag = "2")]
    content: Option<Vec<u8>>,
    #[prost(message, optional, tag = "3")]
    platform: Option<Platform>,
    #[prost(bytes = "vec", repeated, tag = "4")]
    extras: Vec<Vec<u8>>,
}

#[derive(Message, Zeroize, ZeroizeOnDrop)]
#[prost(skip_debug)]
struct Metadata {
    #[prost(string, tag = "1")]
    name: String,
    #[prost(string, tag = "2")]
    note: String,
}

#[derive(Message, Zeroize, ZeroizeOnDrop)]
#[prost(skip_debug)]
struct Platform {
    #[prost(message, optional, tag = "1")]
    android: Option<Android>,
}

#[derive(Message, Zeroize, ZeroizeOnDrop)]
#[prost(skip_debug)]
struct Android {
    #[prost(bytes = "vec", repeated, tag = "1")]
    apps: Vec<Vec<u8>>,
}

#[derive(Message, Zeroize, ZeroizeOnDrop)]
#[prost(skip_debug)]
struct Login {
    #[prost(string, tag = "1")]
    email: String,
    #[prost(string, tag = "2")]
    password: String,
    #[prost(string, repeated, tag = "3")]
    urls: Vec<String>,
    #[prost(string, tag = "4")]
    totp: String,
    #[prost(bytes = "vec", repeated, tag = "5")]
    passkeys: Vec<Vec<u8>>,
    #[prost(string, tag = "6")]
    username: String,
    #[prost(message, repeated, tag = "7")]
    rules: Vec<Rule>,
}

#[derive(Message, Zeroize, ZeroizeOnDrop)]
#[prost(skip_debug)]
struct Rule {
    #[prost(string, tag = "1")]
    url: String,
    #[prost(int32, tag = "2")]
    mode: i32,
}

impl Login {
    fn take_secret(
        &mut self,
        metadata: &mut Metadata,
        stable_id: &str,
    ) -> Result<LoginSecret, Error> {
        // Even the default rule can constrain protocol/port on the user's
        // device. Keep these values for display only. Notes do not contribute
        // to Nook fingerprints, so distinguish reused credentials by item.
        // Titles can change without changing the identity of the source login.
        let mut website_url = String::from("Proton Pass · ");
        for byte in Sha256::digest(stable_id.as_bytes()) {
            write!(website_url, "{byte:02x}").map_err(|_| Error::InvalidResponse)?;
        }
        let mut notes = mem::take(&mut metadata.note);
        if !notes.is_empty() {
            notes.push_str("\n\n");
        }
        notes.push_str("## Proton Pass\n- name: ");
        notes.push_str(&metadata.name);
        let username = if self.username.is_empty() {
            mem::take(&mut self.email)
        } else {
            if !self.email.is_empty() && self.email != self.username {
                notes.push_str("\n- email: ");
                notes.push_str(&self.email);
            }
            mem::take(&mut self.username)
        };
        if !self.totp.is_empty() {
            notes.push_str("\n- totp: ");
            notes.push_str(&self.totp);
        }
        // The legacy list is a lossy projection when structured rules exist.
        if self.rules.is_empty() {
            for (index, url) in self.urls.iter().enumerate() {
                write!(notes, "\n- url[{}]: ", index + 1).map_err(|_| Error::InvalidResponse)?;
                notes.push_str(url);
            }
        } else {
            for (index, rule) in self.rules.iter().enumerate() {
                write!(notes, "\n- url[{}] (mode {}): ", index + 1, rule.mode)
                    .map_err(|_| Error::InvalidResponse)?;
                notes.push_str(&rule.url);
            }
        }
        Ok(LoginSecret {
            website_url,
            username,
            password: mem::take(&mut self.password),
            notes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, LoginContent, MAX_BYTES};
    use nook_core::{
        LoginHostMatch, LoginHostMatchRequest, SecretValue, SymmetricKey, WebsiteHost,
    };
    use url::Url;

    // Synthetic, hand-encoded item-v1 bytes independent of the reader.
    const LEGACY: &[u8] = b"\x0a\x03\x0a\x01A\x12\x08\x1a\x06\x0a\x01e\x12\x01p";

    #[test]
    fn email_fallback_and_stable_identity_distinguish_reused_credentials() -> anyhow::Result<()> {
        let key = SymmetricKey::parse(&"a".repeat(64))?;
        let read = |id| -> anyhow::Result<_> {
            let login = LoginContent::decode(LEGACY, id)?
                .ok_or_else(|| anyhow::anyhow!("missing login"))?;
            assert_eq!(login.username, "e");
            assert_eq!(login.password, "p");
            Ok(SecretValue::Login(login).import_fingerprint(&key)?)
        };
        assert_eq!(read("vault:one")?, read("vault:one")?);
        assert_ne!(read("vault:one")?, read("vault:two")?);
        Ok(())
    }

    #[test]
    fn modern_rules_and_secondary_fields_survive_without_creating_fill_targets()
    -> anyhow::Result<()> {
        let item = b"\x0a\x10\x0a\x09https://A\x12\x03msg\x12\x27\x1a\x25\x0a\x01e\x12\x03 p \x1a\x03old\x22\x03otp\x32\x01u\x3a\x06\x0a\x02/a\x10\x02\x3a\x06\x0a\x02/b\x10\x7f";
        let login = LoginContent::decode(item, "vault:item")?
            .ok_or_else(|| anyhow::anyhow!("missing login"))?;
        assert_eq!(login.username, "u");
        assert_eq!(login.password, " p ");
        assert_eq!(
            login.notes,
            "msg\n\n## Proton Pass\n- name: https://A\n- email: e\n- totp: otp\n- url[1] (mode 2): /a\n- url[2] (mode 127): /b"
        );
        assert!(WebsiteHost::normalize(&login.website_url).is_err());
        assert!(Url::parse(&login.website_url).is_err());
        assert_eq!(
            LoginHostMatchRequest {
                website_url: &login.website_url,
                origin: "https://a"
            }
            .assess(),
            LoginHostMatch::Unmatched
        );
        Ok(())
    }

    #[test]
    fn unsupported_content_is_distinct_from_invalid_envelopes() -> anyhow::Result<()> {
        for item in [
            b"\x0a\x00\x12\x02\x12\x00".as_slice(),
            b"\x0a\x00\x12\x02\x1a\x00",
            b"\x0a\x00\x12\x07\x1a\x05\x12\x01p\x2a\x00",
        ] {
            assert!(LoginContent::decode(item, "v:i")?.is_none());
        }
        for suffix in [b"\x22\x00".as_slice(), b"\x1a\x04\x0a\x02\x0a\x00"] {
            assert!(LoginContent::decode(&[LEGACY, suffix].concat(), "v:i")?.is_none());
        }
        for item in [
            b"".as_slice(),
            b"\x0a\x00",
            b"\x0a\x00\x12\x02\x1a\x01",
            b"\x0a\x00\x12\x04\x1a\x00\x12\x00",
        ] {
            assert!(matches!(
                LoginContent::decode(item, "v:i"),
                Err(Error::InvalidResponse)
            ));
        }
        assert!(matches!(
            LoginContent::decode(&vec![0; MAX_BYTES + 1], "v:i"),
            Err(Error::LimitExceeded)
        ));
        Ok(())
    }

    #[test]
    fn renaming_a_source_login_keeps_its_import_identity() -> anyhow::Result<()> {
        let key = SymmetricKey::parse(&"a".repeat(64))?;
        let renamed = b"\x0a\x03\x0a\x01B\x12\x08\x1a\x06\x0a\x01e\x12\x01p";
        let read = |bytes: &[u8]| -> anyhow::Result<_> {
            Ok(SecretValue::Login(
                LoginContent::decode(bytes, "vault:one")?
                    .ok_or_else(|| anyhow::anyhow!("missing login"))?,
            ))
        };
        let first = read(LEGACY)?;
        let second = read(renamed)?;
        assert_eq!(
            first.import_fingerprint(&key)?,
            second.import_fingerprint(&key)?
        );
        assert_eq!(
            first.identity_fingerprint(&key)?,
            second.identity_fingerprint(&key)?
        );
        let merged = first.reconcile_import(&second)?;
        assert_eq!(
            merged.import_fingerprint(&key)?,
            first.import_fingerprint(&key)?
        );
        assert!(matches!(second, SecretValue::Login(login) if login.notes.contains("- name: B")));
        Ok(())
    }
}
