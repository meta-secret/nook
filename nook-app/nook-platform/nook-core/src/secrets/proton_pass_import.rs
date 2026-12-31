#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Proton Pass ZIP/JSON admission into typed plaintext secrets.
mod archive;
mod items;
mod passkey_skips;
mod protected;
use crate::SecretValue;
use archive::ProtonPassArchive;
use items::ProtonPassExport;
pub use passkey_skips::{
    ProtonPassMessagePackFailure, ProtonPassPasskeyAlgorithm, ProtonPassPasskeyCurve,
    ProtonPassPasskeyField, ProtonPassPasskeyFormatVersion, ProtonPassPasskeyKeyParameter,
    ProtonPassPasskeyKeyType, ProtonPassPasskeyMember, ProtonPassPasskeySkip,
    ProtonPassPasskeySkipLabel, ProtonPassPasskeySkipReason, ProtonPassPasskeySkips,
};
use protected::PreparedExport;
pub use protected::{ProtonPassDecryptor, ProtonPassMessage, ProtonPassPlaintext};
use std::{fmt, str};
use thiserror::Error;
const MAX_ARCHIVE_BYTES: usize = 128 * 1024 * 1024;
#[derive(Debug, Error)]
pub enum ProtonPassImportError {
    #[error("The Proton Pass export is too large to import safely.")]
    ExportTooLarge,
    #[error("Enter the password for this Proton Pass export.")]
    EncryptedExport,
    #[error("The Proton Pass export password is incorrect or the encrypted data is damaged.")]
    InvalidPassword,
    #[error("This is not a supported encrypted Proton Pass export.")]
    UnsupportedEncryption,
    #[error("The Proton Pass export is missing Proton Pass/data.json.")]
    MissingDataFile,
    #[error("This is not a valid Proton Pass ZIP or JSON export: {0}")]
    InvalidExport(String),
    #[error("The Proton Pass export data is invalid.")]
    InvalidData,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtonPassImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: crate::SecretImportSourceRecordCount,
    /// Skipped nested passkeys per reason. Their total is a subset of
    /// `skipped_unsupported`.
    pub passkey_skips: ProtonPassPasskeySkips,
    pub skipped_unsupported: crate::SecretImportUnsupportedRecordCount,
}

/// Borrow original export bytes until consuming import planning completes.
/// ```
/// use nook_core::ProtonPassImportInput;
/// let plan = ProtonPassImportInput::from(br#"{"vaults":{}}"#.as_slice()).plan()?;
/// assert!(plan.items.is_empty());
/// # Ok::<(), nook_core::ProtonPassImportError>(())
/// ```
/// ```compile_fail,E0502
/// use nook_core::ProtonPassImportInput;
/// let mut bytes = Vec::new();
/// let input = ProtonPassImportInput::from(bytes.as_slice());
/// bytes.clear();
/// let _ = input.plan();
/// ```
/// ```compile_fail,E0599
/// use nook_core::ProtonPassImportInput;
/// let input = ProtonPassImportInput::from(b"{}".as_slice());
/// let duplicate = input.clone();
/// ```
/// ```compile_fail,E0382
/// use nook_core::ProtonPassImportInput;
/// let input = ProtonPassImportInput::from(b"{}".as_slice());
/// let _ = input.plan();
/// let _ = input.plan();
/// ```
pub struct ProtonPassImportInput<'a> {
    bytes: &'a [u8],
}
impl<'a> From<&'a [u8]> for ProtonPassImportInput<'a> {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: accepts the original Proton Pass ZIP archive bytes"
        )
    )]
    fn from(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }
}

impl<'a> ProtonPassImportInput<'a> {
    /// Check the declared file size before the browser allocates a byte buffer.
    /// The actual byte length is checked independently when planning.
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: accepts the original browser file byte length"
        )
    )]
    pub fn check_file_size(size: usize) -> Result<(), ProtonPassImportError> {
        if size > MAX_ARCHIVE_BYTES {
            return Err(ProtonPassImportError::ExportTooLarge);
        }
        Ok(())
    }

    pub fn plan(self) -> Result<ProtonPassImportPlan, ProtonPassImportError> {
        match self.prepare("")? {
            PreparedExport::Plain(plan) => Ok(plan),
            PreparedExport::Encrypted(_) => Err(ProtonPassImportError::EncryptedExport),
        }
    }

    /// Authenticate the export in memory before planning any secret changes.
    pub async fn plan_with_password(
        self,
        password: &str,
        crypto: &impl ProtonPassDecryptor,
    ) -> Result<ProtonPassImportPlan, ProtonPassImportError> {
        self.prepare(password)?.plan(password, crypto).await
    }

    fn prepare(self, password: &str) -> Result<PreparedExport, ProtonPassImportError> {
        Self::check_file_size(self.bytes.len())?;
        if self.is_zip() {
            let selected = ProtonPassArchive::open(self.bytes)?.select_data()?;
            return selected.prepare(password);
        }
        if self.bytes.starts_with(PreparedExport::HEADER) {
            return PreparedExport::encrypted(self.bytes, password);
        }
        let json = str::from_utf8(self.bytes).map_err(ProtonPassImportError::invalid)?;
        PreparedExport::plain(json)
    }
    fn is_zip(&self) -> bool {
        self.bytes.starts_with(b"PK\x03\x04")
            || self.bytes.starts_with(b"PK\x05\x06")
            || self.bytes.starts_with(b"PK\x07\x08")
    }
}
impl ProtonPassImportError {
    fn invalid(_: impl fmt::Display) -> Self {
        Self::InvalidExport("invalid export contents".to_owned())
    }
}
#[cfg(test)]
pub(super) mod tests {
    use std::io::Write;

    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    use super::archive::DATA_FILE;
    use super::{MAX_ARCHIVE_BYTES, ProtonPassImportError, ProtonPassImportInput};
    use crate::{LoginSecret, ProtonPassImportRefusal, SecretValue, SecureNoteSecret};
    use nook_i18n::keys::PasswordImportKey;
    use std::io::Cursor;

    pub(super) struct ProtonPassZipFixture<'a> {
        pub(super) name: &'a str,
        pub(super) data: &'a [u8],
    }
    impl ProtonPassZipFixture<'_> {
        pub(super) fn build(self) -> anyhow::Result<Vec<u8>> {
            let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            writer.start_file(self.name, options)?;
            writer.write_all(self.data)?;
            Ok(writer.finish()?.into_inner())
        }

        pub(super) fn export_json() -> &'static str {
            r#"{
          "userId":"user",
          "version":"1.32.0",
          "vaults":{
            "vault-b":{
              "name":"Work",
              "items":[
                {
                  "data":{
                    "metadata":{"name":"GitHub","note":"Recovery codes elsewhere"},
                    "extraFields":[
                      {"fieldName":"PIN","type":"hidden","data":{"content":"1234"}},
                      {"fieldName":"Backup OTP","type":"totp","data":{"totpUri":"otpauth://backup"}}
                    ],
                    "type":"login",
                    "content":{
                      "itemEmail":"alice@example.com",
                      "itemUsername":"alice",
                      "password":"secret",
                      "urls":["https://github.com/login","https://gist.github.com"],
                      "totpUri":"otpauth://primary",
                      "passkeys":[{"credentialId":"redacted"}]
                    }
                  },
                  "state":1,
                  "pinned":true,
                  "files":[{"fileId":"attachment"}]
                },
                {
                  "data":{
                    "metadata":{"name":"Private note","note":"Keep offline"},
                    "extraFields":[],
                    "type":"note",
                    "content":{}
                  },
                  "state":2
                },
                {
                  "data":{
                    "metadata":{"name":"Card","note":"travel"},
                    "extraFields":[],
                    "type":"creditCard",
                    "content":{
                      "cardholderName":"Ada Lovelace",
                      "number":"4111111111111111",
                      "expirationDate":"2030-12",
                      "verificationNumber":"123"
                    }
                  },
                  "state":1
                }
              ]
            }
          }
        }"#
        }
    }
    #[test]
    fn converts_zip_logins_and_notes_and_counts_unsupported_items() -> anyhow::Result<()> {
        let plan = ProtonPassImportInput::from(
            ProtonPassZipFixture {
                name: DATA_FILE,
                data: ProtonPassZipFixture::export_json().as_bytes(),
            }
            .build()?
            .as_slice(),
        )
        .plan()?;
        assert_eq!(usize::from(plan.source_count), 3);
        assert_eq!(usize::from(plan.skipped_unsupported), 1);
        assert_eq!(usize::from(plan.passkey_skips.total()), 1);
        assert_eq!(plan.items.len(), 3);
        assert_eq!(
            *plan
                .items
                .first()
                .unwrap_or_else(|| panic!("import fixture must contain a login")),
            SecretValue::Login(LoginSecret {
                website_url: "https://github.com/login".to_owned(),
                username: "alice".to_owned(),
                password: "secret".to_owned(),
                notes: concat!(
                    "Recovery codes elsewhere\n\n## Proton Pass",
                    "\n- name: GitHub",
                    "\n- vault: Work",
                    "\n- pinned: true",
                    "\n- email: alice@example.com",
                    "\n- totp: otpauth://primary",
                    "\n- url[2]: https://gist.github.com",
                    "\n- field.PIN: 1234",
                    "\n- field.Backup OTP: otpauth://backup",
                    "\n- attachments_skipped: 1"
                )
                .to_owned(),
            })
        );
        assert_eq!(
            *plan
                .items
                .get(1)
                .unwrap_or_else(|| panic!("import fixture must contain a note")),
            SecretValue::SecureNote(SecureNoteSecret {
                title: "Private note".to_owned(),
                note: "Keep offline\n\n## Proton Pass\n- vault: Work\n- state: trashed".to_owned(),
            })
        );
        Ok(())
    }

    #[test]
    fn accepts_decrypted_json_and_uses_email_as_username_fallback() -> anyhow::Result<()> {
        let json = ProtonPassZipFixture::export_json()
            .replace(r#""itemUsername":"alice""#, r#""itemUsername":"""#);
        let plan = ProtonPassImportInput::from(json.as_bytes()).plan()?;
        let Some(SecretValue::Login(login)) = plan.items.first() else {
            panic!("expected login")
        };
        assert_eq!(login.username, "alice@example.com");
        assert!(!login.notes.contains("- email:"));
        Ok(())
    }

    #[test]
    fn preserves_legacy_content_username() -> anyhow::Result<()> {
        let json = ProtonPassZipFixture::export_json().replace(
            r#""itemUsername":"alice""#,
            r#""itemUsername":"","username":"legacy-alice""#,
        );
        let plan = ProtonPassImportInput::from(json.as_bytes()).plan()?;
        let Some(SecretValue::Login(login)) = plan.items.first() else {
            panic!("expected login")
        };
        assert_eq!(login.username, "legacy-alice");
        assert!(login.notes.contains("- email: alice@example.com"));
        Ok(())
    }

    #[test]
    fn file_size_preflight_accepts_the_limit_and_rejects_larger_files() {
        assert!(ProtonPassImportInput::check_file_size(MAX_ARCHIVE_BYTES).is_ok());
        assert!(matches!(
            ProtonPassImportInput::check_file_size(MAX_ARCHIVE_BYTES + 1),
            Err(ProtonPassImportError::ExportTooLarge)
        ));
    }

    #[test]
    fn rejects_encrypted_missing_invalid_and_oversized_exports() -> anyhow::Result<()> {
        let encrypted = ProtonPassZipFixture {
            name: "Proton Pass/data.pgp",
            data: b"encrypted",
        }
        .build()?;
        assert!(matches!(
            ProtonPassImportInput::from(encrypted.as_slice()).plan(),
            Err(ProtonPassImportError::EncryptedExport)
        ));
        let missing = ProtonPassZipFixture {
            name: "other.json",
            data: b"{}",
        }
        .build()?;
        assert!(matches!(
            ProtonPassImportInput::from(missing.as_slice()).plan(),
            Err(ProtonPassImportError::MissingDataFile)
        ));
        assert!(matches!(
            ProtonPassImportInput::from(b"not json".as_slice()).plan(),
            Err(ProtonPassImportError::InvalidData)
        ));
        let oversized = vec![0_u8; MAX_ARCHIVE_BYTES + 1];
        assert!(matches!(
            ProtonPassImportInput::from(oversized.as_slice()).plan(),
            Err(ProtonPassImportError::ExportTooLarge)
        ));
        Ok(())
    }

    #[test]
    fn every_malformed_export_shape_is_refused_as_invalid_data() -> anyhow::Result<()> {
        let item = |data: &str| format!(r#"{{"vaults":{{"v":{{"items":[{data}]}}}}}}"#);
        let cases = [
            "not json".to_owned(),
            String::new(),
            "[]".to_owned(),
            "{}".to_owned(),
            r#"{"vaults":[]}"#.to_owned(),
            r#"{"vaults":{"v":{"items":{}}}}"#.to_owned(),
            r#"{"vaults":{"v":{"name":7}}}"#.to_owned(),
            item("{}"),
            item(r#"{"data":{}}"#),
            item(r#"{"data":{"type":1}}"#),
            item(r#"{"data":{"type":"login"},"state":256}"#),
            item(r#"{"data":{"type":"login","content":{"password":false}}}"#),
            r#"{"vaults":{}} trailing"#.to_owned(),
        ];
        for (index, json) in cases.into_iter().enumerate() {
            let error = ProtonPassImportInput::from(json.as_bytes())
                .plan()
                .err()
                .ok_or_else(|| anyhow::anyhow!("malformed case {index} was accepted"))?;
            assert!(
                matches!(error, ProtonPassImportError::InvalidData),
                "case {index} returned {error:?}"
            );
            assert_eq!(
                ProtonPassImportRefusal::from(&error),
                ProtonPassImportRefusal::InvalidData,
                "case {index}"
            );
            assert_eq!(
                PasswordImportKey::from(&error),
                PasswordImportKey::InvalidExport
            );
        }
        Ok(())
    }
}
