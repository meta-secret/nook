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
    RequiredPasswordColumn, RequiredPasswordHeader,
};
use crate::{AuthenticatorSecret, CreditCardSecret, SecretValue, SecureNoteSecret};
use csv::StringRecord;
use personal::{BankPaymentColumns, IdColumns, PersonalInfoColumns};
use zeroize::Zeroizing;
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
            DashlaneCsvSelection::Detect => DashlaneCsvKind::try_from(&headers)?,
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

impl TryFrom<&CsvHeaders> for DashlaneCsvKind {
    type Error = DashlaneImportError;
    fn try_from(headers: &CsvHeaders) -> Result<Self, Self::Error> {
        use CsvExportColumn::{Exported, NotExported};
        let username = headers.find(&["username"]);
        if let (Exported(_), Exported(_)) = (username, headers.find(&["password"])) {
            return Ok(Self::Credentials);
        }
        if let (Exported(0), Exported(1), NotExported) =
            (headers.find(&["title"]), headers.find(&["note"]), username)
        {
            return Ok(Self::SecureNotes);
        }
        if let Exported(0) = headers.find(&["type"]) {
            if let (Exported(_), Exported(_)) =
                (headers.find(&["number"]), headers.find(&["expirationdate"]))
            {
                return Ok(Self::Ids);
            }
            if let Exported(_) = headers.find(&["firstname"]) {
                return Ok(Self::PersonalInfo);
            }
            if let Exported(_) = headers.find(&["accountname", "ccnumber"]) {
                return Ok(Self::Payments);
            }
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
    password: RequiredPasswordColumn,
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
            password: RequiredPasswordColumn::try_from(RequiredPasswordHeader::Standard(headers))
                .map_err(|_| DashlaneImportError::MissingColumn("password"))?,
            note: headers.find(&["note", "notes"]),
            url: headers.find(&["url", "website"]),
            category: headers.find(&["category", "folder"]),
            otp_secret: headers.find(&["otpSecret", "otp_secret"]),
            otp_url: headers.find(&["otpUrl", "otp_url"]),
        })
    }
    fn convert(&self, record: &StringRecord) -> Result<CsvRow, DashlaneImportError> {
        let csv_fields = CsvRecordFields::from(record);
        let title = Zeroizing::new(csv_fields.optional(self.title));
        let url = csv_fields.optional(self.url);
        let mut fields = LoginFields {
            website_url: match url.as_str() {
                "" => title.as_str().to_owned(),
                _ => url,
            },
            username: csv_fields.trimmed(self.username),
            notes: csv_fields.optional(self.note),
        };
        let password = self.password.read(record);
        let username2 = Zeroizing::new(csv_fields.optional(self.username2));
        let username3 = Zeroizing::new(csv_fields.optional(self.username3));
        let category = Zeroizing::new(csv_fields.optional(self.category));
        let otp_secret = Zeroizing::new(csv_fields.optional(self.otp_secret));
        let otp_url = Zeroizing::new(csv_fields.optional(self.otp_url));

        let mut metadata = Vec::new();
        if let Ok(entry) = (SourceLabelMetadata {
            key: "title",
            label: &title,
            website_url: &fields.website_url,
        })
        .entry()
        {
            metadata.push(entry);
        }
        if !category.trim().is_empty() {
            metadata.push(("category".to_owned(), category.trim().to_owned()));
        }
        if !username2.trim().is_empty() && username2.trim() != fields.username.trim() {
            metadata.push(("username2".to_owned(), username2.trim().to_owned()));
        }
        if !username3.trim().is_empty() && username3.trim() != fields.username.trim() {
            metadata.push(("username3".to_owned(), username3.trim().to_owned()));
        }
        DashlaneNotes {
            notes: &mut fields.notes,
        }
        .append(metadata);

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
                    &fields.username,
                    &otp_value,
                    "SHA1",
                    "6",
                    "30",
                    "",
                    &fields.website_url,
                )
            };
            ExportedOtp::try_from(authenticator)?
        };
        CsvCredential { fields, password }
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
