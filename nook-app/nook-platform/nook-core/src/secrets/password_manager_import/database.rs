//! Authenticated database projection. Only current entries outside the recycle bin are imported.
use super::{
    AdmittedDatabase, ErrorKind, PasswordManagerImportPlan, admission::AuthenticatedDatabase,
};
use crate::secrets::keepassxc_import::KeePassFields;
use keepass::db::{EntryRef, GroupId, GroupRef, fields};
use quick_xml::{Reader, events::Event};
use std::{cmp::Ordering, mem};
use zeroize::Zeroizing;

#[derive(Default)]
struct XmlBudget {
    depth: u32,
    entries: u32,
}
impl XmlBudget {
    fn enter(&mut self, element: &str) -> Result<(), ErrorKind> {
        self.depth += 1;
        match element {
            "Binaries" => return Err(ErrorKind::Unsupported),
            "Entry" => self.entries += 1,
            _ => (),
        }
        match self {
            Self {
                depth: 0..=64,
                entries: 0..=100_000,
            } => Ok(()),
            _ => Err(ErrorKind::TooLarge),
        }
    }
}

impl AdmittedDatabase<'_> {
    const MAX_PROJECTED_BYTES: usize = 16 * 1024 * 1024;
    pub(super) fn check_xml(xml: &[u8]) -> Result<(), ErrorKind> {
        if let Ordering::Greater = xml.len().cmp(&Self::MAX_PROJECTED_BYTES) {
            return Err(ErrorKind::TooLarge);
        }
        let mut reader = Reader::from_reader(xml);
        let mut budget = XmlBudget::default();
        loop {
            match reader.read_event()? {
                Event::Start(element) => budget.enter(element.local_name().as_ref())?,
                Event::End(_) => {
                    budget.depth = budget.depth.checked_sub(1).ok_or(ErrorKind::Invalid)?;
                }
                Event::DocType(_) => return Err(ErrorKind::Unsupported),
                Event::Eof => break,
                _ => (),
            }
        }
        match budget.depth {
            0 => Ok(()),
            _ => Err(ErrorKind::Invalid),
        }
    }
}

pub(super) struct GroupVisit<'a> {
    pub(super) group: GroupRef<'a>,
    pub(super) recycle: Option<GroupId>,
    pub(super) depth: u32,
}
struct EntryVisit<'a> {
    entry: EntryRef<'a>,
    group: &'a str,
}

#[derive(Default)]
struct Entries {
    items: Zeroizing<Vec<crate::SecretValue>>,
    source: usize,
    group_bytes: usize,
    skipped: crate::SecretImportUnsupportedRecordCount,
}

impl TryFrom<AuthenticatedDatabase> for PasswordManagerImportPlan {
    type Error = ErrorKind;
    fn try_from(database: AuthenticatedDatabase) -> Result<Self, Self::Error> {
        let mut entries = Entries::default();
        entries.visit(database.start_projection())?;
        Ok(Self {
            items: mem::take(&mut *entries.items),
            source_count: entries.source.into(),
            skipped_unsupported: entries.skipped,
        })
    }
}

impl Entries {
    fn visit(&mut self, visit: GroupVisit<'_>) -> Result<(), ErrorKind> {
        let GroupVisit {
            group,
            recycle,
            depth,
        } = visit;
        if let Some(id) = recycle
            && id == group.id()
        {
            return Ok(());
        }
        if let 65.. = depth {
            return Err(ErrorKind::TooLarge);
        }
        for entry in group.entries() {
            self.add(EntryVisit {
                entry,
                group: &group.name,
            })?;
        }
        for child in group.groups() {
            self.visit(GroupVisit {
                group: child,
                recycle,
                depth: depth + 1,
            })?;
        }
        Ok(())
    }
    fn add(&mut self, visit: EntryVisit<'_>) -> Result<(), ErrorKind> {
        let EntryVisit { entry, group } = visit;
        // Each group name occurs once in the XML but once per child in notes.
        // Charge repeated bytes before allocating any of the entry's strings.
        self.group_bytes = self.group_bytes.saturating_add(group.len());
        if let Ordering::Greater = self.group_bytes.cmp(&AdmittedDatabase::MAX_PROJECTED_BYTES) {
            return Err(ErrorKind::TooLarge);
        }
        self.source += 1;
        if let 100_001.. = self.source {
            return Err(ErrorKind::TooLarge);
        }
        let custom = entry
            .fields
            .keys()
            .filter(|name| {
                !fields::KNOWN_FIELDS.contains(&name.as_str()) && name.as_str() != fields::OTP
            })
            .count();
        let attachments = entry.attachments().count();
        let history = entry
            .history
            .as_ref()
            .map_or(0, |history| history.get_entries().len());
        let record = KeePassFields {
            group,
            title: entry.get_title().unwrap_or_default(),
            username: entry.get_username().unwrap_or_default(),
            password: (&entry).into(),
            url: entry.get_url().unwrap_or_default(),
            notes: entry.get(fields::NOTES).unwrap_or_default(),
            totp: entry.get(fields::OTP).unwrap_or_default(),
        };
        let row = record.convert()?;
        self.skipped = self
            .skipped
            .plus(row.skipped)
            .plus((custom + attachments + history).into());
        self.items.extend(row.items);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PasswordManagerImportError;
    use keepass::Database;
    use keepass::error::{
        DatabaseFormatError, DatabaseOpenError, Kdbx4InnerHeaderError as InnerHeader,
        Kdbx4OpenError, Kdbx4OuterHeaderError as OuterHeader,
    };
    use quick_xml::errors::IllFormedError;
    use std::error::Error;

    #[test]
    fn xml_failures_retain_syntax_but_exclude_element_names() -> anyhow::Result<()> {
        let Err(syntax) = AdmittedDatabase::check_xml(b"<tag") else {
            anyhow::bail!("unclosed tag was accepted");
        };
        let cause = syntax
            .source()
            .ok_or_else(|| anyhow::anyhow!("missing XML cause"))?;
        let safe = cause
            .source()
            .ok_or_else(|| anyhow::anyhow!("missing XML diagnostic"))?;
        assert!(
            safe.source()
                .is_some_and(<dyn Error>::is::<quick_xml::Error>)
        );
        let Err(reference) = AdmittedDatabase::check_xml(b"<tag>&</tag>") else {
            anyhow::bail!("unclosed reference was accepted");
        };
        assert_eq!(
            PasswordManagerImportError::from(&reference),
            PasswordManagerImportError::Invalid
        );
        assert!(matches!(
            reference
                .source()
                .and_then(Error::source)
                .and_then(Error::source)
                .and_then(<dyn Error>::downcast_ref::<quick_xml::Error>),
            Some(quick_xml::Error::IllFormed(
                IllFormedError::UnclosedReference
            ))
        ));
        let Err(mismatch) = AdmittedDatabase::check_xml(b"<private-marker></wrong>") else {
            anyhow::bail!("mismatched tags were accepted");
        };
        assert!(!format!("{mismatch:?} {mismatch}").contains("private-marker"));
        let cause = mismatch
            .source()
            .ok_or_else(|| anyhow::anyhow!("missing XML category"))?;
        assert!(cause.source().is_none());
        assert_eq!(mismatch.to_string(), "Invalid password manager export.");
        Ok(())
    }

    #[test]
    fn database_header_failures_keep_fixed_causes_and_redact_imported_bytes() {
        for header in [
            Kdbx4OpenError::InnerHeader(InnerHeader::UnexpectedEof),
            Kdbx4OpenError::InnerHeader(InnerHeader::Incomplete("Inner random stream key")),
            Kdbx4OpenError::OuterHeader(OuterHeader::UnexpectedEof),
            Kdbx4OpenError::OuterHeader(OuterHeader::Incomplete("Master seed")),
        ] {
            let failure = ErrorKind::from(DatabaseOpenError::Format(DatabaseFormatError::Kdbx4(
                header,
            )));
            assert_eq!(
                PasswordManagerImportError::from(&failure),
                PasswordManagerImportError::UnlockFailed
            );
            assert!(
                failure
                    .source()
                    .and_then(Error::source)
                    .and_then(Error::source)
                    .is_some_and(<dyn Error>::is::<DatabaseOpenError>)
            );
        }
        for header in [
            Kdbx4OpenError::InnerHeader(InnerHeader::InvalidEntry(247)),
            Kdbx4OpenError::OuterHeader(OuterHeader::InvalidEntry(247)),
            Kdbx4OpenError::InnerHeader(InnerHeader::Incomplete("private-marker")),
        ] {
            let failure = ErrorKind::from(DatabaseOpenError::Format(DatabaseFormatError::Kdbx4(
                header,
            )));
            assert_eq!(
                PasswordManagerImportError::from(&failure),
                PasswordManagerImportError::UnlockFailed
            );
            let diagnostic = format!("{failure:?} {failure}");
            assert!(!diagnostic.contains("247"));
            assert!(!diagnostic.contains("private-marker"));
            assert!(failure.source().and_then(Error::source).is_none());
        }
    }

    #[test]
    fn repeated_group_names_are_charged_before_entry_conversion() {
        let mut database = Database::new();
        let mut group = database.root_mut();
        group.name = "Folder".to_owned();
        group.add_entry().set_unprotected(fields::TITLE, "Demo");
        let mut entries = Entries {
            group_bytes: AdmittedDatabase::MAX_PROJECTED_BYTES - 5,
            ..Entries::default()
        };
        assert!(matches!(
            entries.visit(GroupVisit {
                group: database.root(),
                recycle: None,
                depth: 0
            }),
            Err(ErrorKind::TooLarge)
        ));
        assert!(entries.items.is_empty());
    }

    #[test]
    fn rejects_nested_binary_streams_and_excessive_depth_before_deserialization() {
        assert!(matches!(
            AdmittedDatabase::check_xml(
                b"<Meta><Binaries><Binary Compressed=\"True\">invalid</Binary></Binaries></Meta>"
            ),
            Err(ErrorKind::Unsupported)
        ));
        assert!(matches!(
            AdmittedDatabase::check_xml("<Group>".repeat(65).as_bytes()),
            Err(ErrorKind::TooLarge)
        ));
    }
}
