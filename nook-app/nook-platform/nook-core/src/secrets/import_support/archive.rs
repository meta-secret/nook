//! The archive owner enforces byte budgets before opening and while expanding entries.
use super::csv_reader::{BoundedCsv, CsvTooLarge};
use crate::secrets::proton_pass_import::{
    ArmoredProtonExport, PreparedExport, ProtonPassImportError,
};
use std::{
    borrow::Cow,
    cmp::Ordering,
    fmt,
    io::{self, Cursor, Read},
    num::TryFromIntError,
    str,
};
use thiserror::Error;
use zeroize::Zeroizing;
use zip::{ZipArchive, read::ZipFile, result::ZipError};

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("export exceeds the archive limit")]
    TooLarge,
    #[error("invalid export contents")]
    Invalid(#[from] ZipFailure),
}

/// ZIP diagnostics can contain arbitrary archive strings or nested I/O errors.
/// Only fixed diagnostics and the compression method ID retain the original error.
#[derive(Debug, Error)]
pub enum ZipFailure {
    #[error("invalid archive structure")]
    InvalidArchive,
    #[error("invalid archive structure")]
    Structure(#[source] ZipDiagnostic),
    #[error("unsupported compression")]
    Compression(#[source] ZipDiagnostic),
    #[error("archive member unavailable")]
    Member(#[source] ZipDiagnostic),
    #[error("invalid expanded archive size")]
    Size,
    #[error("archive read failed")]
    Read(#[from] ArchiveReadError),
    #[error("unrecognized ZIP failure")]
    Unrecognized,
}

#[derive(Debug, Error)]
#[error("ZIP operation failed")]
pub struct ZipDiagnostic(#[source] ZipError);

impl From<ZipError> for ZipFailure {
    fn from(error: ZipError) -> Self {
        match error {
            ZipError::Io(ref source) if source.get_ref().is_none() => {
                Self::Structure(ZipDiagnostic(error))
            }
            ZipError::Io(source) => Self::Read(source.into()),
            // Borrowed archive messages and unsupported-format reasons are
            // static library literals. Owned messages can embed file names.
            ZipError::InvalidArchive(Cow::Borrowed(_))
            | ZipError::UnsupportedArchive(_)
            | ZipError::DecompressedSizeUnknown => Self::Structure(ZipDiagnostic(error)),
            ZipError::InvalidArchive(_) => Self::InvalidArchive,
            ZipError::FileNotFound | ZipError::InvalidPassword => {
                Self::Member(ZipDiagnostic(error))
            }
            ZipError::CompressionMethodNotSupported(_) => Self::Compression(ZipDiagnostic(error)),
            ZipError::DecompressedSizeLimitExceeded { .. } => Self::Size,
            // The dependency declares a non-exhaustive error type.
            _ => Self::Unrecognized,
        }
    }
}

#[derive(Debug, Error)]
pub enum ArchiveReadError {
    #[error("archive read failed")]
    Read(#[source] InMemoryReadError),
    #[error("archive decoder failed: {kind:?}")]
    Compression {
        kind: io::ErrorKind,
        #[source]
        source: ZipDiagnostic,
    },
    #[error("archive decoder failed: {0:?}")]
    Decoder(io::ErrorKind),
}

#[derive(Debug, Error)]
#[error("in-memory archive read failed")]
pub struct InMemoryReadError(#[source] io::Error);

impl From<io::Error> for ArchiveReadError {
    fn from(error: io::Error) -> Self {
        // Lazy decompression wraps the ZIP error in io::Error, whose source()
        // skips the wrapped diagnostic. Only the method ID is safe to recover.
        let kind = error.kind();
        match error.downcast::<ZipError>() {
            Ok(source @ ZipError::CompressionMethodNotSupported(_)) => Self::Compression {
                kind,
                source: ZipDiagnostic(source),
            },
            Err(error) if error.get_ref().is_none() => Self::Read(InMemoryReadError(error)),
            Ok(_) | Err(_) => Self::Decoder(kind),
        }
    }
}

pub(crate) struct BoundedExport<'a>(&'a [u8]);
impl<'a> TryFrom<&'a [u8]> for BoundedExport<'a> {
    type Error = ArchiveError;
    fn try_from(bytes: &'a [u8]) -> Result<Self, Self::Error> {
        Self::check_size(bytes.len())?;
        Ok(Self(bytes))
    }
}
impl<'a> BoundedExport<'a> {
    pub(crate) const MAX_ARCHIVE_BYTES: usize = 128 * 1024 * 1024;
    pub(crate) fn check_size(bytes: usize) -> Result<(), ArchiveError> {
        match bytes {
            0..=Self::MAX_ARCHIVE_BYTES => Ok(()),
            _ => Err(ArchiveError::TooLarge),
        }
    }
    pub(crate) fn route(self) -> Result<ExportRoute<'a>, ArchiveError> {
        match self.0 {
            [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] | [b'P', b'K', 7, 8, ..] => {
                self.open().map(ExportRoute::Archive)
            }
            _ => Ok(ExportRoute::Standalone(self)),
        }
    }
    pub(in crate::secrets) fn prepare_proton(
        self,
        password: &str,
    ) -> Result<PreparedExport<'_>, ProtonPassImportError> {
        let Self(bytes) = self;
        // The armor path checks the password before decoding any untrusted text.
        match bytes.strip_prefix(PreparedExport::HEADER) {
            Some(_) => PreparedExport::try_from(ArmoredProtonExport {
                armor: bytes,
                password,
            }),
            None => PreparedExport::plain(str::from_utf8(bytes)?),
        }
    }

    pub(crate) fn open(self) -> Result<OpenedArchive<'a>, ArchiveError> {
        let Self(bytes) = self;
        let archive = ZipArchive::new(Cursor::new(bytes)).map_err(ZipFailure::from)?;
        Ok(OpenedArchive { archive })
    }
}

pub(crate) enum ExportRoute<'a> {
    Archive(OpenedArchive<'a>),
    Standalone(BoundedExport<'a>),
}
#[derive(Clone, Copy)]
pub(crate) struct ArchiveIndex(usize);

/// The named members of a 1Password 1PUX export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnePasswordEntry {
    Attributes,
    Data,
}

impl OnePasswordEntry {
    const ATTRIBUTES: &'static str = "export.attributes";
    const DATA: &'static str = "export.data";

    fn open<'archive, 'bytes>(
        self,
        source: &'archive mut OpenedArchive<'bytes>,
    ) -> Result<ZipFile<'archive, Cursor<&'bytes [u8]>>, EntryError> {
        let file = match self {
            Self::Attributes => source.archive.by_name(Self::ATTRIBUTES),
            Self::Data => source.archive.by_name(Self::DATA),
        };
        file.map_err(|error| match error {
            ZipError::FileNotFound => EntryError::Missing {
                entry: self,
                source: ZipDiagnostic(error),
            },
            other => EntryError::Invalid(other.into()),
        })
    }
}

impl fmt::Display for OnePasswordEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Attributes => formatter.write_str(Self::ATTRIBUTES),
            Self::Data => formatter.write_str(Self::DATA),
        }
    }
}

pub(crate) enum ArchiveEntry {
    Csv(ArchiveIndex),
    ProtonData(ArchiveIndex),
    OnePassword(OnePasswordEntry),
}

impl ArchiveEntry {
    pub(crate) const MAX_EXPORT_DATA_BYTES: u64 = 64 * 1024 * 1024;
    const MAX_ATTRIBUTES_BYTES: u64 = 64 * 1024;
}

enum EntryAddress {
    Index(ArchiveIndex),
    OnePassword(OnePasswordEntry),
}
struct EntrySpecification {
    address: EntryAddress,
    limit: u64,
}
impl From<ArchiveEntry> for EntrySpecification {
    fn from(entry: ArchiveEntry) -> Self {
        match entry {
            ArchiveEntry::Csv(index) => Self {
                address: EntryAddress::Index(index),
                limit: BoundedCsv::MAX_BYTES as u64,
            },
            ArchiveEntry::ProtonData(index) => Self {
                address: EntryAddress::Index(index),
                limit: ArchiveEntry::MAX_EXPORT_DATA_BYTES,
            },
            ArchiveEntry::OnePassword(entry) => Self {
                address: EntryAddress::OnePassword(entry),
                limit: match entry {
                    OnePasswordEntry::Attributes => ArchiveEntry::MAX_ATTRIBUTES_BYTES,
                    OnePasswordEntry::Data => ArchiveEntry::MAX_EXPORT_DATA_BYTES,
                },
            },
        }
    }
}

#[derive(Debug, Error)]
pub enum EntryError {
    #[error("invalid export contents")]
    Invalid(#[from] ZipFailure),
    #[error("archive member read failed")]
    Read(#[from] ArchiveReadError),
    #[error("missing archive member")]
    Missing {
        entry: OnePasswordEntry,
        #[source]
        source: ZipDiagnostic,
    },
    #[error("archive member size does not fit the import limit")]
    Size(#[from] TryFromIntError),
    #[error("export member exceeds its size limit")]
    TooLarge,
}

pub(crate) struct OpenedArchive<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
}
impl OpenedArchive<'_> {
    pub(crate) fn indices(&self) -> impl Iterator<Item = ArchiveIndex> + use<> {
        (0..self.archive.len()).map(ArchiveIndex)
    }
    pub(crate) fn name(&mut self, index: ArchiveIndex) -> Result<String, ArchiveError> {
        let ArchiveIndex(index) = index;
        let file = self.archive.by_index(index).map_err(ZipFailure::from)?;
        Ok(file.name().map(Cow::into_owned).map_err(ZipFailure::from)?)
    }
    /// A caller selects a member, never a byte budget or an unrestricted stream.
    pub(crate) fn read(&mut self, entry: ArchiveEntry) -> Result<Zeroizing<String>, EntryError> {
        let EntrySpecification { address, limit } = entry.into();
        let file = match address {
            EntryAddress::Index(ArchiveIndex(index)) => {
                self.archive.by_index(index).map_err(ZipFailure::from)?
            }
            EntryAddress::OnePassword(entry) => entry.open(self)?,
        };
        if let Ordering::Greater = file.size().cmp(&limit) {
            return Err(EntryError::TooLarge);
        }
        let mut text = Zeroizing::new(String::new());
        file.take(limit + 1)
            .read_to_string(&mut text)
            .map_err(ArchiveReadError::from)?;
        if let Ordering::Greater = u64::try_from(text.len())?.cmp(&limit) {
            return Err(EntryError::TooLarge);
        }
        Ok(text)
    }
}

pub(crate) enum CsvExport<'a> {
    Archive(OpenedArchive<'a>),
    Standalone(BoundedCsv<'a>),
}
#[derive(Debug, Error)]
pub enum CsvExportError {
    #[error("{0}")]
    Archive(#[from] ArchiveError),
    #[error("expected UTF-8 CSV or a ZIP archive")]
    InvalidText(#[from] str::Utf8Error),
    #[error("{0}")]
    CsvTooLarge(#[from] CsvTooLarge),
    #[error("{0}")]
    Entry(#[from] EntryError),
}
impl<'a> TryFrom<&'a [u8]> for CsvExport<'a> {
    type Error = CsvExportError;
    fn try_from(bytes: &'a [u8]) -> Result<Self, Self::Error> {
        match BoundedExport::try_from(bytes)?.route()? {
            ExportRoute::Archive(archive) => Ok(Self::Archive(archive)),
            ExportRoute::Standalone(BoundedExport(bytes)) => {
                let text = str::from_utf8(bytes)?;
                Ok(Self::Standalone(BoundedCsv::try_from(text)?))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ArchiveEntry, ArchiveIndex, ArchiveReadError, BoundedExport, EntryError, OpenedArchive,
        ZipFailure,
    };
    use anyhow::Context as _;
    use std::{
        borrow::Cow,
        error::Error,
        io::{self, Cursor, Write},
    };
    use zeroize::Zeroizing;
    use zip::{CompressionMethod, ZipWriter, result::ZipError, write::SimpleFileOptions};

    impl OpenedArchive<'_> {
        fn read_csv_member(mut self, index: ArchiveIndex) -> Result<Zeroizing<String>, EntryError> {
            self.read(ArchiveEntry::Csv(index))
        }
    }

    #[test]
    fn unsupported_compression_keeps_the_zip_cause_on_open_and_first_read() -> anyhow::Result<()> {
        // Method 10 (PKWARE Implode) is unsupported by the ZIP reader.
        const METHOD: u16 = 10;
        let direct = ZipFailure::from(ZipError::CompressionMethodNotSupported(METHOD));
        assert_eq!(direct.to_string(), "unsupported compression");

        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        writer.start_file("private-marker.csv", options)?;
        writer.write_all(b"synthetic")?;
        let mut bytes = writer.finish()?.into_inner();
        // Change the method in both headers so the reader reaches lazy decoding.
        let directory = bytes
            .windows(4)
            .position(|signature| signature == b"PK\x01\x02")
            .context("missing central directory")?;
        for offset in [8, directory + 10] {
            bytes
                .get_mut(offset..offset + 2)
                .context("missing compression method")?
                .copy_from_slice(&METHOD.to_le_bytes());
        }
        let archive = BoundedExport::try_from(bytes.as_slice())?.open()?;
        let index = archive.indices().next().context("missing CSV member")?;
        let Err(error) = archive.read_csv_member(index) else {
            anyhow::bail!("unsupported compression was accepted");
        };
        assert!(matches!(error, EntryError::Read(_)));
        assert_eq!(error.to_string(), "archive member read failed");
        assert!(!format!("{error:?}").contains("private-marker"));
        let decoder = error.source().context("missing archive read failure")?;
        assert_eq!(decoder.to_string(), "archive decoder failed: Unsupported");
        for failure in [&direct as &dyn Error, decoder] {
            assert!(matches!(
                failure
                    .source()
                    .and_then(Error::source)
                    .and_then(<dyn Error>::downcast_ref::<ZipError>),
                Some(ZipError::CompressionMethodNotSupported(METHOD))
            ));
        }
        Ok(())
    }

    #[test]
    fn custom_reader_errors_and_archive_names_stay_redacted() {
        for error in [
            io::Error::other("private-marker"),
            io::Error::from(ZipError::InvalidArchive(Cow::Owned(
                "private-marker.csv".to_owned(),
            ))),
        ] {
            let rejection = ArchiveReadError::from(error);
            assert!(rejection.source().is_none());
            assert!(!format!("{rejection:?} {rejection}").contains("private-marker"));
        }
    }
}
