//! Shared bounded parsing and metadata helpers for password-manager imports.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::proton_pass_import::{CountedPasskeyReport, PasskeyReportTemplate};
use crate::{CreditCardFields, CreditCardSecret, LoginSecret, SecretValue};
use csv::StringRecord;
use std::{mem, str::FromStr};
use zeroize::{Zeroize, Zeroizing};

pub(crate) mod archive;
pub(crate) mod csv_reader;
pub(crate) mod personal;

/// Number of source records inspected while preparing a secret import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, derive_more::From)]
pub struct SecretImportSourceRecordCount(usize);

impl SecretImportSourceRecordCount {
    #[must_use]
    pub(crate) fn plus(self, more: Self) -> Self {
        let Self(count) = self;
        let Self(additional) = more;
        Self(count + additional)
    }

    fn admit_next<E>(self, limit: E) -> Result<(), E> {
        match self {
            Self(0..100_000) => Ok(()),
            Self(_) => Err(limit),
        }
    }
}

/// Number of unsupported source records skipped while preparing a secret import.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, derive_more::From, tsify::Tsify,
)]
#[tsify(type = "number")]
pub struct SecretImportUnsupportedRecordCount(usize);

impl serde::Serialize for SecretImportUnsupportedRecordCount {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(count) = self;
        serializer.serialize_u32(u32::try_from(*count).unwrap_or(u32::MAX))
    }
}

impl SecretImportUnsupportedRecordCount {
    pub(super) fn fill_report(
        self,
        template: PasskeyReportTemplate<'_>,
    ) -> CountedPasskeyReport<'_> {
        let Self(count) = self;
        template.fill_count(&count.to_string())
    }
    #[must_use]
    pub(crate) fn plus(self, more: Self) -> Self {
        let Self(count) = self;
        let Self(additional) = more;
        Self(count + additional)
    }
}

impl From<SecretImportUnsupportedRecordCount> for usize {
    fn from(value: SecretImportUnsupportedRecordCount) -> Self {
        value.0
    }
}

/// Number of records committed in this import.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, derive_more::From, tsify::Tsify)]
#[tsify(type = "number")]
pub struct ImportedRecordCount(usize);

impl serde::Serialize for ImportedRecordCount {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(count) = self;
        serializer.serialize_u32(u32::try_from(*count).unwrap_or(u32::MAX))
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, derive_more::From, tsify::Tsify)]
#[tsify(type = "number")]
pub struct SecretImportDuplicateCount(usize);

impl serde::Serialize for SecretImportDuplicateCount {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(count) = self;
        serializer.serialize_u32(u32::try_from(*count).unwrap_or(u32::MAX))
    }
}

impl SecretImportDuplicateCount {
    #[must_use]
    pub(super) fn including_duplicate(self) -> Self {
        let Self(count) = self;
        Self(count + 1)
    }
}

/// Aggregate results for one completed import.
pub struct SecretImportCounts {
    pub imported: ImportedRecordCount,
    pub skipped_unsupported: SecretImportUnsupportedRecordCount,
    pub skipped_duplicates: SecretImportDuplicateCount,
}

/// Static source labels for one completed import.
pub struct SecretImportLogContext {
    pub action: &'static str,
    pub source: &'static str,
}

impl SecretImportCounts {
    /// Emit only the source labels and aggregate counts, after the commit.
    pub fn log_completion(&self, context: &SecretImportLogContext) {
        let ImportedRecordCount(imported) = self.imported;
        let SecretImportUnsupportedRecordCount(skipped_unsupported) = self.skipped_unsupported;
        let SecretImportDuplicateCount(skipped_duplicates) = self.skipped_duplicates;
        tracing::info!(
            target: "nook_wasm::manager::secrets::secret_import",
            scope = "wasm-secrets",
            action = context.action,
            import_source = context.source,
            imported = imported,
            skipped_unsupported = skipped_unsupported,
            skipped_duplicates = skipped_duplicates,
            "Secret import completed"
        );
    }
}

#[derive(derive_more::From)]
pub(crate) struct CsvHeader<'a> {
    raw: &'a str,
}
impl CsvHeader<'_> {
    pub(crate) fn normalized(&self) -> String {
        self.raw
            .trim_start_matches('\u{feff}')
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '_', '-'], "")
    }
}

/// Resolves format-specific column names and aliases in their declared priority order.
/// Duplicate headers select the first matching column in the original export.
pub(crate) struct CsvHeaders {
    names: Vec<String>,
}

impl From<&StringRecord> for CsvHeaders {
    fn from(record: &StringRecord) -> Self {
        Self {
            names: record
                .iter()
                .map(|name| CsvHeader::from(name).normalized())
                .collect(),
        }
    }
}

impl CsvHeaders {
    pub(super) fn find_variant<C: FromStr + Eq + Copy>(&self, variant: C) -> CsvExportColumn {
        match self
            .names
            .iter()
            .position(|name| name.parse::<C>().is_ok_and(|column| column == variant))
        {
            Some(index) => CsvExportColumn::Exported(index),
            None => CsvExportColumn::NotExported,
        }
    }

    pub(crate) fn find(&self, candidates: &[&str]) -> CsvExportColumn {
        let index = candidates.iter().find_map(|candidate| {
            let expected = CsvHeader::from(*candidate).normalized();
            self.names.iter().position(|name| name == &expected)
        });
        match index {
            Some(index) => CsvExportColumn::Exported(index),
            None => CsvExportColumn::NotExported,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CsvExportColumn {
    #[default]
    NotExported,
    Exported(usize),
}

impl CsvExportColumn {
    pub(crate) fn required<E>(self, missing: E) -> Result<usize, E> {
        match self {
            Self::Exported(index) => Ok(index),
            Self::NotExported => Err(missing),
        }
    }
}

#[derive(derive_more::From)]
pub(crate) struct CsvRecordFields<'a> {
    record: &'a StringRecord,
}
impl CsvRecordFields<'_> {
    pub(crate) fn trimmed(&self, index: usize) -> String {
        self.record.get(index).unwrap_or_default().trim().to_owned()
    }
    pub(crate) fn optional(&self, index: CsvExportColumn) -> String {
        match index {
            CsvExportColumn::NotExported => String::new(),
            CsvExportColumn::Exported(index) => self.trimmed(index),
        }
    }
}

#[derive(PartialEq, Eq, derive_more::From, zeroize::ZeroizeOnDrop)]
pub(super) struct ImportMetadataKey(String);

/// Zero-based export position, including fields omitted from the final notes.
#[derive(Clone, Copy, derive_more::From)]
pub(super) struct ImportFieldPosition(usize);

impl ImportFieldPosition {
    /// Provider notes use one-based positions, even after earlier fields were excluded.
    pub(super) fn numbered_key(self) -> ImportMetadataKey {
        let Self(index) = self;
        format!("field[{}]", index + 1).into()
    }
}

impl ImportMetadataKey {
    #[must_use]
    pub(super) fn in_section(self, section: &str) -> Self {
        let Self(key) = &self;
        match section {
            "" => self,
            _ => Self([section, ".", key].concat()),
        }
    }

    fn measure(&self, size: NoteSize) -> NoteSize {
        let Self(key) = self;
        size.including("\n- ").including(key).including(": ")
    }

    fn append_to(&self, notes: &mut String) {
        let Self(key) = self;
        notes.push_str("\n- ");
        notes.push_str(key);
        notes.push_str(": ");
    }
}

/// Excluded fields never contribute to the count of skipped source records.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, derive_more::From)]
pub(super) struct ExcludedFieldCount(usize);

impl ExcludedFieldCount {
    #[must_use]
    pub(super) fn including_one(self) -> Self {
        let Self(count) = self;
        Self(count + 1)
    }
}

/// Keep whitespace in a selected value. Only blank classification inspects its trim.
#[derive(Default, PartialEq, Eq, serde::Deserialize)]
#[serde(from = "String")]
pub(super) enum ImportText {
    #[default]
    Blank,
    Present(NonBlankImportText),
}

#[derive(PartialEq, Eq, zeroize::ZeroizeOnDrop)]
pub(super) struct NonBlankImportText {
    text: String,
}

impl From<String> for ImportText {
    fn from(mut text: String) -> Self {
        let selected = Self::take_nonblank(&mut text);
        text.zeroize();
        selected
    }
}

impl ImportText {
    /// A rejected wrapper can still be part of its object's opaque JSON rendering.
    pub(super) fn take_nonblank(text: &mut String) -> Self {
        match text.trim() {
            "" => Self::Blank,
            _ => Self::Present(NonBlankImportText {
                text: mem::take(text),
            }),
        }
    }
}

impl NonBlankImportText {
    /// The first fragment is already guarded. Never grow it in place.
    #[must_use]
    pub(super) fn join(self, remaining: &[Self]) -> Self {
        const SEPARATOR: &str = ", ";
        let [_, ..] = remaining else {
            return self;
        };
        let capacity = remaining.iter().fold(self.text.len(), |size, next| {
            size + SEPARATOR.len() + next.text.len()
        });
        let mut joined = Zeroizing::new(String::with_capacity(capacity));
        joined.push_str(&self.text);
        for next in remaining {
            joined.push_str(SEPARATOR);
            joined.push_str(&next.text);
        }
        Self {
            text: mem::take(&mut *joined),
        }
    }

    fn measure(&self, size: NoteSize) -> NoteSize {
        size.including(&self.text)
    }

    fn append_to(&self, notes: &mut String) {
        notes.push_str(&self.text);
    }

    pub(super) fn apply_username(mut self, login: LoginSecret) -> LoginSecret {
        login.with_imported_username(Zeroizing::new(mem::take(&mut self.text)))
    }

    pub(super) fn apply_password(mut self, login: LoginSecret) -> LoginSecret {
        login.with_imported_password(Zeroizing::new(mem::take(&mut self.text)))
    }
}

impl LoginSecret {
    #[must_use]
    fn with_imported_username(mut self, mut username: Zeroizing<String>) -> Self {
        mem::swap(&mut self.username, &mut *username);
        self
    }

    #[must_use]
    fn with_imported_password(mut self, mut password: Zeroizing<String>) -> Self {
        mem::swap(&mut self.password, &mut *password);
        self
    }
}

/// An ordered note entry. Both the key and value can come from secret fields.
#[derive(PartialEq, Eq)]
pub(super) struct ImportMetadataEntry {
    pub(super) key: ImportMetadataKey,
    pub(super) value: ImportText,
}

struct MetadataLine {
    key: ImportMetadataKey,
    value: NonBlankImportText,
}

/// Measure UTF-8 bytes while the source buffers still own all plaintext.
#[derive(Default)]
struct NoteSize(usize);

impl NoteSize {
    #[must_use]
    fn including(self, fragment: &str) -> Self {
        let Self(bytes) = self;
        Self(bytes + fragment.len())
    }

    fn allocate(self) -> Zeroizing<String> {
        let Self(bytes) = self;
        Zeroizing::new(String::with_capacity(bytes))
    }
}

pub(super) struct ImportMetadata<'a, I> {
    pub(super) heading: &'a str,
    pub(super) entries: I,
}
impl<I> ImportMetadata<'_, I>
where
    I: IntoIterator<Item = ImportMetadataEntry>,
{
    pub(super) fn append_to(self, notes: &mut String) {
        let separator = match notes.len() {
            0 => "",
            _ => "\n\n",
        };
        let mut size = NoteSize::default()
            .including(notes)
            .including(separator)
            .including("## ")
            .including(self.heading);
        let mut lines = Vec::new();
        for entry in self.entries {
            let ImportText::Present(value) = entry.value else {
                continue;
            };
            size = value.measure(entry.key.measure(size));
            lines.push(MetadataLine {
                key: entry.key,
                value,
            });
        }
        let [_, ..] = lines.as_slice() else {
            return;
        };

        // A growing String could free the old allocation before zeroization.
        let mut rendered = size.allocate();
        rendered.push_str(notes);
        rendered.push_str(separator);
        rendered.push_str("## ");
        rendered.push_str(self.heading);
        for line in lines {
            line.key.append_to(&mut rendered);
            line.value.append_to(&mut rendered);
        }
        // The guard wipes the original allocation after the swap.
        mem::swap(notes, &mut *rendered);
    }
}

/// A source label becomes metadata only when it differs from the URL fallback.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SourceLabelExclusion {
    EmptyLabel,
    DuplicatesUrl,
}
pub(crate) struct SourceLabelMetadata<'a> {
    pub(crate) key: &'a str,
    pub(crate) label: &'a str,
    pub(crate) website_url: &'a str,
}
impl SourceLabelMetadata<'_> {
    #[must_use]
    pub(super) fn prepend_to(
        self,
        mut entries: Vec<ImportMetadataEntry>,
    ) -> Vec<ImportMetadataEntry> {
        match ImportMetadataEntry::try_from(self) {
            Ok(title) => entries.insert(0, title),
            Err(SourceLabelExclusion::EmptyLabel | SourceLabelExclusion::DuplicatesUrl) => {}
        }
        entries
    }
}

impl TryFrom<SourceLabelMetadata<'_>> for ImportMetadataEntry {
    type Error = SourceLabelExclusion;

    fn try_from(source: SourceLabelMetadata<'_>) -> Result<Self, Self::Error> {
        let label = source.label.trim();
        let website_url = source.website_url.trim();
        if label.is_empty() {
            Err(SourceLabelExclusion::EmptyLabel)
        } else if label == website_url {
            Err(SourceLabelExclusion::DuplicatesUrl)
        } else {
            Ok(Self {
                key: source.key.to_owned().into(),
                value: label.to_owned().into(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CsvHeader, ImportMetadata, ImportMetadataEntry, SourceLabelExclusion, SourceLabelMetadata,
    };

    #[test]
    fn normalization_preserves_the_existing_order_and_ascii_rules() {
        for (raw, expected) in [
            ("\u{feff}  User_Name- ", "username"),
            (" \u{feff} Name", "\u{feff}name"),
            ("ÄCCOUNT", "Äccount"),
            ("A\tB", "a\tb"),
            ("- _ ", ""),
        ] {
            assert_eq!(CsvHeader::from(raw).normalized(), expected);
        }
    }

    #[test]
    fn metadata_filters_empty_values_without_trimming_retained_entries() {
        let mut notes = " original \n".to_owned();
        ImportMetadata {
            heading: " Provider ",
            entries: [
                ImportMetadataEntry {
                    key: "omit".to_owned().into(),
                    value: " \t\n".to_owned().into(),
                },
                ImportMetadataEntry {
                    key: " first ".to_owned().into(),
                    value: " value \nsecond ".to_owned().into(),
                },
                ImportMetadataEntry {
                    key: "second".to_owned().into(),
                    value: "two".to_owned().into(),
                },
            ],
        }
        .append_to(&mut notes);
        assert_eq!(
            notes,
            " original \n\n\n##  Provider \n-  first :  value \nsecond \n- second: two"
        );
    }

    #[test]
    fn metadata_preserves_multibyte_note_heading_keys_and_values() {
        let mut notes = "初".to_owned();
        let long = " 🗝️ ".repeat(128);
        let expected = format!("初\n\n## coffre-fort 🔒\n- clé: {long}\n- 漢字: été");
        ImportMetadata {
            heading: "coffre-fort 🔒",
            entries: [
                ImportMetadataEntry {
                    key: "clé".to_owned().into(),
                    value: long.into(),
                },
                ImportMetadataEntry {
                    key: "漢字".to_owned().into(),
                    value: "été".to_owned().into(),
                },
            ],
        }
        .append_to(&mut notes);
        assert!(notes == expected);
    }

    #[test]
    fn empty_metadata_keeps_existing_notes_exactly() {
        for original in ["", " ", "note\n"] {
            let mut notes = original.to_owned();
            ImportMetadata {
                heading: "Unused",
                entries: [ImportMetadataEntry {
                    key: "key".to_owned().into(),
                    value: " \r\n".to_owned().into(),
                }],
            }
            .append_to(&mut notes);
            assert_eq!(notes, original);
        }
    }

    #[test]
    fn metadata_preserves_duplicate_keys_and_appends_without_deduplication() {
        let mut notes = String::new();
        for _ in 0..2 {
            ImportMetadata {
                heading: "Provider",
                entries: [
                    ImportMetadataEntry {
                        key: "key".to_owned().into(),
                        value: "one".to_owned().into(),
                    },
                    ImportMetadataEntry {
                        key: "key".to_owned().into(),
                        value: "two".to_owned().into(),
                    },
                ],
            }
            .append_to(&mut notes);
        }
        assert_eq!(
            notes,
            "## Provider\n- key: one\n- key: two\n\n## Provider\n- key: one\n- key: two"
        );
    }

    #[test]
    fn source_label_comparison_is_trimmed_but_case_and_key_are_exact() -> anyhow::Result<()> {
        let Ok(entry) = ImportMetadataEntry::try_from(SourceLabelMetadata {
            key: " title ",
            label: " EXAMPLE ",
            website_url: "example",
        }) else {
            anyhow::bail!("distinct label should be preserved");
        };
        assert!(
            entry
                == ImportMetadataEntry {
                    key: " title ".to_owned().into(),
                    value: "EXAMPLE".to_owned().into(),
                }
        );
        assert!(matches!(
            ImportMetadataEntry::try_from(SourceLabelMetadata {
                key: "title",
                label: " example ",
                website_url: " example\n",
            }),
            Err(SourceLabelExclusion::DuplicatesUrl)
        ));
        assert!(matches!(
            ImportMetadataEntry::try_from(SourceLabelMetadata {
                key: "title",
                label: "   ",
                website_url: "example"
            }),
            Err(SourceLabelExclusion::EmptyLabel)
        ));
        Ok(())
    }
}

#[derive(Default, PartialEq, Eq, derive_more::From, zeroize::ZeroizeOnDrop)]
pub(super) struct ImportedCardMonth(String);

#[derive(Default, PartialEq, Eq, derive_more::From, zeroize::ZeroizeOnDrop)]
pub(super) struct ImportedCardYear(String);

/// The two expiry components stay together until card validation consumes them.
#[derive(Default, PartialEq, Eq)]
pub(super) struct ImportedCardExpiry {
    pub(super) month: ImportedCardMonth,
    pub(super) year: ImportedCardYear,
}

pub(super) struct ImportedCardDetails<'a> {
    pub(super) title: &'a str,
    pub(super) cardholder_name: &'a str,
    pub(super) number: &'a str,
    pub(super) cvv: &'a str,
    pub(super) notes: &'a str,
}

/// A card number is required. Optional imported values remain guarded through validation.
pub(super) struct ImportCardSelection<'a> {
    pub(super) title: &'a str,
    pub(super) cardholder: ImportText,
    pub(super) cvv: ImportText,
    pub(super) expiration: ImportedCardExpiry,
    pub(super) notes: &'a str,
}

impl NonBlankImportText {
    pub(super) fn import_card(self, selected: ImportCardSelection<'_>) -> ImportItemDisposition {
        let cardholder_name = match &selected.cardholder {
            ImportText::Present(name) => name.text.trim(),
            ImportText::Blank => "",
        };
        let cvv = match &selected.cvv {
            ImportText::Present(code) => code.text.trim(),
            ImportText::Blank => "",
        };
        selected.expiration.import_card(&ImportedCardDetails {
            title: selected.title,
            cardholder_name,
            number: self.text.trim(),
            cvv,
            notes: selected.notes,
        })
    }
}

/// Six digits mean `YYYYMM`. Otherwise a separated month comes first.
#[derive(derive_more::From)]
pub(super) struct YearMonthExpiry(ImportText);

impl From<YearMonthExpiry> for ImportedCardExpiry {
    fn from(YearMonthExpiry(expiry): YearMonthExpiry) -> Self {
        match expiry {
            ImportText::Present(value) => value.year_month_expiry(),
            ImportText::Blank => Self::default(),
        }
    }
}

impl NonBlankImportText {
    fn year_month_expiry(&self) -> ImportedCardExpiry {
        let raw = self.text.trim();
        let mut digits = raw.chars().filter(char::is_ascii_digit);
        // Count before writing. The two destinations are the final component buffers.
        if let 6 = digits.clone().take(7).count() {
            let mut year = Zeroizing::new(String::with_capacity(4));
            let mut month = Zeroizing::new(String::with_capacity(2));
            year.extend(digits.by_ref().take(4));
            month.extend(digits);
            return ImportedCardExpiry {
                month: mem::take(&mut *month).into(),
                year: mem::take(&mut *year).into(),
            };
        }
        match raw.split_once(['/', '-']) {
            Some((month, year)) => ImportedCardExpiry {
                month: month.trim().to_owned().into(),
                year: year.trim().to_owned().into(),
            },
            None => ImportedCardExpiry::default(),
        }
    }
}

impl ImportedCardExpiry {
    pub(super) fn import_card(self, details: &ImportedCardDetails<'_>) -> ImportItemDisposition {
        let ImportedCardMonth(month) = &self.month;
        let ImportedCardYear(year) = &self.year;
        CreditCardSecret::try_from(CreditCardFields {
            title: details.title,
            cardholder_name: details.cardholder_name,
            number: details.number,
            expiration_month: month.trim(),
            expiration_year: year.trim(),
            cvv: details.cvv,
            notes: details.notes,
        })
        .map_or(
            ImportItemDisposition::Skipped(ImportSkipReason::InvalidCard),
            |card| ImportItemDisposition::Imported(SecretValue::CreditCard(card)),
        )
    }
}

/// Reasons an export record cannot produce a supported secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImportSkipReason {
    EmptyRecord,
    PasswordlessLogin,
    UnsupportedKind,
    IncompletePayload,
    InvalidCard,
    /// A present personal-data value failed its record validation.
    InvalidPersonalData,
}
#[allow(clippy::large_enum_variant)]
pub(crate) enum ImportItemDisposition {
    Imported(crate::SecretValue),
    /// One composite source item produced several records.
    ImportedRecords(Vec<crate::SecretValue>),
    Skipped(ImportSkipReason),
}
impl ImportItemDisposition {
    /// Append produced records and return how many source items were skipped.
    #[must_use = "count the skipped source item"]
    pub(crate) fn append(self, items: &mut Vec<crate::SecretValue>) -> usize {
        match self {
            Self::Imported(item) => {
                items.push(item);
                0
            }
            Self::ImportedRecords(mut records) => {
                items.append(&mut records);
                0
            }
            Self::Skipped(
                ImportSkipReason::EmptyRecord
                | ImportSkipReason::PasswordlessLogin
                | ImportSkipReason::UnsupportedKind
                | ImportSkipReason::IncompletePayload
                | ImportSkipReason::InvalidCard
                | ImportSkipReason::InvalidPersonalData,
            ) => 1,
        }
    }

    /// Add one more produced record; a skipped item stays skipped.
    #[must_use]
    pub(crate) fn with_record(self, record: crate::SecretValue) -> Self {
        match self {
            Self::Imported(item) => Self::ImportedRecords(vec![item, record]),
            Self::ImportedRecords(mut records) => {
                records.push(record);
                Self::ImportedRecords(records)
            }
            Self::Skipped(reason) => Self::Skipped(reason),
        }
    }
}
