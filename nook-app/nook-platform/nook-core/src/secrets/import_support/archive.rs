//! The archive owner enforces byte budgets before opening and while expanding entries.
use super::csv_reader::BoundedCsv;
use std::{
    borrow::Cow,
    cmp::Ordering,
    io::{Cursor, Read},
    str,
};
use thiserror::Error;
use zeroize::Zeroizing;
use zip::{ZipArchive, result::ZipError};

pub(crate) const MAX_ARCHIVE_BYTES: usize = 128 * 1024 * 1024;
pub(crate) const MAX_EXPORT_DATA_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Error)]
pub(crate) enum ArchiveError {
    #[error("export exceeds the archive limit")]
    TooLarge,
    #[error("invalid export contents")]
    Invalid,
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
    pub(crate) fn check_size(bytes: usize) -> Result<(), ArchiveError> {
        match bytes {
            0..=MAX_ARCHIVE_BYTES => Ok(()),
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
    pub(crate) fn open(self) -> Result<OpenedArchive<'a>, ArchiveError> {
        let Self(bytes) = self;
        let archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| ArchiveError::Invalid)?;
        Ok(OpenedArchive { archive })
    }
}

pub(crate) enum ExportRoute<'a> {
    Archive(OpenedArchive<'a>),
    Standalone(BoundedExport<'a>),
}
#[derive(Clone, Copy)]
pub(crate) struct ArchiveIndex(usize);

#[derive(Clone, Copy)]
pub(crate) enum OnePasswordEntry {
    Attributes,
    Data,
}

pub(crate) enum ArchiveEntry {
    Csv(ArchiveIndex),
    ProtonData(ArchiveIndex),
    OnePassword(OnePasswordEntry),
}

#[derive(Debug, Error)]
pub(crate) enum EntryError {
    #[error("invalid export contents")]
    Invalid,
    #[error("missing archive member")]
    Missing(&'static str),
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
        let file = self
            .archive
            .by_index(index)
            .map_err(|_| ArchiveError::Invalid)?;
        file.name()
            .map(Cow::into_owned)
            .map_err(|_| ArchiveError::Invalid)
    }
    /// A caller selects a member, never a byte budget or an unrestricted stream.
    pub(crate) fn read(&mut self, entry: ArchiveEntry) -> Result<Zeroizing<String>, EntryError> {
        let (file, limit) = match entry {
            ArchiveEntry::Csv(ArchiveIndex(index)) => (
                self.archive
                    .by_index(index)
                    .map_err(|_| EntryError::Invalid)?,
                BoundedCsv::MAX_BYTES as u64,
            ),
            ArchiveEntry::ProtonData(ArchiveIndex(index)) => (
                self.archive
                    .by_index(index)
                    .map_err(|_| EntryError::Invalid)?,
                MAX_EXPORT_DATA_BYTES,
            ),
            ArchiveEntry::OnePassword(member) => {
                let (name, limit) = match member {
                    OnePasswordEntry::Attributes => ("export.attributes", 64 * 1024),
                    OnePasswordEntry::Data => ("export.data", MAX_EXPORT_DATA_BYTES),
                };
                let file = self.archive.by_name(name).map_err(|error| match error {
                    ZipError::FileNotFound => EntryError::Missing(name),
                    _ => EntryError::Invalid,
                })?;
                (file, limit)
            }
        };
        if let Ordering::Greater = file.size().cmp(&limit) {
            return Err(EntryError::TooLarge);
        }
        let mut text = Zeroizing::new(String::new());
        file.take(limit + 1)
            .read_to_string(&mut text)
            .map_err(|_| EntryError::Invalid)?;
        if let Ordering::Greater = u64::try_from(text.len()).unwrap_or(u64::MAX).cmp(&limit) {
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
pub(crate) enum CsvExportError {
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error("expected UTF-8 CSV or a ZIP archive")]
    InvalidText,
    #[error("CSV exceeds the import byte limit")]
    CsvTooLarge,
}
impl<'a> TryFrom<&'a [u8]> for CsvExport<'a> {
    type Error = CsvExportError;
    fn try_from(bytes: &'a [u8]) -> Result<Self, Self::Error> {
        match BoundedExport::try_from(bytes)?.route()? {
            ExportRoute::Archive(archive) => Ok(Self::Archive(archive)),
            ExportRoute::Standalone(BoundedExport(bytes)) => {
                let text = str::from_utf8(bytes).map_err(|_| CsvExportError::InvalidText)?;
                BoundedCsv::try_from(text)
                    .map(Self::Standalone)
                    .map_err(|_| CsvExportError::CsvTooLarge)
            }
        }
    }
}
