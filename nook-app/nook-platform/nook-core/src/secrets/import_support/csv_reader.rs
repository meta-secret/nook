//! A size-checked source binds the header layout to exactly one CSV cursor.
use super::{
    ImportItemDisposition, SecretImportSourceRecordCount, SecretImportUnsupportedRecordCount,
};
use crate::{
    AuthenticatorIssuerHostsError, AuthenticatorSecret, LoginSecret, SecretValue, ValidationError,
};
use csv::{Reader, ReaderBuilder, StringRecord, Trim};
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
        let schema = S::admit(reader.headers()?, selection)?;
        Ok(BoundCsv { reader, schema })
    }
}

/// Each format owns its schema, its admission errors and its row interpretation.
pub(crate) trait CsvSchema: Sized {
    type Error: From<csv::Error>;
    type Selection;
    fn admit(headers: &StringRecord, selection: Self::Selection) -> Result<Self, Self::Error>;
    const ROWS: CsvRowPolicy<Self::Error>;

    fn convert(&self, record: &StringRecord) -> Result<CsvRow, Self::Error>;
}

pub(crate) enum CsvRowPolicy<E> {
    CountAll(E),
    LastPass,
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
            // Exhaustion wins even when the next record itself fails decoding.
            let record = match S::ROWS {
                CsvRowPolicy::CountAll(error) => {
                    source_count.admit_next(error)?;
                    record?
                }
                CsvRowPolicy::LastPass => match record? {
                    row if row.iter().all(|field| field.trim().is_empty()) => continue,
                    row => row,
                },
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

/// Never pass a password through a display field's whitespace normalization.
#[derive(Clone, Copy, derive_more::From)]
pub(crate) struct PasswordColumn(usize);

impl PasswordColumn {
    pub(crate) fn read(self, record: &StringRecord) -> ExportPassword<'_> {
        let Self(index) = self;
        ExportPassword::from(record.get(index).unwrap_or_default())
    }
}

#[derive(derive_more::From)]
pub(crate) struct ExportPassword<'a>(&'a str);

pub(crate) struct LoginFields {
    pub(crate) website_url: String,
    pub(crate) username: String,
    pub(crate) notes: String,
}

impl ExportPassword<'_> {
    pub(crate) fn is_empty(&self) -> bool {
        matches!(self, Self(""))
    }

    /// Keeper uses trimmed *presence* to distinguish notes from logins.
    pub(crate) fn is_blank(&self) -> bool {
        let Self(text) = self;
        text.trim().is_empty()
    }

    pub(crate) fn login(self, fields: LoginFields) -> SecretValue {
        let Self(text) = self;
        SecretValue::Login(LoginSecret {
            website_url: fields.website_url,
            username: fields.username,
            password: text.to_owned(),
            notes: fields.notes,
        })
    }
}

/// Apple and Dashlane allow an OTP even if the login lacks a password.
pub(crate) struct CsvCredential<'a> {
    pub(crate) fields: LoginFields,
    pub(crate) password: ExportPassword<'a>,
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
        let mut items = Vec::new();
        let mut skipped = SecretImportUnsupportedRecordCount::default();
        // Resolve all fallible catalog work before making an owned copy of the password.
        let authenticator = match otp {
            ExportedOtp::Absent => None,
            ExportedOtp::Unsupported => {
                skipped = skipped.plus(1.into());
                None
            }
            ExportedOtp::Imported(mut authenticator) => {
                if authenticator.website_url.trim().is_empty()
                    && !fields.website_url.trim().is_empty()
                {
                    fields
                        .website_url
                        .clone_into(&mut authenticator.website_url);
                }
                Some(authenticator.apply_inferred_website_url_if_empty()?)
            }
        };
        if password.is_empty() {
            skipped = skipped.plus(1.into());
        } else {
            items.push(password.login(fields));
        }
        if let Some(authenticator) = authenticator {
            items.push(SecretValue::Authenticator(authenticator));
        }
        Ok(CsvRow { items, skipped })
    }
}
