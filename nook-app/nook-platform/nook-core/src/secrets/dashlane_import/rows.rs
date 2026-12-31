#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! CSV schema admission and conversion bound to the original reader.
mod personal;
use super::super::import_support::{
    CsvHeaders, CsvRecordFields, ImportItemDisposition, ImportMetadata, ImportSkipReason,
    SourceLabelMetadata,
};
use super::{DashlaneImportError, DashlaneImportPlan};
use crate::CreditCardFields;
use crate::secrets::import_support::CsvExportColumn;
use crate::secrets::import_support::csv_reader::{
    BoundCsv, BoundedCsv, CsvCredential, CsvRow, CsvRowPolicy, CsvSchema, ExportedOtp, LoginFields,
    PasswordColumn,
};
use crate::{AuthenticatorSecret, CreditCardSecret, SecretValue, SecureNoteSecret};
use csv::StringRecord;
use personal::{BankPaymentColumns, IdColumns, PersonalInfoColumns};
#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::EnumString)]
pub(super) enum DashlaneCsvKind {
    #[strum(serialize = "credentials", serialize = "credential")]
    Credentials,
    #[strum(
        serialize = "securenotes",
        serialize = "securenote",
        serialize = "notes"
    )]
    SecureNotes,
    #[strum(serialize = "payments", serialize = "payment")]
    Payments,
    #[strum(serialize = "ids", serialize = "id")]
    Ids,
    #[strum(serialize = "personalinfo")]
    PersonalInfo,
}
pub(super) enum DashlaneCsvSelection {
    Detect,
    Archive(DashlaneCsvKind),
}
pub(super) struct DashlaneCsvInput<'a> {
    pub(super) text: &'a str,
    pub(super) selection: DashlaneCsvSelection,
}
impl<'a> DashlaneCsvInput<'a> {
    pub(super) fn check(self) -> Result<CheckedDashlaneCsv<'a>, DashlaneImportError> {
        let csv = BoundedCsv::try_from(self.text).map_err(|_| DashlaneImportError::CsvTooLarge)?;
        let rows = csv.bind::<DashlaneColumns>(self.selection)?;
        Ok(CheckedDashlaneCsv { rows })
    }
}
/// Reader and admitted columns cannot be replaced independently by consumers.
/// ```compile_fail,E0603
/// use nook_core::dashlane_import::rows::CheckedDashlaneCsv;
/// ```
pub(super) struct CheckedDashlaneCsv<'a> {
    rows: BoundCsv<'a, DashlaneColumns>,
}
impl<'a> CheckedDashlaneCsv<'a> {
    pub(super) fn detect(csv: BoundedCsv<'a>) -> Result<Self, DashlaneImportError> {
        let rows = csv.bind::<DashlaneColumns>(DashlaneCsvSelection::Detect)?;
        Ok(Self { rows })
    }
    pub(super) fn collect(self) -> Result<DashlaneImportPlan, DashlaneImportError> {
        let collection = self.rows.collect()?;
        Ok(DashlaneImportPlan {
            items: collection.items,
            source_count: collection.source_count,
            skipped_unsupported: collection.skipped_unsupported,
        })
    }
}
enum DashlaneColumns {
    Credentials(CredentialColumns),
    SecureNotes(SecureNoteColumns),
    Payments(PaymentColumns),
    Ids(IdColumns),
    PersonalInfo(PersonalInfoColumns),
}
impl CsvSchema for DashlaneColumns {
    type Error = DashlaneImportError;
    type Selection = DashlaneCsvSelection;
    const ROWS: CsvRowPolicy<Self::Error> =
        CsvRowPolicy::CountAll(DashlaneImportError::TooManyRecords);
    fn admit(record: &StringRecord, selection: Self::Selection) -> Result<Self, Self::Error> {
        let headers = CsvHeaders::from(record);
        let kind = match selection {
            DashlaneCsvSelection::Detect => DashlaneCsvKind::detect(&headers.names)?,
            DashlaneCsvSelection::Archive(kind) => kind,
        };
        let columns = match kind {
            DashlaneCsvKind::Credentials => {
                DashlaneColumns::Credentials(CredentialColumns::from_headers(&headers)?)
            }
            DashlaneCsvKind::SecureNotes => {
                DashlaneColumns::SecureNotes(SecureNoteColumns::from_headers(&headers)?)
            }
            DashlaneCsvKind::Payments => {
                DashlaneColumns::Payments(PaymentColumns::from_headers(&headers)?)
            }
            DashlaneCsvKind::Ids => DashlaneColumns::Ids(IdColumns::from_headers(&headers)?),
            DashlaneCsvKind::PersonalInfo => {
                DashlaneColumns::PersonalInfo(PersonalInfoColumns::from_headers(&headers)?)
            }
        };

        Ok(columns)
    }
    fn convert(&self, record: &StringRecord) -> Result<CsvRow, DashlaneImportError> {
        match self {
            Self::Credentials(columns) => columns.convert(record),
            Self::SecureNotes(columns) => Ok(columns.convert(record).into()),
            Self::Payments(columns) => Ok(columns.convert(record).into()),
            Self::Ids(columns) => Ok(columns.convert(record).into()),
            Self::PersonalInfo(columns) => Ok(columns.convert(record).into()),
        }
    }
}

impl DashlaneCsvKind {
    fn detect(names: &[String]) -> Result<Self, DashlaneImportError> {
        if names.iter().any(|header| header == "username")
            && names.iter().any(|header| header == "password")
        {
            return Ok(DashlaneCsvKind::Credentials);
        }
        if names.first().is_some_and(|header| header == "title")
            && names.get(1).is_some_and(|header| header == "note")
            && !names.iter().any(|header| header == "username")
        {
            return Ok(DashlaneCsvKind::SecureNotes);
        }
        if names.first().is_some_and(|header| header == "type")
            && names.iter().any(|header| header == "number")
            && names.iter().any(|header| header == "expirationdate")
        {
            return Ok(DashlaneCsvKind::Ids);
        }
        if names.first().is_some_and(|header| header == "type")
            && names.iter().any(|header| header == "firstname")
        {
            return Ok(DashlaneCsvKind::PersonalInfo);
        }
        if names.first().is_some_and(|header| header == "type")
            && names
                .iter()
                .any(|header| header == "accountname" || header == "ccnumber")
        {
            return Ok(DashlaneCsvKind::Payments);
        }
        Err(DashlaneImportError::MissingColumn("username"))
    }
}
#[derive(Clone, Copy)]
struct CredentialColumns {
    username: usize,
    username2: CsvExportColumn,
    username3: CsvExportColumn,
    title: CsvExportColumn,
    password: PasswordColumn,
    note: CsvExportColumn,
    url: CsvExportColumn,
    category: CsvExportColumn,
    otp_secret: CsvExportColumn,
    otp_url: CsvExportColumn,
}

#[derive(Clone, Copy)]
struct SecureNoteColumns {
    title: usize,
    note: usize,
}

#[derive(Clone, Copy)]
struct PaymentColumns {
    kind: usize,
    account_name: CsvExportColumn,
    account_holder: CsvExportColumn,
    cc_number: CsvExportColumn,
    code: CsvExportColumn,
    expiration_month: CsvExportColumn,
    expiration_year: CsvExportColumn,
    bank: BankPaymentColumns,
}

impl CredentialColumns {
    fn from_headers(headers: &CsvHeaders) -> Result<Self, DashlaneImportError> {
        Ok(CredentialColumns {
            username: headers
                .find(&["username"])
                .required(DashlaneImportError::MissingColumn("username"))?,
            username2: headers.find(&["username2"]),
            username3: headers.find(&["username3"]),
            title: headers.find(&["title", "name"]),
            password: headers
                .find(&["password"])
                .required(DashlaneImportError::MissingColumn("password"))?
                .into(),
            note: headers.find(&["note", "notes"]),
            url: headers.find(&["url", "website"]),
            category: headers.find(&["category", "folder"]),
            otp_secret: headers.find(&["otpSecret", "otp_secret"]),
            otp_url: headers.find(&["otpUrl", "otp_url"]),
        })
    }
    fn convert(&self, record: &StringRecord) -> Result<CsvRow, DashlaneImportError> {
        let csv_fields = CsvRecordFields::from(record);
        let username = csv_fields.trimmed(self.username);
        let username2 = csv_fields.optional(self.username2);
        let username3 = csv_fields.optional(self.username3);
        let title = csv_fields.optional(self.title);
        let password = self.password.read(record);
        let mut notes = csv_fields.optional(self.note);
        let url = csv_fields.optional(self.url);
        let category = csv_fields.optional(self.category);
        let otp_secret = csv_fields.optional(self.otp_secret);
        let otp_url = csv_fields.optional(self.otp_url);

        let website_url = if url.is_empty() { title.clone() } else { url };

        let mut metadata = Vec::new();
        if let Ok(entry) = (SourceLabelMetadata {
            key: "title",
            label: &title,
            website_url: &website_url,
        })
        .entry()
        {
            metadata.push(entry);
        }
        if !category.trim().is_empty() {
            metadata.push(("category".to_owned(), category.trim().to_owned()));
        }
        if !username2.trim().is_empty() && username2.trim() != username.trim() {
            metadata.push(("username2".to_owned(), username2.trim().to_owned()));
        }
        if !username3.trim().is_empty() && username3.trim() != username.trim() {
            metadata.push(("username3".to_owned(), username3.trim().to_owned()));
        }
        DashlaneNotes { notes: &mut notes }.append(metadata);

        let otp_value = if otp_url.is_empty() {
            otp_secret
        } else {
            otp_url
        };
        let otp = if otp_value.is_empty() {
            ExportedOtp::Absent
        } else {
            let authenticator = if otp_value.trim().starts_with("otpauth://") {
                AuthenticatorSecret::from_otpauth_uri(&otp_value)
            } else {
                AuthenticatorSecret::from_form_fields(
                    &title,
                    &username,
                    &otp_value,
                    "SHA1",
                    "6",
                    "30",
                    "",
                    &website_url,
                )
            };
            ExportedOtp::try_from(authenticator)?
        };
        CsvCredential {
            fields: LoginFields {
                website_url,
                username,
                notes,
            },
            password,
        }
        .with_otp(otp)
        .map_err(Into::into)
    }
}
impl SecureNoteColumns {
    fn from_headers(headers: &CsvHeaders) -> Result<Self, DashlaneImportError> {
        Ok(SecureNoteColumns {
            title: headers
                .find(&["title"])
                .required(DashlaneImportError::MissingColumn("title"))?,
            note: headers
                .find(&["note"])
                .required(DashlaneImportError::MissingColumn("note"))?,
        })
    }
    fn convert(&self, record: &StringRecord) -> ImportItemDisposition {
        let csv_fields = CsvRecordFields::from(record);
        let title = csv_fields.trimmed(self.title);
        let note = csv_fields.trimmed(self.note);
        if title.is_empty() {
            return ImportItemDisposition::Skipped(ImportSkipReason::IncompletePayload);
        }
        ImportItemDisposition::Imported(SecretValue::SecureNote(SecureNoteSecret { title, note }))
    }
}
impl PaymentColumns {
    fn from_headers(headers: &CsvHeaders) -> Result<Self, DashlaneImportError> {
        Ok(PaymentColumns {
            kind: headers
                .find(&["type"])
                .required(DashlaneImportError::MissingColumn("type"))?,
            account_name: headers.find(&["account_name", "account name"]),
            account_holder: headers.find(&["account_holder", "account holder"]),
            cc_number: headers.find(&["cc_number", "cc number"]),
            code: headers.find(&["code", "cvv"]),
            expiration_month: headers.find(&["expiration_month", "expiration month"]),
            expiration_year: headers.find(&["expiration_year", "expiration year"]),
            bank: BankPaymentColumns::from_headers(headers),
        })
    }
    fn convert(&self, record: &StringRecord) -> ImportItemDisposition {
        let csv_fields = CsvRecordFields::from(record);
        let kind = csv_fields.trimmed(self.kind);
        if kind.trim().eq_ignore_ascii_case("credit_card") {
            let account_name = csv_fields.optional(self.account_name);
            let account_holder = csv_fields.optional(self.account_holder);
            let number = csv_fields.optional(self.cc_number);
            let code = csv_fields.optional(self.code);
            let expiration_month = csv_fields.optional(self.expiration_month);
            let expiration_year = csv_fields.optional(self.expiration_year);
            let title = if account_name.is_empty() {
                "Credit card".to_owned()
            } else {
                account_name.clone()
            };
            let cardholder = if account_holder.is_empty() {
                account_name
            } else {
                account_holder
            };
            match CreditCardSecret::from_fields(CreditCardFields {
                title: &title,
                cardholder_name: &cardholder,
                number: &number,
                expiration_month: &expiration_month,
                expiration_year: &expiration_year,
                cvv: &code,
                notes: "",
            }) {
                Ok(mut card) => {
                    DashlaneNotes {
                        notes: &mut card.notes,
                    }
                    .append([("type".to_owned(), kind)]);
                    ImportItemDisposition::Imported(SecretValue::CreditCard(card))
                }
                Err(_) => ImportItemDisposition::Skipped(ImportSkipReason::InvalidCard),
            }
        } else if kind.trim().eq_ignore_ascii_case("bank") {
            self.bank.convert(record)
        } else {
            ImportItemDisposition::Skipped(ImportSkipReason::UnsupportedKind)
        }
    }
}
struct DashlaneNotes<'a> {
    notes: &'a mut String,
}
impl DashlaneNotes<'_> {
    fn append(self, metadata: impl IntoIterator<Item = (String, String)>) {
        ImportMetadata {
            heading: "Dashlane",
            entries: metadata,
        }
        .append_to(self.notes);
    }
}

#[cfg(test)]
mod tests {
    use super::{DashlaneCsvInput, DashlaneCsvKind, DashlaneCsvSelection, DashlaneImportError};
    use crate::SecretValue;

    #[test]
    fn checked_reader_keeps_reordered_columns_and_exact_password_bytes() -> anyhow::Result<()> {
        let text = "password,username,title,url,note\n\"  sécret 🔑  \", alice ,Example,https://example.com, notes \n";
        let checked = DashlaneCsvInput {
            text,
            selection: DashlaneCsvSelection::Detect,
        }
        .check()?;

        let plan = checked.collect()?;
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected one login")
        };
        assert_eq!(login.password, "  sécret 🔑  ");
        assert_eq!(login.username, "alice");
        assert_eq!(login.notes, "notes\n\n## Dashlane\n- title: Example");
        Ok(())
    }

    #[test]
    fn header_precedence_and_required_columns_are_unchanged() -> anyhow::Result<()> {
        let mut plan = DashlaneCsvInput {
            text: "title,note,username,password\nTitle,Note,alice,secret\n",
            selection: DashlaneCsvSelection::Detect,
        }
        .check()?
        .collect()?;
        assert!(matches!(plan.items.pop(), Some(SecretValue::Login(_))));
        for (text, category, missing) in [
            ("password\n", DashlaneCsvKind::Credentials, "username"),
            ("username\n", DashlaneCsvKind::Credentials, "password"),
            ("title\n", DashlaneCsvKind::SecureNotes, "note"),
            ("account_name\n", DashlaneCsvKind::Payments, "type"),
        ] {
            match (DashlaneCsvInput {
                text,
                selection: DashlaneCsvSelection::Archive(category),
            })
            .check()
            {
                Err(DashlaneImportError::MissingColumn(column)) => {
                    assert_eq!(column, missing);
                }
                _ => anyhow::bail!("category-specific required column must reject admission"),
            }
        }
        Ok(())
    }

    #[test]
    fn metadata_order_and_secondary_usernames_are_preserved() -> anyhow::Result<()> {
        let text = "username,username2,username3,title,password,note,url,category\nalice,bob,carol,Work Login,pw,original,https://example.com,Team\n";
        let plan = DashlaneCsvInput {
            text,
            selection: DashlaneCsvSelection::Detect,
        }
        .check()?
        .collect()?;
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected login")
        };
        assert_eq!(
            login.notes,
            "original\n\n## Dashlane\n- title: Work Login\n- category: Team\n- username2: bob\n- username3: carol"
        );
        Ok(())
    }

    #[test]
    fn otp_url_precedence_and_missing_password_counts_are_preserved() -> anyhow::Result<()> {
        let text = "username,password,title,otpSecret,otpUrl\nalice,,Example,JBSWY3DPEHPK3PXP,0\nbob,,Example,JBSWY3DPEHPK3PXP,\n";
        let plan = DashlaneCsvInput {
            text,
            selection: DashlaneCsvSelection::Detect,
        }
        .check()?
        .collect()?;
        assert_eq!(plan.source_count, 2.into());
        assert_eq!(plan.skipped_unsupported, 3.into());
        assert!(matches!(
            plan.items.as_slice(),
            [SecretValue::Authenticator(_)]
        ));
        Ok(())
    }

    #[test]
    fn unsupported_payment_and_empty_note_rows_keep_skip_counts() -> anyhow::Result<()> {
        for (text, selection, skipped) in [
            (
                "type,account_name,cc_number\nbank,Checking,1\ncredit_card,Bad,invalid\n",
                DashlaneCsvSelection::Detect,
                2,
            ),
            ("title,note\n,content\n", DashlaneCsvSelection::Detect, 1),
        ] {
            let plan = DashlaneCsvInput { text, selection }.check()?.collect()?;
            assert_eq!(plan.source_count, skipped.into());
            assert_eq!(plan.skipped_unsupported, skipped.into());
            assert!(plan.items.is_empty());
        }
        Ok(())
    }
}
