//! Admit the two physical keyring layouts at the browser storage boundary.
use super::{VaultGenerationMigrationError, VaultGenerationValueV1};
use nook_app_common::{ObjectVersion, VersionFamily, Versioned};
use nook_auth2::{LocalIdentityKeyring, LocalIdentityKeyringV1, LocalIdentityKeyringVersions};
use serde::Deserialize;

impl VaultGenerationValueV1 {
    /// Validate a protected keyring without decrypting or rewriting its contents.
    pub fn read_keyring(&self) -> Result<LocalIdentityKeyring, VaultGenerationMigrationError> {
        let invalid = VaultGenerationMigrationError::InvalidRecord;
        let family = match serde_json::from_str(self.text()?).map_err(|_| invalid)? {
            Layout::Released { keyring, .. } => {
                if keyring.stored_version() != LocalIdentityKeyringV1::VERSION {
                    return Err(invalid);
                }
                LocalIdentityKeyringVersions::V1(keyring)
            }
            Layout::Tagged { family, .. } => {
                if matches!(family, LocalIdentityKeyringVersions::V1(_)) {
                    return Err(invalid);
                }
                family
            }
        };
        let current = family.curr();
        current.validate().map_err(|_| invalid)?;
        Ok(current)
    }
}

// Flat V1 is the only exception to the tagged family. Both branches use
// the original fields, so duplicate keys remain visible to the derives.
#[derive(Deserialize)]
#[serde(untagged)]
enum Layout {
    Released {
        #[serde(flatten)]
        _shape: Released,
        #[serde(flatten)]
        keyring: LocalIdentityKeyringV1,
    },
    Tagged {
        #[serde(flatten)]
        _shape: Tagged<Entries>,
        #[serde(flatten)]
        family: LocalIdentityKeyringVersions,
    },
}

// Serde can otherwise interpret a sequence as a struct, or a buffered
// integer as an enum ordinal. These checks require named fields and text
// only. The actual family and its payloads own every supported variant.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Tagged<T> {
    Object {
        #[serde(rename = "version")]
        _tag: String,
        #[serde(rename = "data")]
        _data: T,
    },
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Released {
    Object {
        #[serde(rename = "version")]
        _number: ObjectVersion,
        #[serde(rename = "entries")]
        _entries: Vec<Entry>,
    },
}

// The selected payload owns its field set, so a new family member can add fields.
#[derive(Deserialize)]
#[serde(untagged)]
enum Entries {
    Payload {
        #[serde(rename = "entries")]
        _entries: Vec<Entry>,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Tagged {
        #[serde(rename = "wrappedAppKey")]
        _key: Tagged<Protection>,
    },
    Released {
        #[serde(rename = "wrappedAppKey")]
        _key: Protection,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Protection {
    Object {
        #[serde(rename = "protection")]
        _tag: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_auth2::WrappedDeviceIdentity;

    #[test]
    fn tagged_payload_owns_its_allowed_fields() {
        let raw = r#"{"version":"V2","data":{"entries":[],"extra":true}}"#;
        assert!(serde_json::from_str::<Tagged<Entries>>(raw).is_ok());
        assert!(
            VaultGenerationValueV1::Text(raw.into())
                .read_keyring()
                .is_err()
        );
    }

    #[test]
    fn keyring_rejects_unsupported_and_malformed_envelopes() {
        for invalid in [
            r#"{"version":{"V2":null},"data":{"entries":[]}}"#,
            r#"{"version":99,"entries":[]}"#,
            r#"{"version":0,"entries":[]}"#,
            r#"{"version":-1,"entries":[]}"#,
            r#"{"version":4294967296,"entries":[]}"#,
            r#"{"version":"2","entries":[]}"#,
            r#"{"version":2,"entries":[]}"#,
            r#"{"version":1,"version":1,"entries":[]}"#,
            r#"{"version":1,"entries":[],"entries":[]}"#,
            r#"{"version":1,"entries":[],"extra":0}"#,
            r#"{"version":1,"entries":[],"data":{"entries":[]}}"#,
            r#"{"version":"V2","entries":[],"data":{"entries":[]}}"#,
            r#"{"version":1,"entries":[]} {}"#,
            r#"{"entries":[]}"#,
            r#"[1,[]]"#,
            r#"["V2",{"entries":[]}]"#,
            r#"{"version":1,"data":{"entries":[]}}"#,
            r#"{"version":"V1","data":{"version":1,"entries":[]}}"#,
            r#"{"version":"V3","data":{"entries":[]}}"#,
            r#"{"version":"2.0.0","data":{"entries":[]}}"#,
            r#"{"version":"V2","data":{"entries":[],"version":2}}"#,
            r#"{"version":"V2","data":[[]]}"#,
            r#"{"version":"V2","version":"V2","data":{"entries":[]}}"#,
            r#"{"data":{"entries":[]},"data":{"entries":[]},"version":"V2"}"#,
            r#"{"data":{"entries":[],"entries":[]},"version":"V2"}"#,
            r#"{"data":{"entries":[]},"version":"V2","extra":true}"#,
            r#"{"data":{"entries":[]},"version":"V2"} {}"#,
        ] {
            assert!(
                VaultGenerationValueV1::Text(invalid.into())
                    .read_keyring()
                    .is_err()
            );
        }
    }

    #[test]
    fn positional_entries_and_protection_ordinals_cannot_select_a_key() -> anyhow::Result<()> {
        let released: LocalIdentityKeyringV1 = serde_json::from_str(include_str!(
            "../../../fixtures/generation/v3.0.1-protected-keyring.json"
        ))?;
        let old = serde_json::to_string(&released)?;
        let family = LocalIdentityKeyringVersions::V1(released);
        let current = family.curr();
        let [entry] = current.entries() else {
            anyhow::bail!("fixture must contain one protected entry");
        };
        let key = entry.wrapped_app_key();
        let WrappedDeviceIdentity::Pin(pin) = key else {
            anyhow::bail!("fixture must use PIN protection");
        };
        let protected = serde_json::to_string(key)?;
        let positional = serde_json::to_string(&(
            "pin",
            &pin.version,
            &pin.kdf,
            &pin.iterations,
            &pin.salt,
            &pin.cipher,
            &pin.nonce,
            &pin.ciphertext,
        ))?;
        let tagged = serde_json::to_string(&LocalIdentityKeyringVersions::from(current))?;
        for wire in [&old, &tagged] {
            assert!(
                VaultGenerationValueV1::Text(wire.clone())
                    .read_keyring()
                    .is_ok()
            );
            let entry_array = wire
                .replacen(r#"{"identityId":"#, "[", 1)
                .replacen(r#""appId":"#, "", 1)
                .replacen(r#""wrappedAppKey":"#, "", 1)
                .replacen(r#""signingSeedEnvelope":"#, "", 1)
                .replacen("}]", "]]", 1);
            for invalid in [
                entry_array,
                wire.replacen(&protected, &positional, 1),
                wire.replacen(r#""protection":"pin""#, r#""protection":2"#, 1),
            ] {
                assert!(
                    VaultGenerationValueV1::Text(invalid)
                        .read_keyring()
                        .is_err()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn malformed_wrapped_key_tags_are_rejected_even_with_valid_protection() -> anyhow::Result<()> {
        let current = VaultGenerationValueV1::Text(
            include_str!("../../../fixtures/generation/v3.0.1-protected-keyring.json").into(),
        )
        .read_keyring()?;
        let [entry] = current.entries() else {
            anyhow::bail!("fixture must contain one protected entry");
        };
        let key = entry.wrapped_app_key();
        let payload = serde_json::to_string(key)?;
        let child = serde_json::to_string(&nook_auth2::WrappedDeviceIdentityVersions::from(
            key.clone(),
        ))?;
        let tagged = serde_json::to_string(&LocalIdentityKeyringVersions::from(current))?;
        for invalid in [
            payload.clone(),
            child.replacen(r#""V1""#, "0", 1),
            child.replacen(r#""V1""#, "1", 1),
            child.replacen(r#""V1""#, r#""1""#, 1),
            child.replacen(r#""V1""#, r#""V2""#, 1),
            child.replacen(r#""V1""#, r#"{"V1":null}"#, 1),
            child.replacen(r#""data":"#, r#""extra":0,"data":"#, 1),
            child.replacen(r#""version":"V1","#, "", 1),
            r#"{"version":"V1"}"#.to_owned(),
            format!(r#"["V1",{payload}]"#),
            format!("[0,{payload}]"),
            format!("[1,{payload}]"),
        ] {
            let malformed = tagged.replacen(&child, &invalid, 1);
            assert!(
                VaultGenerationValueV1::Text(malformed)
                    .read_keyring()
                    .is_err()
            );
        }
        Ok(())
    }
}
