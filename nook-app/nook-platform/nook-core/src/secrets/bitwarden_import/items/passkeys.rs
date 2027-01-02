//! Bitwarden SDK JSON export, login.fido2Credentials. Each credential is
//! independent: one malformed entry must not discard its siblings or login.
//! See bitwarden/sdk-internal crates/bitwarden-exporters/src/json.rs and
//! crates/bitwarden-fido/src/lib.rs (UUID and b64. credential identifiers).

use super::BitwardenItemsWire;
use crate::PasskeySecret;
use crate::secrets::passkey_import::{ImportedEs256Key, PasskeyImport, PasskeyImportRejection};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use nook_auth2::Base64Failure;
use serde::{Deserialize, de::IgnoredAny};
use std::fmt;
use std::num::ParseIntError;
use thiserror::Error;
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
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    rp_name: Zeroizing<String>,
    user_handle: String,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    user_name: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    user_display_name: Zeroizing<String>,
    counter: String,
    discoverable: CredentialLabel,
    #[serde(default, rename = "creationDate")]
    _created: IgnoredAny,
}

#[derive(Default)]
pub(super) struct ConvertedCredentials {
    pub(super) records: Vec<PasskeySecret>,
    pub(super) skipped: usize,
}

#[derive(Debug, Error)]
enum CredentialRejection {
    #[error("malformed credential")]
    Malformed,
    #[error("unsupported credential type")]
    Unsupported,
    #[error("invalid credential identifier")]
    Identifier,
    #[error("invalid hexadecimal identifier")]
    InvalidHex,
    #[error("invalid credential key encoding")]
    Encoding(#[from] Base64Failure),
    #[error("non-decimal signature counter")]
    CounterFormat,
    #[error("invalid signature counter")]
    Counter(#[from] ParseIntError),
    #[error("invalid credential")]
    Record(#[from] PasskeyImportRejection),
}

impl From<hex::FromHexError> for CredentialRejection {
    fn from(error: hex::FromHexError) -> Self {
        // The UUID groups have fixed widths. Never keep an offending character.
        match error {
            hex::FromHexError::InvalidHexCharacter { .. } => Self::InvalidHex,
            hex::FromHexError::OddLength | hex::FromHexError::InvalidStringLength => {
                Self::Identifier
            }
        }
    }
}

impl BitwardenPasskeys {
    pub(super) fn convert(self, username: &str) -> ConvertedCredentials {
        let mut result = ConvertedCredentials::default();
        let entries = match self {
            Self::Entries(entries) => entries,
            Self::Malformed(_) => {
                result.skipped += 1;
                return result;
            }
            Self::Absent(()) => return result,
        };
        for entry in entries {
            let record = match entry {
                CredentialEntry::Credential(credential) => credential.convert(username),
                CredentialEntry::Malformed(_) => Err(CredentialRejection::Malformed),
            };
            match record {
                Ok(key) => result.records.push(key),
                // The report includes a count only, never rejected credential data.
                Err(_) => result.skipped += 1,
            }
        }
        result
    }
}

impl ExportedCredential {
    fn canonical_id(&self) -> Result<String, CredentialRejection> {
        if let Some(encoded) = self.credential_id.strip_prefix("b64.") {
            return Ok(encoded.to_owned());
        }
        // UUID bytes are in network order. Reject misplaced separators.
        let mut parts = self.credential_id.split('-');
        let mut raw = String::with_capacity(32);
        for width in [8, 4, 4, 4, 12] {
            let part = parts.next().ok_or(CredentialRejection::Identifier)?;
            if part.len() != width {
                return Err(CredentialRejection::Identifier);
            }
            raw.push_str(part);
        }
        if parts.next().is_some() {
            return Err(CredentialRejection::Identifier);
        }
        Ok(URL_SAFE_NO_PAD.encode(hex::decode(raw)?))
    }

    fn convert(&self, login_name: &str) -> Result<PasskeySecret, CredentialRejection> {
        let Self {
            key_type: CredentialLabel::PublicKey,
            key_algorithm: CredentialLabel::Ecdsa,
            key_curve: CredentialLabel::P256,
            discoverable: CredentialLabel::Discoverable,
            ..
        } = self
        else {
            return Err(CredentialRejection::Unsupported);
        };
        if !self.counter.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(CredentialRejection::CounterFormat);
        }
        let mut pkcs8 = Zeroizing::new(Vec::new());
        URL_SAFE_NO_PAD
            .decode_vec(&self.key_value.0, &mut pkcs8)
            .map_err(Base64Failure::from)?;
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
            signature_count: self.counter.parse()?,
        })
        .map_err(CredentialRejection::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BitwardenExport, BitwardenExportAccess, BitwardenImportPlan, SecretValue};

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
    fn rejected_credential_preserves_counter_cause_and_redacts_key_bytes() -> anyhow::Result<()> {
        use std::error::Error as _;
        let bad_counter = CREDENTIAL
            .replace("KEY", "AQID")
            .replace("\"13\"", "\"4294967296\"");
        let credential: ExportedCredential = serde_json::from_str(&bad_counter)?;
        let Err(error) = credential.convert("login") else {
            anyhow::bail!("counter overflow was accepted");
        };
        assert!(
            error
                .source()
                .is_some_and(|source| source.is::<ParseIntError>())
        );
        let credential: ExportedCredential =
            serde_json::from_str(&CREDENTIAL.replace("KEY", "private-marker!"))?;
        let Err(error) = credential.convert("login") else {
            anyhow::bail!("malformed key was accepted");
        };
        assert!(
            error
                .source()
                .is_some_and(|source| source.is::<Base64Failure>())
        );
        assert!(!format!("{error:?} {error}").contains("private-marker"));
        Ok(())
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
        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.skipped_passkeys, 0.into());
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
        assert_eq!(plan.skipped_passkeys, unsupported.len().into());
        assert_eq!(plan.skipped_unsupported, unsupported.len().into());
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
            assert_eq!(plan.skipped_passkeys, 1.into());
            assert_eq!(plan.skipped_unsupported, 1.into());
        }
        let plan = Export {
            credentials: "[{}]",
            login: r#""username":"only@example.com","#,
        }
        .import()?;
        assert!(
            matches!(plan.items.as_slice(), [SecretValue::Login(login)] if login.username == "only@example.com")
        );
        assert_eq!(plan.skipped_passkeys, 1.into());
        Ok(())
    }
}
