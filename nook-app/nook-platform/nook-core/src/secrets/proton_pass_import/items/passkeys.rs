#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
// Proton WebClients item-proto.transformer.ts exports standard Base64.
// proton-pass-common passkey_handling.rs wraps a named MessagePack
// ProtonPassKey (protonpasskey.rs) inside another named MessagePack map.
use super::ProtonPassItemData;
use crate::SecretValue;
use crate::secrets::passkey_import::{ImportedEs256Key, PasskeyImport};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde::{
    Deserialize,
    de::{DeserializeOwned, IgnoredAny},
};
use std::{fmt, io::Cursor};
use zeroize::{ZeroizeOnDrop, Zeroizing};

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum ProtonPasskeys {
    Entries(Vec<Entry>),
    Absent(()),
    Malformed(IgnoredAny),
}

impl Default for ProtonPasskeys {
    fn default() -> Self {
        Self::Absent(())
    }
}

impl fmt::Debug for ProtonPasskeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProtonPasskeys([REDACTED])")
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Entry {
    Key(Box<ExportedKey>),
    Malformed(IgnoredAny),
}

#[derive(Deserialize, ZeroizeOnDrop)]
struct Encoded(String);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ExportedKey {
    content: Encoded,
    credential_id: String,
    rp_id: String,
    #[serde(default)]
    rp_name: String,
    #[serde(default)]
    user_name: String,
    #[serde(default)]
    user_display_name: String,
    user_handle: String,
    #[serde(default)]
    user_id: String,
    #[serde(default, rename = "keyId")]
    _key_id: IgnoredAny,
    #[serde(default, rename = "domain")]
    _domain: IgnoredAny,
    #[serde(default, rename = "createTime")]
    _create_time: IgnoredAny,
    #[serde(default, rename = "note")]
    _note: IgnoredAny,
    #[serde(default, rename = "creationData")]
    _creation_data: IgnoredAny,
}

pub(super) struct Converted {
    pub(super) records: Vec<SecretValue>,
    pub(super) skipped: usize,
}

impl Converted {
    pub(super) fn keep_login(&self, data: &ProtonPassItemData) -> bool {
        let content = &data.content;
        self.records.is_empty() && self.skipped == 0
            || !content.password.is_empty()
            || !content.totp_uri.trim().is_empty()
            || !data.metadata.note.trim().is_empty()
            || !data.extra_fields.is_empty()
            || content
                .urls
                .iter()
                .filter(|url| !url.trim().is_empty())
                .nth(1)
                .is_some()
            || [
                &content.item_username,
                &content.username,
                &content.item_email,
            ]
            .into_iter()
            .any(|name| {
                !name.trim().is_empty()
                    && !self.records.iter().any(
                        |v| matches!(v, SecretValue::Passkey(key) if key.user_name == name.trim()),
                    )
            })
    }
}

impl ProtonPasskeys {
    pub(super) fn convert(self) -> Converted {
        let mut result = Converted {
            records: Vec::new(),
            skipped: 0,
        };
        match self {
            Self::Entries(entries) => {
                for entry in entries {
                    match entry {
                        Entry::Key(key) => match key.convert() {
                            Some(value) => result.records.push(value),
                            None => result.skipped += 1,
                        },
                        Entry::Malformed(_) => result.skipped += 1,
                    }
                }
            }
            Self::Malformed(_) => result.skipped += 1,
            Self::Absent(()) => {}
        }
        result
    }
}

#[derive(Deserialize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
struct Envelope {
    v: u8,
    c: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credential {
    key: Key,
    cid: Vec<u8>,
    rid: String,
    uhd: Vec<u8>,
    cnt: Option<u32>,
    #[serde(default, rename = "ext")]
    _extensions: EmptyExtensions,
    #[serde(default, rename = "un")]
    _username: Option<String>,
    #[serde(default, rename = "udn")]
    _display_name: Option<String>,
}

// A non-null HMAC secret requires PRF state that Nook cannot preserve.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyExtensions {
    #[serde(default, rename = "hmac_secret")]
    _hmac_secret: (),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    kty: Assignment,
    alg: Assignment,
    #[serde(rename = "kid")]
    _kid: [u8; 0],
    #[serde(rename = "kops")]
    _kops: [u8; 0],
    #[serde(rename = "biv")]
    _biv: [u8; 0],
    par: [(Label, Parameter); 4],
}

#[derive(Deserialize)]
#[serde(tag = "t", content = "c", deny_unknown_fields)]
enum Assignment {
    #[serde(rename = "assign")]
    Assigned(String),
}

#[derive(Deserialize)]
#[serde(tag = "t", content = "c", deny_unknown_fields)]
enum Label {
    #[serde(rename = "int")]
    Integer(i64),
}

#[derive(Deserialize, ZeroizeOnDrop)]
#[serde(tag = "t", content = "c", deny_unknown_fields)]
enum Parameter {
    #[serde(rename = "int")]
    Integer { inner: [u8; 16] },
    #[serde(rename = "bytes")]
    Bytes([u8; 32]),
}

impl Key {
    fn coordinates(&self) -> Option<ImportedEs256Key<'_>> {
        let (Assignment::Assigned(kty), Assignment::Assigned(alg)) = (&self.kty, &self.alg);
        if kty != "EC2" || alg != "ES256" {
            return None;
        }
        let mut coordinates = [None; 3];
        let mut p256 = false;
        for (Label::Integer(label), param) in &self.par {
            match (*label, param) {
                (-1, Parameter::Integer { inner }) if i128::from_le_bytes(*inner) == 1 => {
                    p256 = true;
                }
                (-2, Parameter::Bytes(bytes)) => coordinates[0] = Some(bytes),
                (-3, Parameter::Bytes(bytes)) => coordinates[1] = Some(bytes),
                (-4, Parameter::Bytes(bytes)) => coordinates[2] = Some(bytes),
                _ => return None,
            }
        }
        if !p256 {
            return None;
        }
        let [x, y, scalar] = coordinates;
        Some(ImportedEs256Key::Coordinates {
            scalar: scalar?,
            x: x?,
            y: y?,
        })
    }
}

impl ExportedKey {
    fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
        if bytes.len() > 16 * 1024 {
            return None;
        }
        let mut decoder = rmp_serde::Deserializer::new(Cursor::new(bytes));
        decoder.set_max_depth(12);
        let value = T::deserialize(&mut decoder).ok()?;
        (decoder.position() == bytes.len() as u64).then_some(value)
    }

    fn convert(&self) -> Option<SecretValue> {
        if self.content.0.len() > 24 * 1024 {
            return None;
        }
        let bytes = Zeroizing::new(STANDARD.decode(&self.content.0).ok()?);
        let envelope: Envelope = Self::decode(&bytes)?;
        if envelope.v != 1 {
            return None;
        }
        let credential: Credential = Self::decode(&envelope.c)?;
        if self.rp_id != credential.rid
            || self.credential_id != STANDARD.encode(&credential.cid)
            || self.user_handle != STANDARD.encode(&credential.uhd)
            || (!self.user_id.is_empty() && self.user_id != self.user_handle)
        {
            return None;
        }
        PasskeyImport {
            rp_id: &credential.rid,
            rp_name: &self.rp_name,
            credential_id: &URL_SAFE_NO_PAD.encode(&credential.cid),
            user_handle: &URL_SAFE_NO_PAD.encode(&credential.uhd),
            user_name: &self.user_name,
            user_display_name: &self.user_display_name,
            key: credential.key.coordinates()?,
            signature_count: credential.cnt.unwrap_or_default(),
        }
        .into_secret()
        .ok()
        .map(SecretValue::Passkey)
    }
}

#[cfg(test)]
mod tests {
    use crate::{ProtonPassImportInput, ProtonPassImportPlan, SecretValue};
    use anyhow::Context as _;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use serde_json::{Value, json};

    struct Synthetic;
    impl Synthetic {
        fn key() -> anyhow::Result<Value> {
            Ok(serde_json::from_str(include_str!(
                "../../fixtures/synthetic_proton_passkey.json"
            ))?)
        }

        fn plan(content: &Value) -> anyhow::Result<ProtonPassImportPlan> {
            let bytes = serde_json::to_vec(&json!({"vaults":{"a":{"items":[{"data":{
                "type":"login", "content":content
            }}]}}}))?;
            Ok(ProtonPassImportInput::from_bytes(&bytes).plan()?)
        }

        fn modified(
            changes: impl IntoIterator<Item = (&'static str, Value)>,
        ) -> anyhow::Result<Value> {
            let mut key = Self::key()?;
            let envelope: Value = rmp_serde::from_slice(
                &STANDARD.decode(
                    key.get("content")
                        .and_then(Value::as_str)
                        .context("missing content")?,
                )?,
            )?;
            let bytes: Vec<u8> =
                serde_json::from_value(envelope.get("c").context("missing envelope")?.clone())?;
            let mut credential: Value = rmp_serde::from_slice(&bytes)?;
            for (path, value) in changes {
                *credential
                    .pointer_mut(path)
                    .context("missing fixture member")? = value;
            }
            *key.get_mut("content").context("missing content")? =
                json!(STANDARD.encode(rmp_serde::to_vec_named(&json!({
                    "v":1, "c":rmp_serde::to_vec_named(&credential)?
                }))?));
            Ok(key)
        }
    }

    #[test]
    fn independent_messagepack_export_imports_without_an_empty_login() -> anyhow::Result<()> {
        let key = Synthetic::key()?;
        let plan = Synthetic::plan(&json!({"itemUsername":key.get("userName"),"passkeys":[key]}))?;
        let [SecretValue::Passkey(passkey)] = plan.items.as_slice() else {
            anyhow::bail!("expected a single passkey")
        };
        assert_eq!(passkey.rp_id, "example.com");
        assert_eq!(usize::from(plan.skipped_passkeys), 0);
        assert_eq!(usize::from(plan.source_count), 1);
        Ok(())
    }

    #[test]
    fn explicit_nil_extensions_and_counter_allow_a_key_with_alternate_login_urls()
    -> anyhow::Result<()> {
        let key =
            Synthetic::modified([("/ext", json!({"hmac_secret":null})), ("/cnt", Value::Null)])?;
        let plan = Synthetic::plan(&json!({
            "itemUsername":key.get("userName"), "passkeys":[key],
            "urls":["https://example.com", "https://other.example.com"]
        }))?;
        let [SecretValue::Login(login), SecretValue::Passkey(_)] = plan.items.as_slice() else {
            anyhow::bail!("expected a login containing both URLs and a passkey")
        };
        assert_eq!(login.website_url, "https://example.com");
        assert!(login.notes.contains("https://other.example.com"));
        Ok(())
    }

    #[test]
    fn malformed_and_unsupported_entries_leave_siblings_and_totp_intact() -> anyhow::Result<()> {
        let mut mismatch = Synthetic::key()?;
        *mismatch.get_mut("rpId").context("missing RP")? = json!("other.example");
        let mut oversized = Synthetic::key()?;
        *oversized.get_mut("content").context("missing content")? = json!("a".repeat(25 * 1024));
        let plan = Synthetic::plan(&json!({"totpUri":"otpauth://totp/synthetic", "passkeys":[
            Synthetic::key()?, {}, mismatch, oversized,
            Synthetic::modified([("/key/alg/c",json!("ES384"))])?,
            Synthetic::modified([("/ext",json!({"hmac_secret":{"cred_with_uv":[1]}}))])?,
            Synthetic::modified([("/ext",json!({"other":true}))])?,
            Synthetic::modified([("/key/par/1/1/c/0",json!(0))])?,
        ]}))?;
        let [SecretValue::Login(login), SecretValue::Passkey(_)] = plan.items.as_slice() else {
            anyhow::bail!("expected only the login and supported key")
        };
        assert!(login.notes.contains("otpauth://totp/synthetic"));
        assert_eq!(usize::from(plan.skipped_passkeys), 7);
        assert_eq!(usize::from(plan.skipped_unsupported), 7);
        Ok(())
    }

    #[test]
    fn malformed_passkey_only_item_is_counted_once() -> anyhow::Result<()> {
        let plan = Synthetic::plan(&json!({"passkeys":[{}]}))?;
        assert!(plan.items.is_empty());
        assert_eq!(usize::from(plan.skipped_passkeys), 1);
        assert_eq!(usize::from(plan.skipped_unsupported), 1);
        Ok(())
    }
}
