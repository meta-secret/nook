//! Admit tagged protected key stores at the browser storage boundary.
use super::{VaultGenerationMigrationError, VaultGenerationRecordError, VaultGenerationValueV1};
use nook_app_common::VersionFamily;
use nook_auth2::{LocalKeyStore, LocalKeyStoreVersions};
use serde::Deserialize;

impl VaultGenerationValueV1 {
    /// Validate a protected key store without decrypting or rewriting its contents.
    pub fn read_key_store(&self) -> Result<LocalKeyStore, VaultGenerationMigrationError> {
        let Layout { family, .. } =
            serde_json::from_str(self.text()?).map_err(VaultGenerationRecordError::from)?;
        let current = family.curr();
        current
            .validate()
            .map_err(VaultGenerationRecordError::from)?;
        Ok(current)
    }
}

// Both consumers see the original fields, including duplicate keys.
#[derive(Deserialize)]
struct Layout {
    #[serde(flatten)]
    _shape: Tagged<Entries>,
    #[serde(flatten)]
    family: LocalKeyStoreVersions,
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
pub(super) struct ProtectedFixture {
    pub(super) directory: crate::KeyringDirectory,
    pub(super) output: crate::WebAuthnPrfOutput,
    key_store: LocalKeyStore,
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_auth2::WrappedDeviceIdentityVersions;

    impl ProtectedFixture {
        pub(in super::super) fn new() -> anyhow::Result<Self> {
            let app_key = crate::AppKey::generate();
            let keyring = crate::KeyringDirectory::empty()
                .create_keyring(crate::KeyringCreation {
                    label: "Protected",
                    app_key: &app_key,
                    member_label: crate::MemberLabelState::Unnamed,
                })
                .map_err(|rejected| rejected.cause)?;
            let setup = crate::DeviceKeyProtectionSetup::generate()?;
            let credential = crate::WebAuthnCredentialId::try_from(vec![7; 32])?;
            let output = crate::WebAuthnPrfOutput::try_from(vec![9; 32])?;
            let wrapped = crate::DeviceIdentityProtection::from(&app_key.secret_string())
                .with_passkey(&crate::PasskeyProtectionInput {
                    credential_id: &credential,
                    user_handle: setup.user_handle(),
                    prf_input: setup.prf_input(),
                    prf_output: &output,
                })?;
            let entry = app_key.prepare_local_protection(wrapped)?.seal(
                nook_auth2::KeyringSigningSeed {
                    app_id: app_key.app_id(),
                    keyring_id: keyring.keyring_id,
                    seed: &nook_auth2::SigningSeedHex::try_from("11".repeat(32))?,
                },
            )?;
            Ok(Self {
                directory: keyring.directory,
                output,
                key_store: LocalKeyStore::try_from(vec![entry])?,
            })
        }

        pub(in super::super) fn encoded(&self) -> serde_json::Result<String> {
            serde_json::to_string(&LocalKeyStoreVersions::from(self.key_store.clone()))
        }
    }

    #[test]
    fn tagged_payload_owns_its_allowed_fields() {
        let raw = r#"{"version":"V2","data":{"entries":[],"extra":true}}"#;
        assert!(serde_json::from_str::<Tagged<Entries>>(raw).is_ok());
        assert!(
            VaultGenerationValueV1::Text(raw.into())
                .read_key_store()
                .is_err()
        );
    }

    #[test]
    fn key_store_rejects_unsupported_and_malformed_envelopes() {
        for invalid in [
            r#"{"version":{"V2":null},"data":{"entries":[]}}"#,
            r#"{"version":1,"entries":[]}"#,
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
            "[1,[]]",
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
                    .read_key_store()
                    .is_err()
            );
        }
    }

    #[test]
    fn positional_entries_and_protection_ordinals_cannot_select_a_key() -> anyhow::Result<()> {
        let fixture = ProtectedFixture::new()?;
        let [entry] = fixture.key_store.entries() else {
            anyhow::bail!("fixture must contain one protected entry");
        };
        let protected = serde_json::to_string(&entry.wrapped_app_key())?;
        let wire = fixture.encoded()?;
        VaultGenerationValueV1::Text(wire.clone()).read_key_store()?;
        let encoded = serde_json::to_string(entry)?;
        let positional = encoded
            .replacen(r#"{"identityId":"#, "[", 1)
            .replacen(r#""appId":"#, "", 1)
            .replacen(r#""wrappedAppKey":"#, "", 1)
            .replacen(r#""signingSeedEnvelope":"#, "", 1);
        let positional = format!("{}]", positional.trim_end_matches('}'));
        for invalid in [
            wire.replacen(&encoded, &positional, 1),
            wire.replacen(&protected, "[]", 1),
            wire.replacen(
                r#""protection":"passkey-wrapped-local""#,
                r#""protection":1"#,
                1,
            ),
        ] {
            assert!(
                VaultGenerationValueV1::Text(invalid)
                    .read_key_store()
                    .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn malformed_wrapped_key_tags_are_rejected_even_with_valid_protection() -> anyhow::Result<()> {
        let current = ProtectedFixture::new()?.key_store;
        let [entry] = current.entries() else {
            anyhow::bail!("fixture must contain one protected entry");
        };
        let key = entry.wrapped_app_key();
        let payload = serde_json::to_string(&key)?;
        let child = serde_json::to_string(&WrappedDeviceIdentityVersions::from(key))?;
        let tagged = serde_json::to_string(&LocalKeyStoreVersions::from(current))?;
        for invalid in [
            payload.clone(),
            child.replacen(r#""V3""#, "0", 1),
            child.replacen(r#""V3""#, "1", 1),
            child.replacen(r#""V3""#, r#""1""#, 1),
            child.replacen(r#""V3""#, r#""V1""#, 1),
            child.replacen(r#""V3""#, r#"{"V3":null}"#, 1),
            child.replacen(r#""data":"#, r#""extra":0,"data":"#, 1),
            child.replacen(r#""version":"V3","#, "", 1),
            r#"{"version":"V3"}"#.to_owned(),
            format!(r#"["V3",{payload}]"#),
            format!("[0,{payload}]"),
            format!("[1,{payload}]"),
        ] {
            let malformed = tagged.replacen(&child, &invalid, 1);
            assert!(
                VaultGenerationValueV1::Text(malformed)
                    .read_key_store()
                    .is_err()
            );
        }
        Ok(())
    }
}
