//! The serialized refusal stays independent of Rust's chain of safe import causes.
use super::PasswordManagerImportError;
use crate::secrets::import_support::csv_reader::CsvTooLarge;
use crate::{KeePassXcImportError, KeeperImportError};
use keepass::error::{
    DatabaseFormatError, DatabaseKeyError, DatabaseOpenError, Kdbx4InnerHeaderError as InnerHeader,
    Kdbx4OpenError, Kdbx4OuterHeaderError as OuterHeader,
};
use quick_xml::{Error as XmlError, errors::IllFormedError};
use std::{array::TryFromSliceError, fmt, io::ErrorKind, str::Utf8Error};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PasswordManagerImportFailure {
    PasswordRequired,
    TooLarge,
    CostTooHigh,
    Unsupported,
    Invalid,
    InvalidBrowserLength,
    CsvTooLarge(#[from] CsvTooLarge),
    CsvText(#[from] Utf8Error),
    Keeper(#[from] KeeperImportError),
    KeePassXc(#[from] KeePassXcImportError),
    HeaderWidth(#[from] TryFromSliceError),
    UnlockFailed(#[source] DatabaseRejection),
    Xml(#[source] XmlRejection),
}

impl fmt::Display for PasswordManagerImportFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        PasswordManagerImportError::from(self).fmt(formatter)
    }
}

impl From<&PasswordManagerImportFailure> for PasswordManagerImportError {
    fn from(error: &PasswordManagerImportFailure) -> Self {
        use PasswordManagerImportFailure as Failure;
        match error {
            Failure::PasswordRequired => Self::PasswordRequired,
            Failure::TooLarge => Self::TooLarge,
            Failure::CostTooHigh => Self::CostTooHigh,
            Failure::Unsupported => Self::Unsupported,
            Failure::UnlockFailed(_) => Self::UnlockFailed,
            Failure::InvalidBrowserLength
            | Failure::CsvTooLarge(_)
            | Failure::Keeper(
                KeeperImportError::CsvTooLarge(_) | KeeperImportError::TooManyRecords,
            )
            | Failure::KeePassXc(
                KeePassXcImportError::CsvTooLarge(_) | KeePassXcImportError::TooManyRecords,
            ) => Self::CsvTooLarge,
            Failure::Invalid
            | Failure::CsvText(_)
            | Failure::HeaderWidth(_)
            | Failure::Xml(_)
            | Failure::Keeper(
                KeeperImportError::MissingColumn(_) | KeeperImportError::InvalidCsv(_),
            )
            | Failure::KeePassXc(
                KeePassXcImportError::MissingColumn(_)
                | KeePassXcImportError::InvalidCsv(_)
                | KeePassXcImportError::InvalidIssuerCatalog(_),
            ) => Self::Invalid,
        }
    }
}

/// The reader can attach file names, XML contents or invalid key bytes.
/// Only fixed, input-independent diagnostics may keep the reader's error.
#[derive(Debug, Error)]
pub enum DatabaseRejection {
    #[error("database authentication or integrity check failed")]
    Integrity(#[source] DatabaseDiagnostic),
    #[error("database read failed")]
    Reader(#[source] DatabaseDiagnostic),
    #[error("database read failed: {0:?}")]
    Read(ErrorKind),
    #[error("invalid database version")]
    Version,
    #[error("invalid database key")]
    Key,
    #[error("invalid database header")]
    Header,
    #[error("invalid database XML")]
    Xml,
    #[error("invalid database format")]
    Format,
}

#[derive(Debug, Error)]
#[error("database integrity check failed")]
pub struct DatabaseDiagnostic(#[source] DatabaseOpenError);

impl From<DatabaseOpenError> for PasswordManagerImportFailure {
    fn from(error: DatabaseOpenError) -> Self {
        use DatabaseOpenError as Open;
        use DatabaseRejection as Rejected;
        let reason = match error {
            Open::UnexpectedEof
            | Open::UnsupportedVersion
            | Open::Key(DatabaseKeyError::IncorrectKey | DatabaseKeyError::EmptyKey)
            | Open::Cryptography(_)
            | Open::Format(DatabaseFormatError::Kdbx4(
                Kdbx4OpenError::HeaderHashMismatch | Kdbx4OpenError::BlockStream(_),
            )) => Rejected::Integrity(DatabaseDiagnostic(error)),
            Open::Io(ref io) if io.get_ref().is_none() => {
                Rejected::Reader(DatabaseDiagnostic(error))
            }
            Open::Io(io) => Rejected::Read(io.kind()),
            Open::VersionParse(_) => Rejected::Version,
            Open::Key(_) => Rejected::Key,
            Open::Format(DatabaseFormatError::Kdbx4(Kdbx4OpenError::Xml(_))) => Rejected::Xml,
            // The parser uses fixed field labels for missing entries. Invalid
            // entries and cipher configuration errors can contain imported bytes.
            Open::Format(DatabaseFormatError::Kdbx4(
                Kdbx4OpenError::InnerHeader(
                    InnerHeader::UnexpectedEof
                    | InnerHeader::Incomplete("Inner random stream" | "Inner random stream key"),
                )
                | Kdbx4OpenError::OuterHeader(
                    OuterHeader::UnexpectedEof
                    | OuterHeader::Incomplete(
                        "Outer Cipher ID"
                        | "Compression ID"
                        | "Master seed"
                        | "Outer IV"
                        | "Key Derivation Function Parameters"
                        | "Key Derivation Function Seed",
                    ),
                ),
            )) => Rejected::Reader(DatabaseDiagnostic(error)),
            Open::Format(DatabaseFormatError::Kdbx4(
                Kdbx4OpenError::InnerHeader(_) | Kdbx4OpenError::OuterHeader(_),
            )) => Rejected::Header,
            // DatabaseOpenError is non-exhaustive. Unknown variants are not safe to retain.
            _ => Rejected::Format,
        };
        Self::UnlockFailed(reason)
    }
}

#[derive(Debug, Error)]
pub enum XmlRejection {
    #[error("invalid XML document")]
    Reader(#[source] XmlDiagnostic),
    #[error("invalid XML structure")]
    Structure,
    #[error("invalid XML escape")]
    Escape,
    #[error("invalid XML namespace")]
    Namespace,
    #[error("XML read failed: {0:?}")]
    Read(ErrorKind),
}

#[derive(Debug, Error)]
#[error("invalid XML document")]
pub struct XmlDiagnostic(#[source] XmlError);

impl From<XmlError> for PasswordManagerImportFailure {
    fn from(error: XmlError) -> Self {
        // In particular, mismatched element names can contain private export data.
        Self::Xml(match error {
            XmlError::Syntax(_)
            | XmlError::InvalidAttr(_)
            | XmlError::Encoding(_)
            | XmlError::IllFormed(
                IllFormedError::MissingDeclVersion(None)
                | IllFormedError::UnknownVersion
                | IllFormedError::MissingDoctypeName
                | IllFormedError::DoubleHyphenInComment
                | IllFormedError::UnclosedReference,
            ) => XmlRejection::Reader(XmlDiagnostic(error)),
            XmlError::Io(ref io) if io.get_ref().is_none() => {
                XmlRejection::Reader(XmlDiagnostic(error))
            }
            XmlError::Io(source) => XmlRejection::Read(source.kind()),
            XmlError::IllFormed(_) => XmlRejection::Structure,
            XmlError::Escape(_) => XmlRejection::Escape,
            XmlError::Namespace(_) => XmlRejection::Namespace,
        })
    }
}
