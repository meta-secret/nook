#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Stable Safari CSV candidate ordering and bounded reads.
use super::super::import_support::archive::{
    ArchiveEntry, ArchiveIndex, EntryError, OpenedArchive,
};
use super::{
    ApplePasswordsArchiveError, ApplePasswordsCsvInput, ApplePasswordsImportError,
    ApplePasswordsImportPlan,
};
use std::cmp::Ordering;
use zeroize::Zeroizing;
#[derive(derive_more::From)]
pub(super) struct SafariArchive<'a> {
    archive: OpenedArchive<'a>,
}
impl<'a> SafariArchive<'a> {
    fn candidates(mut self) -> Result<SelectedSafariCandidates<'a>, ApplePasswordsImportError> {
        let mut candidates = Vec::new();
        for index in self.archive.indices() {
            let name = self.archive.name(index)?;
            let entry = SafariEntryName { name: &name };
            if entry.is_csv() {
                candidates.push(SafariCsvCandidate {
                    priority: SafariCsvPriority::from(&entry),
                    name,
                    index,
                });
            }
        }
        candidates.sort_by(SafariCsvCandidate::compare);
        Ok(SelectedSafariCandidates {
            archive: self,
            candidates,
        })
    }
    pub(super) fn plan(self) -> Result<ApplePasswordsImportPlan, ApplePasswordsImportError> {
        let SelectedSafariCandidates {
            mut archive,
            candidates,
        } = self.candidates()?;
        let mut failure = ApplePasswordsImportError::MissingPasswordsFile;
        for candidate in candidates {
            let read = archive.read(&candidate)?;
            archive = read.archive;
            let csv = read.csv;
            match ApplePasswordsCsvInput::from(csv.as_str()).plan() {
                Ok(plan) => return Ok(plan),
                Err(ApplePasswordsImportError::MissingColumn(column)) => {
                    failure = ApplePasswordsImportError::MissingColumn(column);
                }
                Err(error) => return Err(error),
            }
        }
        Err(failure)
    }
    fn read(
        mut self,
        candidate: &SafariCsvCandidate,
    ) -> Result<ReadSafariCandidate<'a>, ApplePasswordsImportError> {
        let csv = self.archive.read(ArchiveEntry::Csv(candidate.index))?;
        Ok(ReadSafariCandidate { archive: self, csv })
    }
}

impl From<EntryError> for ApplePasswordsImportError {
    fn from(error: EntryError) -> Self {
        match error {
            EntryError::TooLarge => Self::CsvTooLarge,
            EntryError::Invalid | EntryError::Missing(_) => {
                ApplePasswordsArchiveError::InvalidContents.into()
            }
        }
    }
}

struct SelectedSafariCandidates<'a> {
    archive: SafariArchive<'a>,
    candidates: Vec<SafariCsvCandidate>,
}
struct ReadSafariCandidate<'a> {
    archive: SafariArchive<'a>,
    csv: Zeroizing<String>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SafariCsvPriority {
    Passwords,
    Other,
}
struct SafariCsvCandidate {
    priority: SafariCsvPriority,
    name: String,
    index: ArchiveIndex,
}
impl SafariCsvCandidate {
    fn compare(&self, other: &Self) -> Ordering {
        self.priority.cmp(&other.priority).then_with(|| {
            self.name
                .to_ascii_lowercase()
                .cmp(&other.name.to_ascii_lowercase())
        })
    }
}
struct SafariEntryName<'a> {
    name: &'a str,
}
impl SafariEntryName<'_> {
    fn basename(&self) -> &str {
        self.name.rsplit(['/', '\\']).next().unwrap_or(self.name)
    }
    fn is_csv(&self) -> bool {
        !self.name.ends_with(['/', '\\'])
            && self
                .basename()
                .rsplit_once('.')
                .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("csv"))
    }
}
impl From<&SafariEntryName<'_>> for SafariCsvPriority {
    fn from(entry: &SafariEntryName<'_>) -> Self {
        if entry.basename().eq_ignore_ascii_case("passwords.csv") {
            SafariCsvPriority::Passwords
        } else {
            SafariCsvPriority::Other
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::SafariZipFixture;
    use super::super::{
        ApplePasswordsArchiveError, ApplePasswordsColumn, ApplePasswordsExportInput,
        ApplePasswordsImportError,
    };
    use super::{SafariArchive, SafariCsvPriority, SafariEntryName};
    use crate::SecretValue;
    use crate::secrets::import_support::archive::{ArchiveError, BoundedExport, EntryError};

    #[test]
    fn archive_and_csv_size_failures_stay_distinct() {
        assert!(matches!(
            ApplePasswordsImportError::from(ArchiveError::TooLarge),
            ApplePasswordsImportError::ExportTooLarge
        ));
        assert!(matches!(
            ApplePasswordsImportError::from(EntryError::TooLarge),
            ApplePasswordsImportError::CsvTooLarge
        ));
    }

    #[test]
    fn candidates_keep_password_priority_and_stable_lowercase_name_ties() -> anyhow::Result<()> {
        let bytes = SafariZipFixture {
            entries: &[
                ("z.csv", b""),
                ("a.CSV", b""),
                ("A.csv", b""),
                ("nested/Passwords.CSV", b""),
                ("other.txt", b""),
            ],
        }
        .build()?;
        let archive = SafariArchive::from(BoundedExport::try_from(bytes.as_slice())?.open()?);
        let names = archive
            .candidates()?
            .candidates
            .into_iter()
            .map(|candidate| candidate.name)
            .collect::<Vec<_>>();
        assert_eq!(names, ["nested/Passwords.CSV", "a.CSV", "A.csv", "z.csv"]);
        Ok(())
    }

    #[test]
    fn names_keep_both_separators_and_directory_exclusion() {
        for name in ["nested/Passwords.csv", "nested\\PASSWORDS.CSV"] {
            let entry = SafariEntryName { name };
            assert!(entry.is_csv());
            assert!(matches!(
                SafariCsvPriority::from(&entry),
                SafariCsvPriority::Passwords
            ));
        }
        for name in ["Passwords.csv/", "Passwords.csv\\", "Passwords.csv.txt"] {
            assert!(!(SafariEntryName { name }).is_csv());
        }
    }

    #[test]
    fn first_successful_empty_csv_stops_candidate_search() -> anyhow::Result<()> {
        let empty = b"Title,URL,Username,Password\n";
        let valid = b"Title,URL,Username,Password\nExample,,alice,secret\n";
        let bytes = SafariZipFixture {
            entries: &[("Passwords.csv", empty), ("other.csv", valid)],
        }
        .build()?;
        let plan = ApplePasswordsExportInput::from(bytes.as_slice()).plan()?;
        assert!(plan.items.is_empty());
        assert_eq!(plan.source_count, 0.into());
        Ok(())
    }

    #[test]
    fn missing_columns_continue_but_utf8_failure_stops_search() -> anyhow::Result<()> {
        let valid = b"Title,URL,Username,Password\nExample,,alice,secret\n";
        let bytes = SafariZipFixture {
            entries: &[("Passwords.csv", b"Other\n"), ("other.csv", valid)],
        }
        .build()?;
        let plan = ApplePasswordsExportInput::from(bytes.as_slice()).plan()?;
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected later candidate login")
        };
        assert_eq!(login.username, "alice");
        let bytes = SafariZipFixture {
            entries: &[("Passwords.csv", &[0xff]), ("other.csv", valid)],
        }
        .build()?;
        assert!(matches!(
            ApplePasswordsExportInput::from(bytes.as_slice()).plan(),
            Err(ApplePasswordsImportError::InvalidArchive(
                ApplePasswordsArchiveError::InvalidContents
            ))
        ));
        Ok(())
    }

    #[test]
    fn final_missing_column_comes_from_last_sorted_candidate() -> anyhow::Result<()> {
        let bytes = SafariZipFixture {
            entries: &[("z.csv", b"Title,URL,Username\n"), ("a.csv", b"Title\n")],
        }
        .build()?;
        assert!(matches!(
            ApplePasswordsExportInput::from(bytes.as_slice()).plan(),
            Err(ApplePasswordsImportError::MissingColumn(
                ApplePasswordsColumn::Password
            ))
        ));
        Ok(())
    }
}
