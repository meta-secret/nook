#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! 1Password 1PUX export admission into typed plaintext secrets.
mod archive;
mod items;
use crate::SecretValue;
pub use crate::secrets::import_support::archive::OnePasswordEntry;
use crate::secrets::import_support::archive::{ArchiveError, EntryError};
use archive::OnePasswordArchive;
use nook_auth2::JsonInputError;
use std::fmt;
use thiserror::Error;
/// Unsupported 1PUX format version reported at the import boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, derive_more::From)]
pub struct UnsupportedOnePasswordExportVersion(u32);

impl fmt::Display for UnsupportedOnePasswordExportVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Debug, Error)]
pub enum OnePasswordArchiveError {
    #[error("invalid export contents")]
    InvalidContents(#[source] ArchiveError),
    #[error("invalid export contents")]
    Entry(#[source] EntryError),
    #[error("{} has an unexpected description", OnePasswordEntry::Attributes)]
    UnexpectedDescription,
}

#[derive(Debug, Error)]
pub enum OnePasswordImportError {
    #[error("This is not a valid 1Password 1PUX archive: {0}")]
    InvalidArchive(#[from] OnePasswordArchiveError),
    #[error("The 1Password export is missing {entry}.")]
    MissingEntry {
        entry: OnePasswordEntry,
        #[source]
        source: EntryError,
    },
    #[error("The 1Password export is too large to import safely.")]
    ArchiveTooLarge(#[source] ArchiveError),
    #[error("The 1Password export is too large to import safely.")]
    AttributesTooLarge(#[source] EntryError),
    #[error("The 1Password export data is too large to import safely.")]
    ExportDataTooLarge(#[source] EntryError),
    #[error("This 1Password export uses unsupported 1PUX version {0}.")]
    UnsupportedVersion(UnsupportedOnePasswordExportVersion),
    #[error("The 1Password export metadata is invalid.")]
    InvalidAttributes(#[source] JsonInputError),
    #[error("The 1Password export data is invalid.")]
    InvalidData(#[source] JsonInputError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnePasswordImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: crate::SecretImportSourceRecordCount,
    pub skipped_unsupported: crate::SecretImportUnsupportedRecordCount,
}

/// Borrow the original archive until the consuming plan has finished.
/// ```
/// use nook_core::{OnePasswordExport, OnePasswordImportError};
/// let result = OnePasswordExport::from(b"invalid archive".as_slice()).plan();
/// assert!(matches!(result, Err(OnePasswordImportError::InvalidArchive(_))));
/// ```
/// ```compile_fail,E0599
/// use nook_core::OnePasswordExport;
/// let export = OnePasswordExport::from(b"invalid archive".as_slice());
/// let duplicate = export.clone();
/// ```
/// ```compile_fail,E0502
/// use nook_core::OnePasswordExport;
/// let mut bytes = Vec::new();
/// let export = OnePasswordExport::from(bytes.as_slice());
/// bytes.clear();
/// let _ = export.plan();
/// ```
/// ```compile_fail,E0382
/// use nook_core::OnePasswordExport;
/// let export = OnePasswordExport::from(b"invalid archive".as_slice());
/// let _ = export.plan();
/// let _ = export.plan();
/// ```
#[derive(derive_more::From)]
pub struct OnePasswordExport<'a> {
    bytes: &'a [u8],
}
impl OnePasswordExport<'_> {
    pub fn plan(self) -> Result<OnePasswordImportPlan, OnePasswordImportError> {
        OnePasswordArchive::try_from(self.bytes)?.check()?.plan()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::io::Write;

    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    use super::{
        OnePasswordArchiveError, OnePasswordEntry, OnePasswordExport, OnePasswordImportError,
    };
    use crate::secrets::import_support::archive::BoundedExport;
    use crate::{SecretValue, SecureNoteSecret};
    use std::io::Cursor;

    pub(super) struct OnePasswordArchiveFixture<'a> {
        pub(super) attributes: &'a str,
        pub(super) data: &'a str,
    }
    impl OnePasswordArchiveFixture<'_> {
        pub(super) fn build(self) -> anyhow::Result<Vec<u8>> {
            let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            writer.start_file(OnePasswordEntry::Attributes, options)?;
            writer.write_all(self.attributes.as_bytes())?;
            writer.start_file(OnePasswordEntry::Data, options)?;
            writer.write_all(self.data.as_bytes())?;
            Ok(writer.finish()?.into_inner())
        }

        pub(super) fn current_attributes() -> &'static str {
            r#"{"version":3,"description":"1Password Unencrypted Export","createdAt":1585333569}"#
        }
    }
    #[test]
    fn converts_login_password_and_secure_note_items() -> anyhow::Result<()> {
        let data = r#"{
          "accounts":[{
            "vaults":[{
              "attrs":{"name":"Personal"},
              "items":[
                {
                  "categoryUuid":"001",
                  "state":"active",
                  "overview":{
                    "title":"GitHub",
                    "url":"https://github.com/login",
                    "urls":[
                      {"label":"","url":"https://github.com/login"},
                      {"label":"gist","url":"https://gist.github.com"}
                    ],
                    "tags":["work","code"]
                  },
                  "details":{
                    "loginFields":[
                      {"value":"alice","name":"username","fieldType":"T","designation":"username"},
                      {"value":"secret","name":"password","fieldType":"P","designation":"password"}
                    ],
                    "notesPlain":"Recovery codes elsewhere",
                    "sections":[{
                      "title":"Security",
                      "name":"security",
                      "fields":[
                        {"title":"PIN","id":"pin","value":{"concealed":"1234"}},
                        {"title":"TOTP","id":"otp","value":{"oneTimePassword":"otpauth://secret"}}
                      ]
                    }]
                  }
                },
                {
                  "categoryUuid":"005",
                  "overview":{"title":"Router"},
                  "details":{"password":"router-secret"}
                },
                {
                  "categoryUuid":"003",
                  "state":"archived",
                  "overview":{"title":"Private note"},
                  "details":{"notesPlain":"hello"}
                }
              ]
            }]
          }]
        }"#;
        let plan = OnePasswordExport::from(
            OnePasswordArchiveFixture {
                attributes: OnePasswordArchiveFixture::current_attributes(),
                data,
            }
            .build()?
            .as_slice(),
        )
        .plan()?;
        assert_eq!(plan.source_count, 3.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        assert_eq!(plan.items.len(), 3);

        let Some(SecretValue::Login(login)) = plan.items.first() else {
            panic!("expected login")
        };
        assert_eq!(login.website_url, "https://github.com/login");
        assert_eq!(login.username, "alice");
        assert_eq!(login.password, "secret");
        assert_eq!(
            login.notes,
            "Recovery codes elsewhere\n\n## 1Password\n- format: 1PUX\n- title: GitHub\n- vault: Personal\n- tags: work, code\n- url.gist: https://gist.github.com\n- Security.PIN: 1234\n- Security.TOTP: otpauth://secret"
        );

        let Some(SecretValue::Login(password)) = plan.items.get(1) else {
            panic!("expected password item as login")
        };
        assert_eq!(password.website_url, "Router");
        assert_eq!(password.password, "router-secret");

        assert_eq!(
            *plan
                .items
                .get(2)
                .unwrap_or_else(|| panic!("import fixture must contain a note")),
            SecretValue::SecureNote(SecureNoteSecret {
                title: "Private note".to_owned(),
                note: "hello\n\n## 1Password\n- format: 1PUX\n- vault: Personal\n- state: archived"
                    .to_owned(),
            })
        );
        Ok(())
    }

    #[test]
    fn accepts_wrapped_items_and_skips_unsupported_categories() -> anyhow::Result<()> {
        let data = r#"{
          "accounts": [{
            "vaults": [{
              "items": [
                {"item":{"categoryUuid":"003","overview":{"title":"Wrapped"},"details":{"notesPlain":"ok"}}},
                {"categoryUuid":"002","overview":{"title":"Credit card"},"details":{"sections":[{"fields":[
                  {"id":"cardholder","value":"Ada"},
                  {"id":"ccnum","value":{"creditCardNumber":"4111111111111111"}},
                  {"id":"expiry","value":{"monthYear":203012}},
                  {"id":"cvv","value":{"concealed":"123"}}
                ]}]}},
                {"categoryUuid":"006","overview":{"title":"Document"}},
                {"categoryUuid":"109","overview":{"title":"SSH key"}}
              ]
            }]
          }]
        }"#;
        let plan = OnePasswordExport::from(
            OnePasswordArchiveFixture {
                attributes: OnePasswordArchiveFixture::current_attributes(),
                data,
            }
            .build()?
            .as_slice(),
        )
        .plan()?;
        assert_eq!(plan.source_count, 4.into());
        assert_eq!(plan.skipped_unsupported, 2.into());
        assert_eq!(plan.items.len(), 2);
        let Some(SecretValue::CreditCard(card)) = plan.items.get(1) else {
            panic!("expected credit card");
        };
        assert_eq!(card.number, "4111111111111111");
        assert_eq!(card.expiration_month, "12");
        assert_eq!(card.expiration_year, "2030");
        Ok(())
    }

    #[test]
    fn rejects_non_archives_missing_entries_and_unknown_versions() -> anyhow::Result<()> {
        let Err(error) = OnePasswordExport::from(b"not a zip".as_slice()).plan() else {
            anyhow::bail!("invalid archive was accepted");
        };
        assert!(matches!(
            error,
            OnePasswordImportError::InvalidArchive(OnePasswordArchiveError::InvalidContents(_))
        ));
        assert_eq!(
            error.to_string(),
            "This is not a valid 1Password 1PUX archive: invalid export contents"
        );

        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file(OnePasswordEntry::Data, SimpleFileOptions::default())?;
        let missing_attributes = writer.finish()?.into_inner();
        let Err(error) = OnePasswordExport::from(missing_attributes.as_slice()).plan() else {
            anyhow::bail!("archive without attributes was accepted");
        };
        assert!(matches!(
            error,
            OnePasswordImportError::MissingEntry {
                entry: OnePasswordEntry::Attributes,
                ..
            }
        ));
        assert_eq!(
            error.to_string(),
            "The 1Password export is missing export.attributes."
        );

        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file(OnePasswordEntry::Attributes, SimpleFileOptions::default())?;
        writer.write_all(OnePasswordArchiveFixture::current_attributes().as_bytes())?;
        let missing_data = writer.finish()?.into_inner();
        let Err(error) = OnePasswordExport::from(missing_data.as_slice()).plan() else {
            anyhow::bail!("archive without data was accepted");
        };
        assert!(matches!(
            error,
            OnePasswordImportError::MissingEntry {
                entry: OnePasswordEntry::Data,
                ..
            }
        ));
        assert_eq!(
            error.to_string(),
            "The 1Password export is missing export.data."
        );

        let future = OnePasswordArchiveFixture {
            attributes: r#"{"version":4,"description":"1Password Unencrypted Export"}"#,
            data: r#"{"accounts":[]}"#,
        }
        .build()?;
        assert!(matches!(
            OnePasswordExport::from(future.as_slice()).plan(),
            Err(OnePasswordImportError::UnsupportedVersion(version))
                if version == 4.into()
        ));
        Ok(())
    }

    #[test]
    fn rejects_oversized_archives_before_parsing() {
        let archive = vec![0_u8; BoundedExport::MAX_ARCHIVE_BYTES + 1];
        assert!(matches!(
            OnePasswordExport::from(archive.as_slice()).plan(),
            Err(OnePasswordImportError::ArchiveTooLarge(_))
        ));
    }
}
