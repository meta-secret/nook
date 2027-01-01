#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Original CSV reader and admitted columns consume ordered conversion.
use super::super::import_support::{
    CsvHeaders, CsvRecordFields, ImportMetadata, ImportMetadataEntry, SourceLabelMetadata,
};
use super::{ApplePasswordsColumn, ApplePasswordsImportError, ApplePasswordsImportPlan};
use crate::AuthenticatorSecret;
use crate::secrets::import_support::CsvExportColumn;
use csv::StringRecord;
use zeroize::Zeroizing;

use crate::secrets::import_support::csv_reader::{
    BoundCsv, BoundedCsv, CsvAdmission, CsvCredential, CsvRow, CsvRowPolicy, CsvSchema,
    ExportedOtp, LoginFields, MissingPasswordColumn, RequiredPasswordColumn,
    RequiredPasswordHeader,
};

impl ApplePasswordsColumn {
    fn find(self, headers: &CsvHeaders) -> CsvExportColumn {
        match self {
            Self::Title => headers.find(&["Title"]),
            Self::Url => headers.find(&["URL"]),
            Self::Username => headers.find(&["Username"]),
            Self::Password => RequiredPasswordHeader::Standard(headers).find(),
        }
    }
}

enum OptionalApplePasswordsColumn {
    Notes,
    OtpAuth,
}

impl OptionalApplePasswordsColumn {
    fn find(self, headers: &CsvHeaders) -> CsvExportColumn {
        match self {
            Self::Notes => headers.find(&["Notes"]),
            Self::OtpAuth => headers.find(&["OTPAuth"]),
        }
    }
}

impl From<MissingPasswordColumn> for ApplePasswordsImportError {
    fn from(_: MissingPasswordColumn) -> Self {
        Self::MissingColumn(ApplePasswordsColumn::Password)
    }
}

#[derive(Clone, Copy)]
struct ApplePasswordColumns {
    title: usize,
    url: usize,
    username: usize,
    password: RequiredPasswordColumn,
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
        let csv =
            BoundedCsv::try_from(self.text).map_err(|_| ApplePasswordsImportError::CsvTooLarge)?;
        CheckedApplePasswordsCsv::try_from(csv)
    }
}
impl<'a> TryFrom<BoundedCsv<'a>> for CheckedApplePasswordsCsv<'a> {
    type Error = ApplePasswordsImportError;
    fn try_from(csv: BoundedCsv<'a>) -> Result<Self, Self::Error> {
        let rows = csv.bind::<ApplePasswordColumns>(())?;
        Ok(CheckedApplePasswordsCsv { rows })
    }
}
/// Private admitted readers cannot be constructed by export consumers.
/// ```compile_fail,E0603
/// use nook_core::apple_passwords_import::records::CheckedApplePasswordsCsv;
/// ```
pub(super) struct CheckedApplePasswordsCsv<'a> {
    rows: BoundCsv<'a, ApplePasswordColumns>,
}
impl CheckedApplePasswordsCsv<'_> {
    pub(super) fn collect(self) -> Result<ApplePasswordsImportPlan, ApplePasswordsImportError> {
        let collection = self.rows.collect()?;
        Ok(ApplePasswordsImportPlan {
            items: collection.items,
            source_count: collection.source_count,
            skipped_unsupported: collection.skipped_unsupported,
        })
    }
}
impl TryFrom<&StringRecord> for ApplePasswordColumns {
    type Error = ApplePasswordsImportError;
    fn try_from(record: &StringRecord) -> Result<Self, Self::Error> {
        let headers = CsvHeaders::from(record);
        let required = |column: ApplePasswordsColumn| {
            column
                .find(&headers)
                .required(ApplePasswordsImportError::MissingColumn(column))
        };
        Ok(Self {
            title: required(ApplePasswordsColumn::Title)?,
            url: required(ApplePasswordsColumn::Url)?,
            username: required(ApplePasswordsColumn::Username)?,
            password: RequiredPasswordColumn::try_from(RequiredPasswordHeader::Standard(&headers))?,
            notes: OptionalApplePasswordsColumn::Notes.find(&headers),
            otp_auth: OptionalApplePasswordsColumn::OtpAuth.find(&headers),
        })
    }
}
struct ApplePasswordTitle<'a> {
    title: &'a str,
    website_url: &'a str,
}
impl ApplePasswordTitle<'_> {
    fn append_to(&self, notes: &mut String) {
        if let Ok(entry) = ImportMetadataEntry::try_from(SourceLabelMetadata {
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
impl CsvSchema for ApplePasswordColumns {
    type Error = ApplePasswordsImportError;
    type Selection = ();
    const ROWS: CsvRowPolicy<Self::Error> =
        CsvRowPolicy::CountAll(ApplePasswordsImportError::TooManyRecords);
    fn admit(source: CsvAdmission<'_, Self>) -> Result<Self, Self::Error> {
        Self::try_from(source.headers)
    }
    fn convert(&self, record: &StringRecord) -> Result<CsvRow, ApplePasswordsImportError> {
        let csv_fields = CsvRecordFields::from(record);
        let title = Zeroizing::new(csv_fields.trimmed(self.title));
        let url = csv_fields.trimmed(self.url);
        let mut fields = LoginFields {
            website_url: match url.as_str() {
                "" => title.as_str().to_owned(),
                _ => url,
            },
            username: csv_fields.trimmed(self.username),
            notes: csv_fields.optional(self.notes),
        };
        let password = self.password.read(record);
        let otp_auth = Zeroizing::new(csv_fields.optional(self.otp_auth));
        ApplePasswordTitle {
            title: &title,
            website_url: &fields.website_url,
        }
        .append_to(&mut fields.notes);

        let otp = match otp_auth.as_str() {
            "" => ExportedOtp::Absent,
            uri => ExportedOtp::try_from(AuthenticatorSecret::try_from(uri))?,
        };
        CsvCredential { fields, password }
            .with_otp(otp)
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::{ApplePasswordsColumn, ApplePasswordsCsvInput, ApplePasswordsImportError};
    use crate::SecretValue;

    #[test]
    fn required_column_order_and_duplicate_first_match_are_preserved() -> anyhow::Result<()> {
        for (csv, expected) in [
            ("Other\n", ApplePasswordsColumn::Title),
            ("Title\n", ApplePasswordsColumn::Url),
            ("Title,URL\n", ApplePasswordsColumn::Username),
            ("Title,URL,Username\n", ApplePasswordsColumn::Password),
            (
                "Title,URL,Username,secret\n",
                ApplePasswordsColumn::Password,
            ),
        ] {
            match ApplePasswordsCsvInput::from(csv).plan() {
                Err(ApplePasswordsImportError::MissingColumn(column)) => {
                    assert_eq!(column, expected);
                }
                _ => anyhow::bail!("missing required column must reject"),
            }
        }
        let plan = ApplePasswordsCsvInput::from(concat!(
            "Title,URL,Username,Password,Password,Notes,Notes,OTP_Auth,OTPAuth\n",
            "Example,,alice,first,second,kept,ignored,,invalid\n",
        ))
        .plan()?;
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected login")
        };
        assert_eq!(login.password, "first");
        assert_eq!(login.notes, "kept");
        assert_eq!(plan.skipped_unsupported, 0.into());
        Ok(())
    }
}
