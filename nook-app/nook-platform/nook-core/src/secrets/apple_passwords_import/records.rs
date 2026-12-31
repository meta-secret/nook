#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Original CSV reader and admitted columns consume ordered conversion.
use super::super::import_support::{
    CsvHeaders, CsvImportConversion, CsvImportReader, CsvRecordFields, ImportMetadata,
    MAX_CSV_BYTES, SourceLabelMetadata,
};
use super::{ApplePasswordsImportError, ApplePasswordsImportPlan};
use crate::secrets::import_support::CsvExportColumn;
use crate::{
    AuthenticatorIssuerHostsError, AuthenticatorSecret, LoginSecret, SecretValue, ValidationError,
};
use csv::StringRecord;
#[derive(Clone, Copy)]
struct ApplePasswordColumns {
    title: usize,
    url: usize,
    username: usize,
    password: usize,
    notes: CsvExportColumn,
    otp_auth: CsvExportColumn,
}

/// A CSV input retains its source bytes until the admitted reader is consumed.
/// ```
/// use nook_core::ApplePasswordsCsvInput;
/// let csv = "Title,URL,Username,Password\n";
/// let plan = ApplePasswordsCsvInput::from(csv).plan()?;
/// assert!(plan.items.is_empty());
/// # Ok::<(), nook_core::ApplePasswordsImportError>(())
/// ```
/// ```compile_fail,E0382
/// use nook_core::ApplePasswordsCsvInput;
/// let input = ApplePasswordsCsvInput::from("Title,URL,Username,Password\n");
/// let _first = input.plan();
/// let _second = input.plan();
/// ```
/// ```compile_fail,E0502
/// use nook_core::ApplePasswordsCsvInput;
/// let mut csv = String::from("Title,URL,Username,Password\n");
/// let input = ApplePasswordsCsvInput::from(csv.as_str());
/// csv.clear();
/// let _result = input.plan();
/// ```
/// ```compile_fail,E0599
/// use nook_core::ApplePasswordsCsvInput;
/// let input = ApplePasswordsCsvInput::from("");
/// let _duplicate = input.clone();
/// ```
#[derive(derive_more::From)]
pub struct ApplePasswordsCsvInput<'a> {
    text: &'a str,
}
impl<'a> ApplePasswordsCsvInput<'a> {
    pub fn plan(self) -> Result<ApplePasswordsImportPlan, ApplePasswordsImportError> {
        self.check()?.collect()
    }
    fn check(self) -> Result<CheckedApplePasswordsCsv<'a>, ApplePasswordsImportError> {
        if self.text.len() > MAX_CSV_BYTES {
            return Err(ApplePasswordsImportError::CsvTooLarge);
        }
        let reader = CsvImportReader::from(self.text);
        let read = reader.headers()?;
        let reader = read.reader;
        let columns = ApplePasswordColumns::try_from(&read.headers)?;
        Ok(CheckedApplePasswordsCsv { reader, columns })
    }
}
/// Private admitted readers cannot be constructed by export consumers.
/// ```compile_fail,E0603
/// use nook_core::apple_passwords_import::records::CheckedApplePasswordsCsv;
/// ```
struct CheckedApplePasswordsCsv<'a> {
    reader: CsvImportReader<'a>,
    columns: ApplePasswordColumns,
}
impl CheckedApplePasswordsCsv<'_> {
    fn collect(self) -> Result<ApplePasswordsImportPlan, ApplePasswordsImportError> {
        let collection = self.reader.collect_fallible(
            CsvImportConversion {
                too_many_records: ApplePasswordsImportError::TooManyRecords,
                convert: |record: &StringRecord| self.columns.convert(record),
            },
            |items: Vec<SecretValue>| {
                for mut item in items {
                    item.zeroize_plaintext();
                }
            },
        )?;
        Ok(ApplePasswordsImportPlan {
            items: collection.items,
            source_count: collection.source_count.into(),
            skipped_unsupported: collection.skipped_unsupported.into(),
        })
    }
}
impl TryFrom<&StringRecord> for ApplePasswordColumns {
    type Error = ApplePasswordsImportError;

    fn try_from(record: &StringRecord) -> Result<Self, Self::Error> {
        let headers = CsvHeaders::from(record);
        Ok(Self {
            title: headers
                .find(&["Title"])
                .required(ApplePasswordsImportError::MissingColumn("Title"))?,
            url: headers
                .find(&["URL"])
                .required(ApplePasswordsImportError::MissingColumn("URL"))?,
            username: headers
                .find(&["Username"])
                .required(ApplePasswordsImportError::MissingColumn("Username"))?,
            password: headers
                .find(&["Password"])
                .required(ApplePasswordsImportError::MissingColumn("Password"))?,
            notes: headers.find(&["Notes"]),
            otp_auth: headers.find(&["OTPAuth"]),
        })
    }
}
struct ApplePasswordTitle<'a> {
    title: &'a str,
    website_url: &'a str,
}
impl ApplePasswordTitle<'_> {
    fn append_to(&self, notes: &mut String) {
        if let Ok(entry) = <(String, String)>::try_from(SourceLabelMetadata {
            key: "title",
            label: self.title,
            website_url: self.website_url,
        }) {
            ImportMetadata {
                heading: "Apple Passwords",
                entries: [entry],
            }
            .append_to(notes);
        }
    }
}
impl ApplePasswordColumns {
    fn convert(
        &self,
        record: &StringRecord,
    ) -> Result<(Vec<SecretValue>, usize), ApplePasswordsImportError> {
        let csv_fields = CsvRecordFields::from(record);
        let title = csv_fields.trimmed(self.title);
        let url = csv_fields.trimmed(self.url);
        let username = csv_fields.trimmed(self.username);
        let password = csv_fields.password(self.password);
        let mut notes = csv_fields.optional(self.notes);
        let otp_auth = csv_fields.optional(self.otp_auth);

        if title.is_empty()
            && url.is_empty()
            && username.is_empty()
            && password.is_empty()
            && notes.is_empty()
            && otp_auth.is_empty()
        {
            return Ok((Vec::new(), 1));
        }

        let website_url = if url.is_empty() { title.clone() } else { url };
        ApplePasswordTitle {
            title: &title,
            website_url: &website_url,
        }
        .append_to(&mut notes);

        let mut items = Vec::new();
        let mut skipped_unsupported = 0;

        if password.is_empty() {
            skipped_unsupported += 1;
        } else {
            items.push(SecretValue::Login(LoginSecret {
                website_url: website_url.clone(),
                username,
                password,
                notes,
            }));
        }

        if !otp_auth.is_empty() {
            match AuthenticatorSecret::try_from(otp_auth.as_str()) {
                Ok(mut authenticator) => {
                    if authenticator.website_url.trim().is_empty() && !website_url.trim().is_empty()
                    {
                        authenticator.website_url = website_url;
                    }
                    let authenticator = match authenticator.apply_inferred_website_url_if_empty() {
                        Ok(authenticator) => authenticator,
                        Err(error) => {
                            for item in &mut items {
                                item.zeroize_plaintext();
                            }
                            return Err(error.into());
                        }
                    };
                    items.push(SecretValue::Authenticator(authenticator));
                }
                Err(ValidationError::AuthenticatorIssuerCatalogInvalid) => {
                    for item in &mut items {
                        item.zeroize_plaintext();
                    }
                    return Err(ApplePasswordsImportError::InvalidIssuerCatalog(
                        AuthenticatorIssuerHostsError::InvalidBundledCatalog,
                    ));
                }
                Err(_) => skipped_unsupported += 1,
            }
        }

        Ok((items, skipped_unsupported))
    }
}

#[cfg(test)]
mod tests {
    use super::{ApplePasswordsCsvInput, ApplePasswordsImportError, MAX_CSV_BYTES};
    use crate::SecretValue;

    #[test]
    fn checked_reader_keeps_reordered_schema_and_exact_password_bytes() -> anyhow::Result<()> {
        let csv = "Password,Username,URL,Title\n\"  sécret 🔑  \",alice,,Example\n";
        let checked = ApplePasswordsCsvInput::from(csv).check()?;
        assert_eq!(checked.columns.password, 0);
        let plan = checked.collect()?;
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected login")
        };
        assert_eq!(login.password, "  sécret 🔑  ");
        Ok(())
    }

    #[test]
    fn required_column_order_and_duplicate_first_match_are_preserved() -> anyhow::Result<()> {
        for (csv, expected) in [
            ("Other\n", "Title"),
            ("Title\n", "URL"),
            ("Title,URL\n", "Username"),
            ("Title,URL,Username\n", "Password"),
        ] {
            match ApplePasswordsCsvInput::from(csv).plan() {
                Err(ApplePasswordsImportError::MissingColumn(column)) => {
                    assert_eq!(column, expected);
                }
                _ => anyhow::bail!("missing required column must reject"),
            }
        }
        let plan = ApplePasswordsCsvInput::from(
            "Title,URL,Username,Password,Password\nExample,,alice,first,second\n",
        )
        .plan()?;
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected login")
        };
        assert_eq!(login.password, "first");
        Ok(())
    }

    #[test]
    fn csv_byte_and_record_limits_precede_schema_or_conversion() {
        let oversized = "x".repeat(MAX_CSV_BYTES + 1);
        assert!(matches!(
            ApplePasswordsCsvInput::from(oversized.as_str()).plan(),
            Err(ApplePasswordsImportError::CsvTooLarge)
        ));
        let rows = format!("Title,URL,Username,Password\n{}", ",,,\n".repeat(100_001));
        assert!(matches!(
            ApplePasswordsCsvInput::from(rows.as_str()).plan(),
            Err(ApplePasswordsImportError::TooManyRecords)
        ));
    }
}
