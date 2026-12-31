//! Bitwarden SDK JSON export, login.fido2Credentials. Each credential is
//! independent: one malformed entry must not discard its siblings or login.
//! See bitwarden/sdk-internal crates/bitwarden-exporters/src/json.rs and
//! crates/bitwarden-fido/src/lib.rs (UUID and b64. credential identifiers).

use super::BitwardenText;
use crate::PasskeySecret;
use crate::SecretValue;
use crate::secrets::passkey_import::{ImportedEs256Key, PasskeyImport};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, de::IgnoredAny};
use std::fmt;
use zeroize::{ZeroizeOnDrop, Zeroizing};

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum BitwardenPasskeys {
    Entries(Vec<CredentialEntry>),
    Absent(()),
    Malformed(IgnoredAny),
}

impl Default for BitwardenPasskeys {
    fn default() -> Self {
        Self::Absent(())
    }
}

impl fmt::Debug for BitwardenPasskeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BitwardenPasskeys([REDACTED])")
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum CredentialEntry {
    Credential(Box<ExportedCredential>),
    Malformed(IgnoredAny),
}

#[derive(Deserialize, ZeroizeOnDrop)]
struct EncodedKey(String);

// The four labels must be strings. Bare Serde unit enums can also admit
// ordinal indexes or single-key maps from an untagged credential record.
#[derive(Deserialize)]
#[serde(from = "String")]
enum CredentialLabel {
    PublicKey,
    Ecdsa,
    P256,
    Discoverable,
    Unsupported,
}

impl From<String> for CredentialLabel {
    fn from(value: String) -> Self {
        match value.as_str() {
            "public-key" => Self::PublicKey,
            "ECDSA" => Self::Ecdsa,
            "P-256" => Self::P256,
            "true" => Self::Discoverable,
            _ => Self::Unsupported,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ExportedCredential {
    credential_id: String,
    key_type: CredentialLabel,
    key_algorithm: CredentialLabel,
    key_curve: CredentialLabel,
    key_value: EncodedKey,
    rp_id: String,
    #[serde(default)]
    rp_name: BitwardenText,
    user_handle: String,
    #[serde(default)]
    user_name: BitwardenText,
    #[serde(default)]
    user_display_name: BitwardenText,
    counter: String,
    discoverable: CredentialLabel,
    #[serde(default, rename = "creationDate")]
    _created: IgnoredAny,
}

pub(super) struct ConvertedCredentials {
    pub(super) records: Vec<SecretValue>,
    pub(super) skipped: usize,
    pub(super) keep_login: bool,
}

impl Default for ConvertedCredentials {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            skipped: 0,
            keep_login: true,
        }
    }
}

impl BitwardenPasskeys {
    pub(super) fn convert(self, username: &str) -> ConvertedCredentials {
        let mut result = ConvertedCredentials::default();
        match self {
            Self::Entries(entries) => {
                for entry in entries {
                    let record = match entry {
                        CredentialEntry::Credential(credential) => credential.convert(username),
                        CredentialEntry::Malformed(_) => None,
                    };
                    match record {
                        Some(key) => result.records.push(key),
                        None => result.skipped += 1,
                    }
                }
            }
            Self::Malformed(_) => result.skipped += 1,
            Self::Absent(()) => {}
        }
        result
    }
}

impl ExportedCredential {
    fn canonical_id(&self) -> Option<String> {
        if let Some(encoded) = self.credential_id.strip_prefix("b64.") {
            return Some(encoded.to_owned());
        }
        // UUID bytes are in network order. Reject misplaced separators.
        let mut parts = self.credential_id.split('-');
        let mut raw = String::with_capacity(32);
        for width in [8, 4, 4, 4, 12] {
            let part = parts.next()?;
            if part.len() != width {
                return None;
            }
            raw.push_str(part);
        }
        if parts.next().is_some() {
            return None;
        }
        Some(URL_SAFE_NO_PAD.encode(hex::decode(raw).ok()?))
    }

    fn convert(&self, login_name: &str) -> Option<SecretValue> {
        let Self {
            key_type: CredentialLabel::PublicKey,
            key_algorithm: CredentialLabel::Ecdsa,
            key_curve: CredentialLabel::P256,
            discoverable: CredentialLabel::Discoverable,
            ..
        } = self
        else {
            return None;
        };
        if !self.counter.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let mut pkcs8 = Zeroizing::new(Vec::new());
        URL_SAFE_NO_PAD
            .decode_vec(&self.key_value.0, &mut pkcs8)
            .ok()?;
        let username = if self.user_name.trim().is_empty() {
            login_name
        } else {
            &self.user_name
        };
        PasskeySecret::try_from(PasskeyImport {
            rp_id: &self.rp_id,
            rp_name: if self.rp_name.trim().is_empty() {
                &self.rp_id
            } else {
                &self.rp_name
            },
            credential_id: &self.canonical_id()?,
            user_handle: &self.user_handle,
            user_name: username,
            user_display_name: if self.user_display_name.trim().is_empty() {
                username
            } else {
                &self.user_display_name
            },
            key: ImportedEs256Key::Pkcs8(&pkcs8),
            signature_count: self.counter.parse().ok()?,
        })
        .ok()
        .map(SecretValue::Passkey)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BitwardenExport, BitwardenExportAccess, BitwardenImportPlan};

    // Bitwarden's JsonFido2Credential wire shape, deliberately independent
    // of our deserializer. Key material is generated afresh for each test.
    const CREDENTIAL: &str = r#"{
        "credentialId":"00112233-4455-6677-8899-aabbccddeeff",
        "keyType":"public-key","keyAlgorithm":"ECDSA","keyCurve":"P-256",
        "keyValue":"KEY","rpId":"example.com","rpName":"Example",
        "userHandle":"AQID","userName":"test@example.com","userDisplayName":"Test",
        "counter":"13","discoverable":"true","creationDate":"2025-01-02T03:04:05.000Z"
    }"#;

    struct Export<'a> {
        credentials: &'a str,
        login: &'a str,
    }

    impl Export<'_> {
        fn import(self) -> anyhow::Result<BitwardenImportPlan> {
            self.import_with_sites(r#"{"uri":"https://example.com"}"#)
        }

        fn import_with_sites(self, sites: &str) -> anyhow::Result<BitwardenImportPlan> {
            let bytes = ImportedEs256Key::synthetic_pkcs8()?;
            let encoded = Zeroizing::new(URL_SAFE_NO_PAD.encode(bytes.as_slice()));
            let json = Zeroizing::new(format!(
                r#"{{"encrypted":false,"items":[{{"type":1,"name":"Example","login":{{{}"uris":[{sites}],"fido2Credentials":{}}}}}]}}"#,
                self.login, self.credentials
            ).replace("KEY", &encoded));
            Ok(BitwardenExport {
                json: &json,
                password: BitwardenExportAccess::WithoutPassword,
            }
            .plan()?)
        }
    }

    #[test]
    fn uuid_and_prefixed_ids_keep_their_bytes_without_an_empty_login() -> anyhow::Result<()> {
        let second = CREDENTIAL
            .replace(
                "00112233-4455-6677-8899-aabbccddeeff",
                "b64.AAECAwQFBgcICQoLDA0ODw",
            )
            .replace(r#""rpName":"Example""#, r#""rpName":null"#)
            .replace(r#""userDisplayName":"Test""#, r#""userDisplayName":null"#);
        let plan = Export {
            credentials: &format!("[{CREDENTIAL},{second}]"),
            login: r#""username":"test@example.com","password":null,"#,
        }
        .import()?;
        let [SecretValue::Passkey(first), SecretValue::Passkey(second)] = plan.items.as_slice()
        else {
            anyhow::bail!("expected only two passkeys")
        };
        assert_eq!(first.credential_id, "ABEiM0RVZneImaq7zN3u_w");
        assert_eq!(second.credential_id, "AAECAwQFBgcICQoLDA0ODw");
        assert_eq!(first.user_handle, "AQID");
        assert_eq!(first.user_display_name, "Test");
        assert_eq!(u32::from(first.signature_count), 13);
        assert_eq!(second.rp_name, "example.com");
        assert_eq!(second.user_display_name, "test@example.com");
        assert_eq!(usize::from(plan.source_count), 1);
        assert_eq!(usize::from(plan.skipped_passkeys), 0);
        first.validate()?;
        second.validate()?;
        Ok(())
    }

    #[test]
    fn alternate_sites_are_preserved_with_the_login() -> anyhow::Result<()> {
        let plan = Export {
            credentials: &format!("[{CREDENTIAL}]"),
            login: r#""username":"test@example.com","#,
        }
        .import_with_sites(
            r#"{"uri":"https://example.com"},{"uri":"https://alias.example.com"}"#,
        )?;
        let [SecretValue::Login(login), SecretValue::Passkey(_)] = plan.items.as_slice() else {
            anyhow::bail!("expected login metadata and a passkey")
        };
        assert!(login.notes.contains("uri[2]: https://alias.example.com"));
        Ok(())
    }

    #[test]
    fn unsupported_siblings_do_not_hide_a_valid_key_password_or_totp() -> anyhow::Result<()> {
        let unsupported = [
            CREDENTIAL.replace("P-256", "P-384"),
            CREDENTIAL.replace("ECDSA", "RSA"),
            CREDENTIAL.replace("public-key", "other"),
            CREDENTIAL.replace("true", "false"),
            CREDENTIAL.replace("13", "4294967296"),
            CREDENTIAL.replace("KEY", "invalid"),
            CREDENTIAL.replace("AQID", "!"),
            CREDENTIAL.replace("00112233-", "0011223-3"),
            CREDENTIAL.replace("creationDate", "unknownExtension"),
            "{}".to_owned(),
        ];
        let plan = Export {
            credentials: &format!("[{CREDENTIAL},{}]", unsupported.join(",")),
            login: r#""username":"test@example.com","password":"synthetic","totp":"demo","#,
        }
        .import()?;
        let [SecretValue::Login(login), SecretValue::Passkey(_)] = plan.items.as_slice() else {
            anyhow::bail!("expected the login and the supported credential")
        };
        assert_eq!(login.password, "synthetic");
        assert!(login.notes.contains("totp: demo"));
        assert!(!login.notes.contains("keyValue"));
        assert_eq!(usize::from(plan.skipped_passkeys), unsupported.len());
        assert_eq!(usize::from(plan.skipped_unsupported), unsupported.len());
        Ok(())
    }

    #[test]
    fn malformed_credentials_are_counted_once_without_a_placeholder_login() -> anyhow::Result<()> {
        for credentials in ["[{}]", "{}", "[null]"] {
            let plan = Export {
                credentials,
                login: "",
            }
            .import()?;
            assert!(plan.items.is_empty());
            assert_eq!(usize::from(plan.skipped_passkeys), 1);
            assert_eq!(usize::from(plan.skipped_unsupported), 1);
        }
        let plan = Export {
            credentials: "[{}]",
            login: r#""username":"only@example.com","#,
        }
        .import()?;
        assert!(
            matches!(plan.items.as_slice(), [SecretValue::Login(login)] if login.username == "only@example.com")
        );
        assert_eq!(usize::from(plan.skipped_passkeys), 1);
        Ok(())
    }
}
