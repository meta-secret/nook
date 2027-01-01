//! A size-checked source binds the header layout to exactly one CSV cursor.
use super::{
    CsvExportColumn, CsvHeaders, ImportItemDisposition, ImportSkipReason,
    SecretImportSourceRecordCount, SecretImportUnsupportedRecordCount,
};
use crate::secrets::lastpass_import::LastPassColumn;
use crate::{
    AuthenticatorIssuerHostsError, AuthenticatorSecret, LoginSecret, SecretValue, ValidationError,
};
use csv::{Reader, ReaderBuilder, StringRecord, Trim};
use keepass::db::EntryRef;
use std::mem;
use thiserror::Error;
use zeroize::Zeroizing;

pub(crate) struct BoundedCsv<'a> {
    text: &'a str,
}

#[derive(Debug, Error)]
#[error("CSV exceeds the import byte limit")]
pub(crate) struct CsvTooLarge;

impl<'a> TryFrom<&'a str> for BoundedCsv<'a> {
    type Error = CsvTooLarge;

    fn try_from(text: &'a str) -> Result<Self, CsvTooLarge> {
        Self::check_size(text.len())?;
        Ok(Self { text })
    }
}

impl<'a> BoundedCsv<'a> {
    pub(crate) const MAX_BYTES: usize = 64 * 1024 * 1024;

    pub(crate) fn check_size(size: usize) -> Result<(), CsvTooLarge> {
        match size {
            0..=Self::MAX_BYTES => Ok(()),
            _ => Err(CsvTooLarge),
        }
    }

    /// Reading headers and binding their columns is indivisible. The schema
    /// receives only this cursor's headers and cannot be replaced afterwards.
    pub(crate) fn bind<S: CsvSchema>(
        self,
        selection: S::Selection,
    ) -> Result<BoundCsv<'a, S>, S::Error> {
        let mut reader = ReaderBuilder::new()
            .flexible(true)
            .trim(Trim::Headers)
            .from_reader(self.text.as_bytes());
        let schema = S::admit(CsvAdmission {
            headers: reader.headers()?,
            selection,
        })?;
        Ok(BoundCsv { reader, schema })
    }
}

/// Headers and the format's own selection belong to a single source.
pub(crate) struct CsvAdmission<'a, S: CsvSchema> {
    pub(crate) headers: &'a StringRecord,
    pub(crate) selection: S::Selection,
}

/// Each format owns its schema, its admission errors and its row interpretation.
pub(crate) trait CsvSchema: Sized {
    type Error: From<csv::Error>;
    type Selection;
    fn admit(source: CsvAdmission<'_, Self>) -> Result<Self, Self::Error>;
    const ROWS: CsvRowPolicy<Self::Error>;

    fn convert(&self, record: &StringRecord) -> Result<CsvRow, Self::Error>;
}

pub(crate) enum CsvRowPolicy<E> {
    CountAll(E),
    LastPass,
}

struct PendingCsvRecord {
    source_count: SecretImportSourceRecordCount,
    record: Result<StringRecord, csv::Error>,
}
enum AdmittedCsvRecord {
    Data(StringRecord),
    Padding,
}

impl<E: From<csv::Error>> CsvRowPolicy<E> {
    fn admit(self, pending: PendingCsvRecord) -> Result<AdmittedCsvRecord, E> {
        let PendingCsvRecord {
            source_count,
            record,
        } = pending;
        match self {
            Self::CountAll(error) => {
                // Exhaustion wins even when the next record itself fails decoding.
                source_count.admit_next(error)?;
                return Ok(AdmittedCsvRecord::Data(record?));
            }
            Self::LastPass => (),
        }
        match record? {
            row if row.iter().all(|field| field.trim().is_empty()) => {
                Ok(AdmittedCsvRecord::Padding)
            }
            row => Ok(AdmittedCsvRecord::Data(row)),
        }
    }
}

pub(crate) struct BoundCsv<'a, S> {
    reader: Reader<&'a [u8]>,
    schema: S,
}

impl<S: CsvSchema> BoundCsv<'_, S> {
    pub(crate) fn collect(mut self) -> Result<CsvImportCollection, S::Error> {
        let mut items = Zeroizing::new(Vec::new());
        let mut source_count = SecretImportSourceRecordCount::default();
        let mut skipped_unsupported = SecretImportUnsupportedRecordCount::default();
        for record in self.reader.records() {
            let AdmittedCsvRecord::Data(record) = S::ROWS.admit(PendingCsvRecord {
                source_count,
                record,
            })?
            else {
                continue;
            };
            let row = self.schema.convert(&record)?;
            source_count = source_count.plus(1.into());
            skipped_unsupported = skipped_unsupported.plus(row.skipped);
            items.extend(row.items);
        }
        Ok(CsvImportCollection {
            items: mem::take(&mut *items),
            source_count,
            skipped_unsupported,
        })
    }
}

pub(crate) struct CsvImportCollection {
    pub(crate) items: Vec<SecretValue>,
    pub(crate) source_count: SecretImportSourceRecordCount,
    pub(crate) skipped_unsupported: SecretImportUnsupportedRecordCount,
}

/// A source row can yield both a login and a standalone authenticator.
/// An invalid authenticator can count as a skip alongside an accepted login.
pub(crate) struct CsvRow {
    pub(crate) items: Vec<SecretValue>,
    pub(crate) skipped: SecretImportUnsupportedRecordCount,
}

impl From<ImportItemDisposition> for CsvRow {
    fn from(disposition: ImportItemDisposition) -> Self {
        let mut items = Vec::new();
        let skipped = disposition.append(&mut items).into();
        Self { items, skipped }
    }
}

/// Only the browser dialect accepts "secret" as an alias for "password".
pub(crate) enum RequiredPasswordHeader<'a> {
    Standard(&'a CsvHeaders),
    Browser(&'a CsvHeaders),
}
impl RequiredPasswordHeader<'_> {
    pub(crate) fn find(self) -> CsvExportColumn {
        match self {
            Self::Standard(headers) => headers.find(&["password"]),
            Self::Browser(headers) => headers.find(&["password", "secret"]),
        }
    }
}

#[derive(Debug, Error)]
#[error("missing exported password column")]
pub(crate) struct MissingPasswordColumn;

#[derive(Clone, Copy)]
pub(crate) struct RequiredPasswordColumn(usize);
impl TryFrom<RequiredPasswordHeader<'_>> for RequiredPasswordColumn {
    type Error = MissingPasswordColumn;
    fn try_from(header: RequiredPasswordHeader<'_>) -> Result<Self, Self::Error> {
        header.find().required(MissingPasswordColumn).map(Self)
    }
}
impl RequiredPasswordColumn {
    pub(crate) fn read(self, record: &StringRecord) -> RequiredPassword<'_> {
        let Self(index) = self;
        match record.get(index) {
            None | Some("") => RequiredPassword::Missing,
            Some(text) => RequiredPassword::Present(NonemptyPassword(text)),
        }
    }
}

pub(crate) enum RequiredPassword<'a> {
    Missing,
    Present(NonemptyPassword<'a>),
}
pub(crate) struct NonemptyPassword<'a>(&'a str);
impl RequiredPassword<'_> {
    pub(crate) fn login(self, fields: LoginFields) -> ImportItemDisposition {
        match self {
            Self::Missing => ImportItemDisposition::Skipped(ImportSkipReason::PasswordlessLogin),
            Self::Present(password) => ImportItemDisposition::Imported(password.login(fields)),
        }
    }
}
impl NonemptyPassword<'_> {
    fn login(self, mut fields: LoginFields) -> SecretValue {
        let Self(text) = self;
        SecretValue::Login(LoginSecret {
            website_url: mem::take(&mut fields.website_url),
            username: mem::take(&mut fields.username),
            password: text.to_owned(),
            notes: mem::take(&mut fields.notes),
        })
    }
}

/// Keeper, `KeePass` and `LastPass` require the column but permit empty values.
#[derive(Clone, Copy)]
pub(crate) struct OptionalPasswordColumn(usize);
impl TryFrom<&CsvHeaders> for OptionalPasswordColumn {
    type Error = MissingPasswordColumn;
    fn try_from(headers: &CsvHeaders) -> Result<Self, Self::Error> {
        RequiredPasswordHeader::Standard(headers)
            .find()
            .required(MissingPasswordColumn)
            .map(Self)
    }
}
impl TryFrom<&StringRecord> for OptionalPasswordColumn {
    type Error = MissingPasswordColumn;
    fn try_from(lastpass: &StringRecord) -> Result<Self, Self::Error> {
        lastpass
            .iter()
            .position(|name| {
                matches!(
                    name.trim_start_matches('\u{feff}').trim().parse(),
                    Ok(LastPassColumn::Password)
                )
            })
            .map(Self)
            .ok_or(MissingPasswordColumn)
    }
}
impl OptionalPasswordColumn {
    pub(crate) fn read(self, record: &StringRecord) -> OptionalPassword<'_> {
        let Self(index) = self;
        OptionalPassword(record.get(index).unwrap_or_default())
    }
}
pub(crate) struct OptionalPassword<'a>(&'a str);
impl<'a> From<&'a EntryRef<'_>> for OptionalPassword<'a> {
    fn from(entry: &'a EntryRef<'_>) -> Self {
        Self(entry.get_password().unwrap_or_default())
    }
}
pub(crate) struct LoginIdentity<'a> {
    pub(crate) username: &'a str,
    pub(crate) website_url: &'a str,
}
pub(crate) enum OptionalLogin<'a> {
    Login(OptionalPassword<'a>),
    Note,
}
impl<'a> OptionalPassword<'a> {
    pub(crate) fn keeper(self, identity: &LoginIdentity<'_>) -> OptionalLogin<'a> {
        match (self.0.trim(), identity.username, identity.website_url) {
            ("", "", "") => OptionalLogin::Note,
            _ => OptionalLogin::Login(self),
        }
    }
    pub(crate) fn keepass(self, identity: &LoginIdentity<'_>) -> OptionalLogin<'a> {
        match (self.0, identity.username, identity.website_url) {
            ("", "", "") => OptionalLogin::Note,
            _ => OptionalLogin::Login(self),
        }
    }
    pub(crate) fn login(self, mut fields: LoginFields) -> SecretValue {
        let Self(text) = self;
        SecretValue::Login(LoginSecret {
            website_url: mem::take(&mut fields.website_url),
            username: mem::take(&mut fields.username),
            password: text.to_owned(),
            notes: mem::take(&mut fields.notes),
        })
    }
}

#[derive(zeroize::ZeroizeOnDrop)]
pub(crate) struct LoginFields {
    pub(crate) website_url: String,
    pub(crate) username: String,
    pub(crate) notes: String,
}

/// Apple and Dashlane allow an OTP even if the login lacks a password.
pub(crate) struct CsvCredential<'a> {
    pub(crate) fields: LoginFields,
    pub(crate) password: RequiredPassword<'a>,
}

pub(crate) enum ExportedOtp {
    Absent,
    Unsupported,
    Imported(AuthenticatorSecret),
}

impl TryFrom<Result<AuthenticatorSecret, ValidationError>> for ExportedOtp {
    type Error = AuthenticatorIssuerHostsError;
    fn try_from(otp: Result<AuthenticatorSecret, ValidationError>) -> Result<Self, Self::Error> {
        match otp {
            Ok(authenticator) => Ok(Self::Imported(authenticator)),
            Err(ValidationError::AuthenticatorIssuerCatalogInvalid) => {
                Err(AuthenticatorIssuerHostsError::InvalidBundledCatalog)
            }
            Err(_) => Ok(Self::Unsupported),
        }
    }
}
impl CsvCredential<'_> {
    pub(crate) fn with_otp(
        self,
        otp: ExportedOtp,
    ) -> Result<CsvRow, AuthenticatorIssuerHostsError> {
        let Self { fields, password } = self;
        // Complete all fallible catalog work before taking an owned copy of the password.
        let authenticator = match otp {
            ExportedOtp::Imported(mut authenticator) => {
                if let ("", [_, ..]) = (
                    authenticator.website_url.trim(),
                    fields.website_url.trim().as_bytes(),
                ) {
                    authenticator.website_url.clone_from(&fields.website_url);
                }
                ExportedOtp::Imported(authenticator.apply_inferred_website_url_if_empty()?)
            }
            ExportedOtp::Absent => ExportedOtp::Absent,
            ExportedOtp::Unsupported => ExportedOtp::Unsupported,
        };
        let mut row = CsvRow::from(password.login(fields));
        match authenticator {
            ExportedOtp::Absent => (),
            ExportedOtp::Unsupported => row.skipped = row.skipped.plus(1.into()),
            ExportedOtp::Imported(item) => row.items.push(SecretValue::Authenticator(item)),
        }
        Ok(row)
    }
}
