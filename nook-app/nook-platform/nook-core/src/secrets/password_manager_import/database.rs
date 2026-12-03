//! Authenticated database projection. Only current entries outside the recycle bin are imported.
use super::{AdmittedDatabase, Database, DatabaseKey, ErrorKind, PasswordManagerImportPlan};
use crate::secrets::keepassxc_import::KeePassFields;
use keepass::db::{EntryRef, GroupId, GroupRef, fields};
use quick_xml::{Reader, events::Event};
use zeroize::Zeroizing;

const MAX_PROJECTED_BYTES: usize = 16 * 1024 * 1024;

impl AdmittedDatabase<'_> {
    pub(super) fn open(self, password: &str) -> Result<PasswordManagerImportPlan, ErrorKind> {
        if password.is_empty() {
            return Err(ErrorKind::PasswordRequired);
        }
        // get_xml verifies the encrypted file before handing back XML. Check
        // resource limits before the reader can expand legacy XML attachments
        // or recurse through nested groups. Drop the temporary before reopening.
        {
            let mut source = self.bytes();
            let xml = Zeroizing::new(
                Database::get_xml(&mut source, DatabaseKey::new().with_password(password))
                    .map_err(|_| ErrorKind::UnlockFailed)?,
            );
            Self::check_xml(&xml)?;
        }
        let db = Database::parse(self.bytes(), DatabaseKey::new().with_password(password))
            .map_err(|_| ErrorKind::UnlockFailed)?;
        let mut entries = Entries::default();
        entries.visit(&db.root(), db.recycle_bin().map(|group| group.id()), 0)?;
        Ok(PasswordManagerImportPlan {
            items: entries.items,
            source_count: entries.source.into(),
            skipped_unsupported: entries.skipped.into(),
        })
    }
    fn check_xml(xml: &[u8]) -> Result<(), ErrorKind> {
        if xml.len() > MAX_PROJECTED_BYTES {
            return Err(ErrorKind::TooLarge);
        }
        let mut reader = Reader::from_reader(xml);
        let mut depth = 0_u32;
        let mut entries = 0_u32;
        loop {
            match reader.read_event().map_err(|_| ErrorKind::Invalid)? {
                Event::Start(element) => {
                    depth += 1;
                    match element.local_name().as_ref() {
                        "Binaries" => return Err(ErrorKind::Unsupported),
                        "Entry" => entries += 1,
                        _ => (),
                    }
                    if depth > 64 || entries > 100_000 {
                        return Err(ErrorKind::TooLarge);
                    }
                }
                Event::End(_) => depth = depth.checked_sub(1).ok_or(ErrorKind::Invalid)?,
                Event::DocType(_) => return Err(ErrorKind::Unsupported),
                Event::Eof => {
                    return if depth == 0 {
                        Ok(())
                    } else {
                        Err(ErrorKind::Invalid)
                    };
                }
                _ => (),
            }
        }
    }
}

#[derive(Default)]
struct Entries {
    items: Vec<crate::SecretValue>,
    source: usize,
    group_bytes: usize,
    skipped: usize,
}

impl Entries {
    fn visit(
        &mut self,
        group: &GroupRef<'_>,
        recycle: Option<GroupId>,
        depth: u32,
    ) -> Result<(), ErrorKind> {
        if Some(group.id()) == recycle {
            return Ok(());
        }
        if depth > 64 {
            return Err(ErrorKind::TooLarge);
        }
        for entry in group.entries() {
            self.add(&entry, &group.name)?;
        }
        for child in group.groups() {
            self.visit(&child, recycle, depth + 1)?;
        }
        Ok(())
    }
    fn add(&mut self, entry: &EntryRef<'_>, group: &str) -> Result<(), ErrorKind> {
        // Each group name occurs once in the XML but once per child in notes.
        // Charge repeated bytes before allocating any of the entry's strings.
        self.group_bytes = self.group_bytes.saturating_add(group.len());
        if self.group_bytes > MAX_PROJECTED_BYTES {
            return Err(ErrorKind::TooLarge);
        }
        self.source += 1;
        if self.source > 100_000 {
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
            group: group.to_owned(),
            title: entry.get_title().unwrap_or_default().to_owned(),
            username: entry.get_username().unwrap_or_default().to_owned(),
            password: entry.get_password().unwrap_or_default().to_owned(),
            url: entry.get_url().unwrap_or_default().to_owned(),
            notes: entry.get(fields::NOTES).unwrap_or_default().to_owned(),
            totp: entry.get(fields::OTP).unwrap_or_default().to_owned(),
        };
        let (items, skipped) = record.convert().map_err(|_| ErrorKind::Invalid)?;
        self.skipped += skipped + custom + attachments + history;
        self.items.extend(items);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_group_names_are_charged_before_entry_conversion() {
        let mut database = Database::new();
        let mut group = database.root_mut();
        group.name = "Folder".to_owned();
        group.add_entry().set_unprotected(fields::TITLE, "Demo");
        let mut entries = Entries {
            group_bytes: MAX_PROJECTED_BYTES - 5,
            ..Entries::default()
        };
        assert_eq!(
            entries.visit(&database.root(), None, 0),
            Err(ErrorKind::TooLarge)
        );
        assert!(entries.items.is_empty());
    }

    #[test]
    fn rejects_nested_binary_streams_and_excessive_depth_before_deserialization() {
        assert_eq!(
            AdmittedDatabase::check_xml(
                b"<Meta><Binaries><Binary Compressed=\"True\">invalid</Binary></Binaries></Meta>"
            ),
            Err(ErrorKind::Unsupported)
        );
        assert_eq!(
            AdmittedDatabase::check_xml("<Group>".repeat(65).as_bytes()),
            Err(ErrorKind::TooLarge)
        );
    }
}
