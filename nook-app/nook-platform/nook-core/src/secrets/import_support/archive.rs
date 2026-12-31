//! Size admission precedes ZIP parsing. Only an opened archive can yield entries.
use super::csv_reader::BoundedCsv;
use std::{io::Cursor, ops::Range, str};
use thiserror::Error;
use zip::{ZipArchive, read::ZipFile, result::ZipResult};

pub(crate) const MAX_ARCHIVE_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, Error)]
pub(crate) enum ArchiveError {
    #[error("export exceeds the archive limit")]
    TooLarge,
    #[error("invalid export contents")]
    Invalid,
}

pub(crate) enum ExportKind {
    Archive,
    Standalone,
}
impl From<&[u8]> for ExportKind {
    fn from(bytes: &[u8]) -> Self {
        match bytes {
            [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] | [b'P', b'K', 7, 8, ..] => {
                Self::Archive
            }
            _ => Self::Standalone,
        }
    }
}

pub(crate) struct OpenedArchive<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
}
impl<'a> TryFrom<&'a [u8]> for OpenedArchive<'a> {
    type Error = ArchiveError;
    fn try_from(bytes: &'a [u8]) -> Result<Self, Self::Error> {
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(ArchiveError::TooLarge);
        }
        let archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| ArchiveError::Invalid)?;
        Ok(Self { archive })
    }
}
impl<'a> OpenedArchive<'a> {
    pub(crate) fn indices(&self) -> Range<usize> {
        0..self.archive.len()
    }
    pub(crate) fn by_index(&mut self, index: usize) -> ZipResult<ZipFile<'_, Cursor<&'a [u8]>>> {
        self.archive.by_index(index)
    }
    pub(crate) fn by_name(&mut self, name: &str) -> ZipResult<ZipFile<'_, Cursor<&'a [u8]>>> {
        self.archive.by_name(name)
    }
}

pub(crate) enum CsvExport<'a> {
    Archive(OpenedArchive<'a>),
    Standalone(BoundedCsv<'a>),
}
pub(crate) enum CsvExportError {
    Archive(ArchiveError),
    InvalidText,
    CsvTooLarge,
}
impl<'a> TryFrom<&'a [u8]> for CsvExport<'a> {
    type Error = CsvExportError;
    fn try_from(bytes: &'a [u8]) -> Result<Self, Self::Error> {
        match ExportKind::from(bytes) {
            ExportKind::Archive => OpenedArchive::try_from(bytes)
                .map(Self::Archive)
                .map_err(CsvExportError::Archive),
            ExportKind::Standalone => {
                if bytes.len() > MAX_ARCHIVE_BYTES {
                    return Err(CsvExportError::Archive(ArchiveError::TooLarge));
                }
                let text = str::from_utf8(bytes).map_err(|_| CsvExportError::InvalidText)?;
                BoundedCsv::try_from(text)
                    .map(Self::Standalone)
                    .map_err(|_| CsvExportError::CsvTooLarge)
            }
        }
    }
}
