//! The checked-in history archives actual descriptors. A new descriptor can only
//! be obtained from today's compiled model. Never substitute it for a missing
//! intermediate version, or overwrite a descriptor already in the trusted prefix.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    path::Path,
};

use nook_format_registry::{ChangeOperation, Registry, TypeChange, TypeKind, TypeRecord};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use thiserror::Error;

mod strict_json;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Anchor {
    Source,
    /// The release command reads history already reviewed in the pinned source.
    Released,
}
#[cfg(test)]
mod tests;

#[derive(Debug, Error)]
pub(super) enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("cannot {action} {path}: {source}")]
    Io {
        action: &'static str,
        path: String,
        source: io::Error,
    },
    #[error("cannot encode the registry: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    schema_version: u32,
    objects: Vec<Object>,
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

fn invalid(id: &str, problem: &str) -> Error {
    Error::Invalid(format!("{id}: {problem}"))
}

fn text_present(text: &str) -> bool {
    !text.is_empty() && text.trim() == text
}

fn check_changes(id: &str, changes: &[TypeChange]) -> Result<(), Error> {
    if !text_present(id) || changes.is_empty() {
        return Err(invalid(id, "missing type ID or version history"));
    }
    let mut prior: Option<&TypeChange> = None;
    for change in changes {
        if !text_present(&change.summary) {
            return Err(invalid(id, "a version requires a change summary"));
        }
        if change.previous_version.as_ref() != prior.map(|old| &old.version) {
            return Err(invalid(
                id,
                "version does not name its immediate predecessor",
            ));
        }
        if let Some(digest) = &change.previous_descriptor_sha256 {
            if prior.is_none()
                || digest.len() != 64
                || !digest
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            {
                return Err(invalid(id, "invalid previous descriptor SHA-256"));
            }
        }
        if let Some(old) = prior {
            if matches!(old.operation, ChangeOperation::Retired) {
                return Err(invalid(id, "a retired ID cannot acquire another version"));
            }
            if !change.version.cmp_precedence(&old.version).is_gt() {
                return Err(invalid(
                    id,
                    "version must strictly increase by SemVer precedence",
                ));
            }
        }
        match (&change.operation, prior) {
            (ChangeOperation::Added | ChangeOperation::Baseline, None)
            | (ChangeOperation::Changed | ChangeOperation::Retired, Some(_)) => {}
            _ => {
                return Err(invalid(
                    id,
                    "invalid introduction, change or retirement sequence",
                ));
            }
        }
        if let Some(source) = &change.renamed_from {
            if !matches!(change.operation, ChangeOperation::Added)
                || !text_present(source)
                || source == id
            {
                return Err(invalid(
                    id,
                    "renamedFrom belongs on an addition with a different source ID",
                ));
            }
        }
        if let Some(target) = &change.renamed_to {
            if !matches!(change.operation, ChangeOperation::Retired)
                || !text_present(target)
                || target == id
            {
                return Err(invalid(
                    id,
                    "renamedTo belongs on a retirement with a different target ID",
                ));
            }
        }
        prior = Some(change);
    }
    Ok(())
}

impl Revision {
    // Hash exactly one revision, including the owning ID and authored change. The
    // hash field itself is excluded. Object keys are recursively sorted before
    // encoding, independently of arbitrary JSON map insertion order.
    fn digest(&self, id: &str) -> Result<String, Error> {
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

    fn compiled(record: TypeRecord, change: TypeChange) -> Result<Self, Error> {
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

    fn validate(&self, id: &str) -> Result<(), Error> {
        if self.descriptor_sha256 != self.digest(id)? {
            return Err(invalid(
                id,
                "revision digest differs from its complete archived descriptor",
            ));
        }
        if !text_present(&self.rust_type)
            || self.formats.iter().any(|format| !text_present(format))
            || self.formats.windows(2).any(|items| items[0] >= items[1])
        {
            return Err(invalid(
                id,
                "invalid Rust type name or noncanonical format membership",
            ));
        }
        if matches!(self.change.operation, ChangeOperation::Retired) {
            if !self.wire.is_null() {
                return Err(invalid(
                    id,
                    "a retired type needs a tombstone with a null wire descriptor",
                ));
            }
        } else if !self.wire.is_object() || self.formats.is_empty() {
            return Err(invalid(
                id,
                "an active type requires formats and its compiled wire descriptor",
            ));
        }
        Ok(())
    }
}

impl Snapshot {
    fn index(&self) -> BTreeMap<&str, &[Revision]> {
        self.objects
            .iter()
            .map(|o| (o.id.as_str(), o.history.as_slice()))
            .collect()
    }

    fn validate(&self) -> Result<(), Error> {
        if self.schema_version != 1 || self.objects.is_empty() {
            return Err(invalid(
                "history",
                "unsupported schema or empty object list",
            ));
        }
        let mut ids = BTreeSet::new();
        for obj in &self.objects {
            if !ids.insert(&obj.id) {
                return Err(invalid(&obj.id, "duplicate object ID"));
            }
            let changes = obj
                .history
                .iter()
                .map(|r| r.change.clone())
                .collect::<Vec<_>>();
            check_changes(&obj.id, &changes)?;
            for revision in &obj.history {
                revision.validate(&obj.id)?;
            }
        }
        let all = self.index();
        for obj in &self.objects {
            let Some((first, remaining)) = obj.history.split_first() else {
                return Err(invalid(&obj.id, "empty history"));
            };
            let last = &remaining.last().unwrap_or(first).change;
            let first = &first.change;
            if let Some(source) = &first.renamed_from {
                if all
                    .get(source.as_str())
                    .and_then(|h| h.last())
                    .and_then(|r| r.change.renamed_to.as_ref())
                    != Some(&obj.id)
                {
                    return Err(invalid(
                        &obj.id,
                        "rename needs a matching retirement on its source",
                    ));
                }
            }
            if let Some(target) = &last.renamed_to {
                if all
                    .get(target.as_str())
                    .and_then(|h| h.first())
                    .and_then(|r| r.change.renamed_from.as_ref())
                    != Some(&obj.id)
                {
                    return Err(invalid(
                        &obj.id,
                        "retirement needs a matching added rename target",
                    ));
                }
            }
        }
        // A rename is a directed chain of permanent IDs, never a cycle.
        let mut complete = BTreeSet::new();
        for object in &self.objects {
            let mut chain = BTreeSet::new();
            let mut id = object.id.as_str();
            while !complete.contains(id) {
                if !chain.insert(id) {
                    return Err(invalid(id, "cyclic rename lineage"));
                }
                let Some(next) = all
                    .get(id)
                    .and_then(|h| h.last())
                    .and_then(|r| r.change.renamed_to.as_deref())
                else {
                    break;
                };
                id = next;
            }
            complete.extend(chain);
        }
        Ok(())
    }

    fn parse(bytes: &[u8], path: &Path) -> Result<Self, Error> {
        let value = strict_json::parse(bytes)
            .map_err(|error| invalid(&path.display().to_string(), &error.to_string()))?;
        let history: Self = serde_json::from_value(value.clone())?;
        // Flattened authored change records must not discard unknown fields.
        if serde_json::to_value(&history)? != value {
            return Err(invalid(
                &path.display().to_string(),
                "unknown or noncanonical fields in history",
            ));
        }
        history.validate()?;
        Ok(history)
    }

    fn canonical_bytes(&self) -> Result<Vec<u8>, Error> {
        let mut result = serde_json::to_vec_pretty(self)?;
        result.push(b'\n');
        Ok(result)
    }
}

fn merge(
    registry: Registry,
    anchor: Anchor,
    previous: Option<&Snapshot>,
    existing: Option<&Snapshot>,
) -> Result<Snapshot, Error> {
    if registry.manifest_version != 1 || registry.types.is_empty() {
        return Err(invalid(
            "compiled registry",
            "unsupported manifest version or no registered types",
        ));
    }
    let trusted = previous.map(Snapshot::index).unwrap_or_default();
    let staged = existing.map(Snapshot::index).unwrap_or_default();
    let mut objects = BTreeMap::new();
    for record in registry.types {
        let id = record.id.clone();
        check_changes(&id, &record.changes)?;
        let Some(current) = record.changes.last().cloned() else {
            return Err(invalid(&id, "no declaration for the compiled version"));
        };
        if record.version != current.version {
            return Err(invalid(
                &id,
                "compiled version differs from the latest declared revision",
            ));
        }
        let base = trusted.get(id.as_str()).copied().unwrap_or_default();
        let archive = match staged.get(id.as_str()) {
            Some(saved) if saved.starts_with(base) => *saved,
            Some(_) => {
                return Err(invalid(
                    &id,
                    "the proposed history rewrites its trusted prefix",
                ));
            }
            None if existing.is_some() && !base.is_empty() => {
                return Err(invalid(&id, "the proposed history omits a previous object"));
            }
            None => base,
        };
        if previous.is_some()
            && base.is_empty()
            && !record
                .changes
                .first()
                .is_some_and(|change| matches!(change.operation, ChangeOperation::Added))
        {
            return Err(invalid(&id, "a new object must declare an addition"));
        }
        if archive.len() > record.changes.len()
            || !archive
                .iter()
                .zip(&record.changes)
                .all(|(stored, declared)| stored.change == *declared)
        {
            return Err(invalid(
                &id,
                "the declarations rewrite, omit or downgrade an archived revision",
            ));
        }
        for (index, (revision, successor)) in archive
            .iter()
            .zip(record.changes.iter().skip(1))
            .enumerate()
        {
            // Independently committed prefix entries have already been checked. An
            // intermediate introduced together with its successor must carry the
            // owner's explicit binding: only the current shape can be recompiled.
            match &successor.previous_descriptor_sha256 {
                Some(digest) if digest != &revision.descriptor_sha256 => {
                    return Err(invalid(
                        &id,
                        "compiled owner's predecessor digest does not match archived revision",
                    ));
                }
                None if index >= base.len() && anchor == Anchor::Source => {
                    return Err(invalid(
                        &id,
                        "new intermediate version needs its digest on the successor's source declaration",
                    ));
                }
                _ => {}
            }
        }
        let missing = record.changes.len() - archive.len();
        let revision = Revision::compiled(record, current)?;
        let mut history = archive.to_vec();
        match missing {
            0 if history.last() != Some(&revision) => {
                return Err(invalid(
                    &id,
                    "compiled shape or metadata changed without a new revision",
                ));
            }
            0 => {}
            1 => history.push(revision),
            _ => {
                return Err(invalid(
                    &id,
                    "missing intermediate compiled descriptor; update the registry at each revision",
                ));
            }
        }
        if objects
            .insert(
                id.clone(),
                Object {
                    id: id.clone(),
                    history,
                },
            )
            .is_some()
        {
            return Err(invalid(&id, "duplicate ID in compiled registry"));
        }
    }
    for id in trusted.keys().chain(staged.keys()) {
        if !objects.contains_key(*id) {
            return Err(invalid(
                id,
                "type disappeared; declare an explicit retirement or rename",
            ));
        }
    }
    let snapshot = Snapshot {
        schema_version: 1,
        objects: objects.into_values().collect(),
    };
    snapshot.validate()?;
    Ok(snapshot)
}

fn io_error(action: &'static str, path: &Path, source: io::Error) -> Error {
    Error::Io {
        action,
        path: path.display().to_string(),
        source,
    }
}

pub(super) fn synchronize(
    registry: Registry,
    anchor: Anchor,
    previous: Option<&Path>,
    snapshot: &Path,
    update: bool,
) -> Result<(), Error> {
    if anchor == Anchor::Released && (update || previous.is_none()) {
        return Err(invalid(
            "release check",
            "requires a trusted prior release and cannot update",
        ));
    }
    let old = previous
        .map(|path| {
            let bytes = fs::read(path).map_err(|e| io_error("read trusted snapshot", path, e))?;
            Snapshot::parse(&bytes, path)
        })
        .transpose()?;
    let existing = match fs::read(snapshot) {
        Ok(bytes) => Some(bytes),
        Err(e) if update && e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(io_error("read snapshot", snapshot, e)),
    };
    let checked = existing
        .as_deref()
        .map(|bytes| Snapshot::parse(bytes, snapshot))
        .transpose()?;
    let bytes = merge(registry, anchor, old.as_ref(), checked.as_ref())?.canonical_bytes()?;
    if existing.as_ref() == Some(&bytes) {
        return Ok(());
    }
    if !update {
        return Err(invalid(
            &snapshot.display().to_string(),
            "stale or noncanonical; run update",
        ));
    }
    let directory = snapshot
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary =
        NamedTempFile::new_in(directory).map_err(|e| io_error("stage snapshot", snapshot, e))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|e| io_error("stage snapshot", snapshot, e))?;
    temporary
        .persist(snapshot)
        .map_err(|e| io_error("publish snapshot", snapshot, e.error))?;
    Ok(())
}
