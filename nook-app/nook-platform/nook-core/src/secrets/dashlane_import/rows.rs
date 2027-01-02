#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! CSV schema admission and conversion bound to the original reader.
mod personal;
use super::super::import_support::archive::CsvExportError;
use super::super::import_support::{
    CsvHeaders, CsvRecordFields, ImportItemDisposition, ImportMetadata, ImportMetadataEntry,
    ImportSkipReason, SourceLabelMetadata,
};
use super::{DashlaneColumn, DashlaneImportError, DashlaneImportPlan, DashlaneOptionalColumn};
use crate::CreditCardFields;
use crate::secrets::import_support::CsvExportColumn;
use crate::secrets::import_support::csv_reader::{
    BoundCsv, BoundedCsv, CsvAdmission, CsvCredential, CsvRow, CsvRowPolicy, CsvSchema,
    ExportedOtp, LoginFields, RequiredPasswordColumn, RequiredPasswordHeader,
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
        let csv = BoundedCsv::try_from(self.text).map_err(CsvExportError::from)?;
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
    fn admit(source: CsvAdmission<'_, Self>) -> Result<Self, Self::Error> {
        let CsvAdmission { headers, selection } = source;
        let headers = CsvHeaders::from(headers);
        let kind = match selection {
            DashlaneCsvSelection::Detect => DashlaneCsvKind::try_from(&headers)?,
            DashlaneCsvSelection::Archive(kind) => kind,
        };
        let columns = match kind {
            DashlaneCsvKind::Credentials => {
                DashlaneColumns::Credentials(CredentialColumns::try_from(&headers)?)
            }
            DashlaneCsvKind::SecureNotes => {
                DashlaneColumns::SecureNotes(SecureNoteColumns::try_from(&headers)?)
            }
            DashlaneCsvKind::Payments => {
                DashlaneColumns::Payments(PaymentColumns::try_from(&headers)?)
            }
            DashlaneCsvKind::Ids => DashlaneColumns::Ids(IdColumns::try_from(&headers)?),
            DashlaneCsvKind::PersonalInfo => {
                DashlaneColumns::PersonalInfo(PersonalInfoColumns::try_from(&headers)?)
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
        let username = DashlaneColumn::Username.find(headers);
        if let (Exported(_), Exported(_)) = (username, DashlaneColumn::Password.find(headers)) {
            return Ok(Self::Credentials);
        }
        if let (Exported(0), Exported(1), NotExported) = (
            DashlaneColumn::Title.find(headers),
            DashlaneColumn::Note.find(headers),
            username,
        ) {
            return Ok(Self::SecureNotes);
        }
        if let Exported(0) = DashlaneColumn::Type.find(headers) {
            if let (Exported(_), Exported(_)) = (
                DashlaneOptionalColumn::DocumentNumber.find(headers),
                DashlaneOptionalColumn::ExpirationDate.find(headers),
            ) {
                return Ok(Self::Ids);
            }
            if let Exported(_) = DashlaneOptionalColumn::FirstName.find(headers) {
                return Ok(Self::PersonalInfo);
            }
            for column in [
                DashlaneOptionalColumn::AccountName,
                DashlaneOptionalColumn::CardNumber,
            ] {
                if let Exported(_) = column.find(headers) {
                    return Ok(Self::Payments);
                }
            }
        }
        Err(DashlaneImportError::MissingColumn(DashlaneColumn::Username))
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

impl TryFrom<&CsvHeaders> for CredentialColumns {
    type Error = DashlaneImportError;
    fn try_from(headers: &CsvHeaders) -> Result<Self, Self::Error> {
        Ok(CredentialColumns {
            username: DashlaneColumn::Username.require(headers)?,
            username2: DashlaneOptionalColumn::Username2.find(headers),
            username3: DashlaneOptionalColumn::Username3.find(headers),
            title: DashlaneOptionalColumn::CredentialTitle.find(headers),
            password: RequiredPasswordHeader::Standard(headers)
                .find()
                .require_password(DashlaneImportError::MissingColumn(DashlaneColumn::Password))?,
            note: DashlaneOptionalColumn::CredentialNote.find(headers),
            url: DashlaneOptionalColumn::Url.find(headers),
            category: DashlaneOptionalColumn::Category.find(headers),
            otp_secret: DashlaneOptionalColumn::OtpSecret.find(headers),
            otp_url: DashlaneOptionalColumn::OtpUrl.find(headers),
        })
    }
}
impl CredentialColumns {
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
        if let Ok(entry) = ImportMetadataEntry::try_from(SourceLabelMetadata {
            key: "title",
            label: &title,
            website_url: &fields.website_url,
        }) {
            metadata.push(entry);
        }
        // ImportMetadata drops empty values and wipes each consumed value.
        metadata.push(ImportMetadataEntry {
            key: "category".to_owned().into(),
            value: category.trim().to_owned().into(),
        });
        for (key, alternate) in [
            ("username2", username2.trim()),
            ("username3", username3.trim()),
        ] {
            match alternate {
                repeated if repeated == fields.username.trim() => (),
                username => metadata.push(ImportMetadataEntry {
                    key: key.to_owned().into(),
                    value: username.to_owned().into(),
                }),
            }
        }
        DashlaneNotes {
            notes: &mut fields.notes,
        }
        .append(metadata);

        let otp_value = match otp_url.as_str() {
            "" => otp_secret.as_str(),
            url => url,
        };
        let otp = match otp_value {
            "" => ExportedOtp::Absent,
            uri if uri.starts_with("otpauth://") => {
                ExportedOtp::try_from(AuthenticatorSecret::try_from(uri))?
            }
            secret => ExportedOtp::try_from(AuthenticatorSecret::from_form_fields(
                &title,
                &fields.username,
                secret,
                "SHA1",
                "6",
                "30",
                "",
                &fields.website_url,
            ))?,
        };
        CsvCredential { fields, password }
            .with_otp(otp)
            .map_err(Into::into)
    }
}
impl TryFrom<&CsvHeaders> for SecureNoteColumns {
    type Error = DashlaneImportError;
    fn try_from(headers: &CsvHeaders) -> Result<Self, Self::Error> {
        Ok(SecureNoteColumns {
            title: DashlaneColumn::Title.require(headers)?,
            note: DashlaneColumn::Note.require(headers)?,
        })
    }
}
impl SecureNoteColumns {
    fn convert(&self, record: &StringRecord) -> ImportItemDisposition {
        match record.get(self.title).unwrap_or_default().trim() {
            "" => ImportItemDisposition::Skipped(ImportSkipReason::IncompletePayload),
            title => ImportItemDisposition::Imported(SecretValue::SecureNote(SecureNoteSecret {
                title: title.to_owned(),
                note: record.get(self.note).unwrap_or_default().trim().to_owned(),
            })),
        }
    }
}
#[derive(strum::EnumString)]
#[strum(ascii_case_insensitive)]
enum DashlanePaymentKind {
    #[strum(serialize = "credit_card")]
    CreditCard,
    #[strum(serialize = "bank")]
    Bank,
}

impl TryFrom<&CsvHeaders> for PaymentColumns {
    type Error = DashlaneImportError;
    fn try_from(headers: &CsvHeaders) -> Result<Self, Self::Error> {
        Ok(PaymentColumns {
            kind: DashlaneColumn::Type.require(headers)?,
            account_name: DashlaneOptionalColumn::AccountName.find(headers),
            account_holder: DashlaneOptionalColumn::AccountHolder.find(headers),
            cc_number: DashlaneOptionalColumn::CardNumber.find(headers),
            code: DashlaneOptionalColumn::Code.find(headers),
            expiration_month: DashlaneOptionalColumn::ExpirationMonth.find(headers),
            expiration_year: DashlaneOptionalColumn::ExpirationYear.find(headers),
            bank: BankPaymentColumns::from(headers),
        })
    }
}
impl PaymentColumns {
    fn convert(&self, record: &StringRecord) -> ImportItemDisposition {
        let kind = record.get(self.kind).unwrap_or_default().trim();
        match kind.parse::<DashlanePaymentKind>() {
            Ok(DashlanePaymentKind::Bank) => return self.bank.convert(record),
            Err(_) => return ImportItemDisposition::Skipped(ImportSkipReason::UnsupportedKind),
            Ok(DashlanePaymentKind::CreditCard) => (),
        }
        // Card fields stay borrowed from the export until the card is validated.
        let field = |column| match column {
            CsvExportColumn::NotExported => "",
            CsvExportColumn::Exported(index) => record.get(index).unwrap_or_default().trim(),
        };
        let account_name = field(self.account_name);
        let title = match account_name {
            "" => "Credit card",
            name => name,
        };
        let cardholder_name = match field(self.account_holder) {
            "" => account_name,
            holder => holder,
        };
        match CreditCardSecret::try_from(CreditCardFields {
            title,
            cardholder_name,
            number: field(self.cc_number),
            expiration_month: field(self.expiration_month),
            expiration_year: field(self.expiration_year),
            cvv: field(self.code),
            notes: "",
        }) {
            Ok(mut card) => {
                DashlaneNotes {
                    notes: &mut card.notes,
                }
                .append([ImportMetadataEntry {
                    key: "type".to_owned().into(),
                    value: kind.to_owned().into(),
                }]);
                ImportItemDisposition::Imported(SecretValue::CreditCard(card))
            }
            Err(_) => ImportItemDisposition::Skipped(ImportSkipReason::InvalidCard),
        }
    }
}
struct DashlaneNotes<'a> {
    notes: &'a mut String,
}
impl DashlaneNotes<'_> {
    fn append(self, metadata: impl IntoIterator<Item = ImportMetadataEntry>) {
        ImportMetadata {
            heading: "Dashlane",
            entries: metadata,
        }
        .append_to(self.notes);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CsvHeaders, DashlaneColumn, DashlaneCsvInput, DashlaneCsvKind, DashlaneCsvSelection,
        DashlaneImportError,
    };
    use crate::SecretValue;
    use csv::StringRecord;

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
        use DashlaneCsvKind::{Credentials, Ids, Payments, PersonalInfo, SecureNotes};
        let mut plan = DashlaneCsvInput {
            text: "title,note,username,password\nTitle,Note,alice,secret\n",
            selection: DashlaneCsvSelection::Detect,
        }
        .check()?
        .collect()?;
        assert!(matches!(plan.items.pop(), Some(SecretValue::Login(_))));
        for (text, category, missing) in [
            ("password\n", Credentials, DashlaneColumn::Username),
            ("username\n", Credentials, DashlaneColumn::Password),
            ("username,secret\n", Credentials, DashlaneColumn::Password),
            ("name,note\n", SecureNotes, DashlaneColumn::Title),
            ("title\n", SecureNotes, DashlaneColumn::Note),
            ("title,notes\n", SecureNotes, DashlaneColumn::Note),
            ("account_name\n", Payments, DashlaneColumn::Type),
            ("number\n", Ids, DashlaneColumn::Type),
            ("first_name\n", PersonalInfo, DashlaneColumn::Type),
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
    fn optional_headers_keep_category_precedence_after_normalization() -> anyhow::Result<()> {
        for (names, expected) in [
            (vec!["type", "ccNumber"], DashlaneCsvKind::Payments),
            (
                vec!["type", "account name", "First-Name"],
                DashlaneCsvKind::PersonalInfo,
            ),
            (
                vec!["type", "firstName", "number", "expiration date"],
                DashlaneCsvKind::Ids,
            ),
        ] {
            let headers = CsvHeaders::from(&StringRecord::from(names));
            assert_eq!(DashlaneCsvKind::try_from(&headers)?, expected);
        }
        Ok(())
    }

    #[test]
    fn primary_credential_headers_win_over_earlier_aliases() -> anyhow::Result<()> {
        let text = concat!(
            "username,password,name,notes,website,folder,title,note,url,category\n",
            "alice,pw,alias,alias,alias,alias,Example,original,https://example.com,Work\n",
        );
        let plan = DashlaneCsvInput {
            text,
            selection: DashlaneCsvSelection::Detect,
        }
        .check()?
        .collect()?;
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected one login")
        };
        assert_eq!(login.website_url, "https://example.com");
        assert_eq!(
            login.notes,
            "original\n\n## Dashlane\n- title: Example\n- category: Work"
        );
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
