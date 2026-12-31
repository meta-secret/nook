//! The checked-in history archives actual descriptors. A new descriptor can only
//! be obtained from today's compiled model. Never substitute it for a missing
//! intermediate version, or overwrite a descriptor already in the trusted prefix.
use std::collections::BTreeMap;

use crate::{ChangeOperation, Registry, TypeChange, TypeKind, TypeRecord};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

mod error;
mod snapshot;
mod strict_json;

pub use error::HistoryError;
use snapshot::{Archived, Snapshot, SnapshotIndex};

mod publication;
pub use publication::{ArchiveRequest, HistoryPlan, SourceBase};

enum SourcePrefix {
    Bootstrap,
    Previous(Snapshot),
}

enum Comparison<'a> {
    Source {
        prefix: &'a SourcePrefix,
        proposed: Proposal<'a>,
    },
    Release {
        previous: &'a Snapshot,
        proposed: &'a Snapshot,
    },
}

enum Proposal<'a> {
    Unwritten,
    Stored(&'a Snapshot),
}

impl<'a> Comparison<'a> {
    fn previous(&self) -> SnapshotIndex<'a> {
        match self {
            Self::Source {
                prefix: SourcePrefix::Bootstrap,
                ..
            } => SnapshotIndex::default(),
            Self::Source {
                prefix: SourcePrefix::Previous(previous),
                ..
            } => SnapshotIndex::from(previous),
            Self::Release { previous, .. } => SnapshotIndex::from(*previous),
        }
    }

    fn staged(&self) -> SnapshotIndex<'a> {
        match self {
            Self::Source {
                proposed: Proposal::Stored(snapshot),
                ..
            }
            | Self::Release {
                proposed: snapshot, ..
            } => SnapshotIndex::from(*snapshot),
            Self::Source {
                proposed: Proposal::Unwritten,
                ..
            } => SnapshotIndex::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    id: String,
    history: Vec<Revision>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Revision {
    #[serde(flatten)]
    change: TypeChange,
    rust_type: String,
    type_kind: TypeKind,
    formats: Vec<String>,
    wire: Value,
    descriptor_sha256: String,
}

impl TypeChange {
    fn valid_digest(digest: &str) -> bool {
        digest.len() == 64
            && digest
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    }

    fn text_present(text: &str) -> bool {
        !text.is_empty() && text.trim() == text
    }
}

struct Declarations<'a> {
    id: &'a str,
    changes: Vec<&'a TypeChange>,
}

/// A nonempty, ordered chain whose only possible retirement is the head.
struct CheckedChanges<'a> {
    first: &'a TypeChange,
    head: &'a TypeChange,
}

impl<'a> TryFrom<Declarations<'a>> for CheckedChanges<'a> {
    type Error = HistoryError;

    fn try_from(input: Declarations<'a>) -> Result<Self, Self::Error> {
        let Declarations { id, changes } = input;
        let Some((&first, remaining)) = changes.split_first() else {
            return Err(HistoryError::MissingHistory(id.to_owned()));
        };
        let head = remaining.last().copied().unwrap_or(first);
        if !TypeChange::text_present(id) {
            return Err(HistoryError::MissingHistory(id.to_owned()));
        }
        let mut prior: Option<&TypeChange> = None;
        for change in changes {
            if !TypeChange::text_present(&change.summary) {
                return Err(HistoryError::MissingSummary(id.to_owned()));
            }
            let predecessor = prior.map(|old| &old.version);
            if change.previous_version.as_ref() != predecessor {
                return Err(HistoryError::WrongPredecessor(id.to_owned()));
            }
            if let Some(digest) = &change.previous_descriptor_sha256
                && (prior.is_none() || !TypeChange::valid_digest(digest))
            {
                return Err(HistoryError::MalformedPredecessorDigest(id.to_owned()));
            }
            if let Some(old) = prior
                && matches!(old.operation, ChangeOperation::Retired)
            {
                return Err(HistoryError::RevivedId(id.to_owned()));
            }
            if let Some(old) = prior
                && !change.version.cmp_precedence(&old.version).is_gt()
            {
                return Err(HistoryError::NonIncreasingVersion(id.to_owned()));
            }
            match (&change.operation, prior) {
                (ChangeOperation::Added | ChangeOperation::Baseline, None)
                | (ChangeOperation::Changed | ChangeOperation::Retired, Some(_)) => {}
                _ => {
                    return Err(HistoryError::InvalidChangeOrder(id.to_owned()));
                }
            }
            if let Some(source) = &change.renamed_from
                && (!matches!(change.operation, ChangeOperation::Added)
                    || !TypeChange::text_present(source)
                    || source == id)
            {
                return Err(HistoryError::InvalidRenameSource(id.to_owned()));
            }
            if let Some(target) = &change.renamed_to
                && (!matches!(change.operation, ChangeOperation::Retired)
                    || !TypeChange::text_present(target)
                    || target == id)
            {
                return Err(HistoryError::InvalidRenameTarget(id.to_owned()));
            }
            prior = Some(change);
        }
        Ok(Self { first, head })
    }
}

/// Carry the declaration for this particular compiled payload through
/// comparison. Its version cannot be selected independently at publication.
struct DeclaredRecord {
    record: TypeRecord,
    introduction: ChangeOperation,
    current: TypeChange,
}

impl TryFrom<TypeRecord> for DeclaredRecord {
    type Error = HistoryError;

    fn try_from(record: TypeRecord) -> Result<Self, Self::Error> {
        let checked = CheckedChanges::try_from(Declarations {
            id: &record.id,
            changes: record.changes.iter().collect(),
        })?;
        if record.version != checked.head.version {
            return Err(HistoryError::VersionMismatch(record.id.to_owned()));
        }
        Ok(Self {
            introduction: checked.first.operation,
            current: checked.head.clone(),
            record,
        })
    }
}

impl Revision {
    // Hash exactly one revision, including the owning ID and authored change. The
    // hash field itself is excluded. Object keys are recursively sorted before
    // encoding, independently of arbitrary JSON map insertion order.
    fn digest(&self, id: &str) -> Result<String, HistoryError> {
        let mut payload = serde_json::json!({
            "id": id, "change": self.change, "rustType": self.rust_type,
            "typeKind": self.type_kind, "formats": self.formats, "wire": self.wire
        });
        payload.sort_all_objects();
        let mut hash = Sha256::new();
        hash.update(b"nook/versioned-type-revision/v1\0");
        hash.update(serde_json::to_vec(&payload)?);
        Ok(hex::encode(hash.finalize()))
    }

    fn validate(&self, id: &str) -> Result<(), HistoryError> {
        if self.descriptor_sha256 != self.digest(id)? {
            return Err(HistoryError::RevisionDigestMismatch(id.to_owned()));
        }
        if !TypeChange::text_present(&self.rust_type)
            || self
                .formats
                .iter()
                .any(|format| !TypeChange::text_present(format))
            || self.formats.windows(2).any(|items| items[0] >= items[1])
        {
            return Err(HistoryError::InvalidFormatMembership(id.to_owned()));
        }
        if matches!(self.change.operation, ChangeOperation::Retired) {
            if !self.wire.is_null() {
                return Err(HistoryError::InvalidTombstone(id.to_owned()));
            }
        } else if !self.wire.is_object() {
            return Err(HistoryError::MissingDescriptor(id.to_owned()));
        }
        Ok(())
    }
}

impl TryFrom<DeclaredRecord> for Revision {
    type Error = HistoryError;
    fn try_from(declared: DeclaredRecord) -> Result<Self, Self::Error> {
        let DeclaredRecord {
            record,
            current: change,
            ..
        } = declared;
        let mut formats = record.formats;
        formats.sort();
        let mut wire = record.wire;
        wire.sort_all_objects();
        let mut result = Self {
            change,
            rust_type: record.rust_type,
            type_kind: record.type_kind,
            formats,
            wire,
            descriptor_sha256: String::new(),
        };
        result.descriptor_sha256 = result.digest(&record.id)?;
        result.validate(&record.id)?;
        Ok(result)
    }
}

struct HistoryEvidence<'a> {
    base: &'a [Revision],
    archive: &'a [Revision],
    input: &'a Comparison<'a>,
}

impl DeclaredRecord {
    fn compare(self, evidence: HistoryEvidence<'_>) -> Result<Object, HistoryError> {
        let HistoryEvidence {
            base,
            archive,
            input,
        } = evidence;
        let record = &self.record;
        let id = record.id.clone();
        if archive.len() > record.changes.len()
            || !archive
                .iter()
                .zip(&record.changes)
                .all(|(stored, declared)| stored.change == *declared)
        {
            return Err(HistoryError::RewrittenDeclaration(id.to_owned()));
        }
        // An archived writer can outlive its decoder. Compare every live
        // historical payload with its own writer, independent of position.
        for payload in &record.historical {
            let version = semver::Version::from(payload);
            let found = archive.iter().find(|entry| entry.change.version == version);
            match found {
                Some(stored)
                    if stored.rust_type == payload.archive_path
                        && stored.type_kind == payload.type_kind
                        && stored.wire == payload.wire => {}
                _ => {
                    return Err(HistoryError::HistoricalPayloadMismatch(id.to_owned()));
                }
            }
        }
        for (index, (revision, successor)) in archive
            .iter()
            .zip(record.changes.iter().skip(1))
            .enumerate()
        {
            // Independently committed prefix entries have already been checked. An
            // intermediate introduced together with its successor must carry the
            // owner's explicit binding to the exact previous descriptor.
            match &successor.previous_descriptor_sha256 {
                Some(digest) if digest != &revision.descriptor_sha256 => {
                    return Err(HistoryError::PredecessorDigestMismatch(id.to_owned()));
                }
                None if index >= base.len() && matches!(input, Comparison::Source { .. }) => {
                    return Err(HistoryError::MissingAttestation(id.to_owned()));
                }
                _ => {}
            }
        }
        let missing = record.changes.len() - archive.len();
        let revision = Revision::try_from(self)?;
        let mut history = archive.to_vec();
        match missing {
            0 if history.last() != Some(&revision) => {
                return Err(HistoryError::UnversionedChange(id.to_owned()));
            }
            0 => {}
            1 => history.push(revision),
            _ => {
                return Err(HistoryError::MissingIntermediate(id.to_owned()));
            }
        }
        Ok(Object { id, history })
    }
}

impl Registry {
    fn compare(self, input: Comparison<'_>) -> Result<Snapshot, HistoryError> {
        if self.types.is_empty() {
            return Err(HistoryError::EmptyRegistry("compiled registry".to_owned()));
        }
        let trusted = input.previous();
        let staged = input.staged();
        let mut objects = BTreeMap::new();
        for record in self.types {
            let declared = DeclaredRecord::try_from(record)?;
            let id = declared.record.id.clone();
            let base = match trusted.find(&id) {
                Archived::Present(saved) => saved.history.as_slice(),
                Archived::Absent => &[],
            };
            let archive = match staged.find(&id) {
                Archived::Present(saved) if saved.history.starts_with(base) => {
                    saved.history.as_slice()
                }
                Archived::Present(_) => {
                    return Err(HistoryError::RewrittenPrefix(id.to_owned()));
                }
                Archived::Absent
                    if !matches!(
                        input,
                        Comparison::Source {
                            proposed: Proposal::Unwritten,
                            ..
                        }
                    ) && !base.is_empty() =>
                {
                    return Err(HistoryError::OmittedObject(id.to_owned()));
                }
                Archived::Absent => base,
            };
            match &input {
                Comparison::Source {
                    prefix: SourcePrefix::Previous(_),
                    ..
                }
                | Comparison::Release { .. }
                    if base.is_empty() && declared.introduction != ChangeOperation::Added =>
                {
                    return Err(HistoryError::MissingAddition(id));
                }
                Comparison::Source {
                    prefix: SourcePrefix::Bootstrap | SourcePrefix::Previous(_),
                    ..
                }
                | Comparison::Release { .. } => {}
            }
            let object = declared.compare(HistoryEvidence {
                base,
                archive,
                input: &input,
            })?;
            if objects.insert(id.clone(), object).is_some() {
                return Err(HistoryError::DuplicateRegistration(id.to_owned()));
            }
        }
        trusted.check_retention(&objects)?;
        staged.check_retention(&objects)?;
        Snapshot::try_from(objects.into_values().collect::<Vec<_>>())
    }
}
