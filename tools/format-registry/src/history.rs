//! The checked-in history archives actual descriptors. A new descriptor can only
//! be obtained from today's compiled model. Never substitute it for a missing
//! intermediate version, or overwrite a descriptor already in the trusted prefix.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use nook_format_registry::{ChangeOperation, Registry, TypeChange, TypeKind, TypeRecord};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use thiserror::Error;

#[cfg(test)]
mod edges;
mod strict_json;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Anchor {
    Source,
    /// The release command reads history already reviewed in the pinned source.
    Released,
}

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
    #[error("{path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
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
        if let Some(digest) = &change.previous_descriptor_sha256
            && (prior.is_none()
                || digest.len() != 64
                || !digest
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
        {
            return Err(invalid(id, "invalid previous descriptor SHA-256"));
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
        if let Some(source) = &change.renamed_from
            && (!matches!(change.operation, ChangeOperation::Added)
                || !text_present(source)
                || source == id)
        {
            return Err(invalid(
                id,
                "renamedFrom belongs on an addition with a different source ID",
            ));
        }
        if let Some(target) = &change.renamed_to
            && (!matches!(change.operation, ChangeOperation::Retired)
                || !text_present(target)
                || target == id)
        {
            return Err(invalid(
                id,
                "renamedTo belongs on a retirement with a different target ID",
            ));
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
        } else if !self.wire.is_object() {
            return Err(invalid(
                id,
                "an active type requires its compiled wire descriptor",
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
            if let Some(source) = &first.renamed_from
                && all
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
            if let Some(target) = &last.renamed_to
                && all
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
        let parse_error = |source| Error::Parse {
            path: path.to_owned(),
            source,
        };
        let value = strict_json::parse(bytes).map_err(parse_error)?;
        let mut history: Self = serde_json::from_value(value.clone()).map_err(parse_error)?;
        // Flattened authored change records must not discard unknown fields.
        if serde_json::to_value(&history)? != value {
            return Err(invalid(
                &path.display().to_string(),
                "unknown or noncanonical fields in history",
            ));
        }
        // Product dependencies enable serde_json's preserve_order. Canonicalize
        // every archived wire map as well as the newly compiled descriptor.
        for object in &mut history.objects {
            for revision in &mut object.history {
                revision.wire.sort_all_objects();
            }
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
        // An archived writer can outlive its decoder. Compare every live
        // historical payload with its own writer, independent of position.
        for payload in &record.historical {
            let version = payload.archive_version();
            match archive.iter().find(|entry| entry.change.version == version) {
                Some(stored)
                    if stored.rust_type == payload.archive_path
                        && stored.type_kind == payload.type_kind
                        && stored.wire == payload.wire => {}
                _ => {
                    return Err(invalid(
                        &id,
                        "historical payload differs from its archived writer",
                    ));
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

#[cfg(test)]
mod tests {
    use std::error::Error as StdError;

    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    type Test = Result<(), Box<dyn StdError>>;

    fn record(id: &str, versions: &[&str], variants: &[&str]) -> TypeRecord {
        let mut changes = Vec::new();
        let mut prior = None;
        for &version in versions {
            changes.push(json!({
            "operation": if prior.is_none() { "baseline" } else { "changed" },
            "version": version, "previousVersion": prior, "summary": format!("Shape at {version}"),
            "details": []
        }));
            prior = Some(version);
        }
        serde_json::from_value(json!({
            "id": id, "typeKind": "enum", "rustType": format!("model::{id}"), "formats":["vault"],
            "version": prior, "wire": {"variants": variants}, "changes": changes
        }))
        .expect("valid fixture")
    }

    fn registry(types: Vec<TypeRecord>) -> Registry {
        Registry {
            manifest_version: 1,
            types,
        }
    }

    fn initial(types: Vec<TypeRecord>) -> Snapshot {
        merge(registry(types), Anchor::Source, None, None).expect("valid baseline fixture")
    }

    fn compare(
        types: Vec<TypeRecord>,
        previous: &Snapshot,
        existing: Option<&Snapshot>,
    ) -> Result<Snapshot, Error> {
        merge(registry(types), Anchor::Source, Some(previous), existing)
    }

    #[test]
    fn all_registered_models_emitted_in_id_order_and_only_changed_history_grows() -> Test {
        let mut alpha = record("a", &["1.0.0"], &["Read", "Write"]);
        alpha.type_kind = TypeKind::Struct;
        alpha.wire = json!({"fields":["name"]});
        let beta = record("b", &["1.0.0"], &["One"]);
        let base = initial(vec![beta.clone(), alpha.clone()]);
        assert_eq!(base.objects[0].id, "a");
        assert_eq!(base, initial(vec![alpha.clone(), beta.clone()]));
        let next_beta = record(
            "b",
            &["1.0.0", "2.7.0-beta.2"],
            &["One", "ArbitraryNewVariant"],
        );
        let updated = compare(vec![next_beta.clone(), alpha.clone()], &base, Some(&base))?;
        assert_eq!(updated.objects[0], base.objects[0]);
        assert_eq!(updated.objects[1].history.len(), 2);
        assert_eq!(updated.objects[1].history[0], base.objects[1].history[0]);
        assert_eq!(
            updated,
            compare(vec![alpha.clone(), next_beta], &base, Some(&updated))?
        );
        let mut changed_same_version = beta;
        changed_same_version.wire = json!({"variants":["RemovedOrRenamed"]});
        assert!(compare(vec![alpha, changed_same_version], &base, Some(&base)).is_err());
        Ok(())
    }

    #[test]
    fn historical_reader_payload_cannot_drift_from_its_archived_writer() -> Test {
        let original = record("event", &["1.0.0"], &["Original"]);
        let base = initial(vec![original.clone()]);
        let mut current = record("event", &["1.0.0", "2.0.0"], &["New"]);
        current
            .historical
            .push(nook_format_registry::HistoricalPayload {
                archive_path: original.rust_type,
                type_kind: original.type_kind,
                version: nook_app_common::ObjectVersion::new(1),
                wire: original.wire,
            });
        let updated = compare(vec![current.clone()], &base, Some(&base))?;
        current.historical[0].wire = json!({"variants":["Wrong"]});
        let error = compare(vec![current], &base, Some(&updated)).unwrap_err();
        assert!(error.to_string().contains("historical payload"));
        Ok(())
    }

    #[test]
    fn retained_reader_after_retired_v1_still_matches_its_writer() -> Test {
        let versions = ["1.0.0", "2.0.0", "3.0.0"];
        let first = initial(vec![record("keyring", &versions[..1], &["Retired"])]);
        let second = record("keyring", &versions[..2], &["Supported"]);
        let base = compare(vec![second.clone()], &first, Some(&first))?;
        let mut current = record("keyring", &versions, &["Latest"]);
        current
            .historical
            .push(nook_format_registry::HistoricalPayload {
                archive_path: second.rust_type,
                type_kind: second.type_kind,
                version: nook_app_common::ObjectVersion::new(2),
                wire: second.wire,
            });
        let updated = compare(vec![current.clone()], &base, Some(&base))?;
        current.historical[0].wire = base.objects[0].history[0].wire.clone();
        assert!(compare(vec![current], &base, Some(&updated)).is_err());
        Ok(())
    }

    #[test]
    fn arbitrary_persisted_shape_changes_cannot_reuse_a_version() {
        let original = record("event", &["1.2.0"], &["Pin"]);
        let base = initial(vec![original.clone()]);
        for altered in [
            json!({"variants":["Pin","Passkey"]}),
            json!({"variants":[]}),
            json!({"variants":["Credential"]}),
            json!({"tag":"kind","variants":["Pin"]}),
            json!({"variants":[{"Pin":{"wrapped":"bytes"}}]}),
        ] {
            let mut next = original.clone();
            next.wire = altered;
            assert!(compare(vec![next], &base, Some(&base)).is_err());
        }
    }

    #[test]
    fn rejects_missing_reused_downgraded_versions_and_nonmonotonic_semver() {
        let original = record("id", &["2.0.0-rc.2"], &["A"]);
        let base = initial(vec![original.clone()]);
        for invalid_version in ["1.99.99", "2.0.0-rc.1", "2.0.0-rc.2+build"] {
            let invalid = record("id", &["2.0.0-rc.2", invalid_version], &["B"]);
            assert!(compare(vec![invalid], &base, Some(&base)).is_err());
        }
        let stable = record("id", &["2.0.0-rc.2", "2.0.0"], &["A", "B"]);
        assert!(compare(vec![stable.clone()], &base, Some(&base)).is_ok());
        let mut missing = stable.clone();
        missing.changes[1].previous_version = None;
        assert!(compare(vec![missing], &base, Some(&base)).is_err());
        let mut mismatched = stable;
        mismatched.version = semver::Version::new(2, 1, 0);
        assert!(compare(vec![mismatched], &base, Some(&base)).is_err());
        assert!(compare(vec![], &base, Some(&base)).is_err());
        assert!(compare(vec![original.clone(), original], &base, Some(&base)).is_err());
    }

    #[test]
    fn preserves_unbounded_history_and_requires_attested_intermediate_shapes() -> Test {
        let mut declaration = record("id", &["1.0.0"], &["A"]);
        let base = initial(vec![declaration.clone()]);
        let mut proposed = base.clone();
        for major in 2..=6 {
            let previous_digest = proposed.objects[0]
                .history
                .last()
                .unwrap()
                .descriptor_sha256
                .clone();
            let old = declaration.changes.last().unwrap().version.clone();
            let new = semver::Version::new(major, 0, 0);
            declaration.version = new.clone();
            let change = serde_json::from_value(json!({
                "version":new, "previousVersion":old,"operation":"changed","summary":format!("Change {major}"),
                "previousDescriptorSha256":previous_digest, "details":[]
            }))?;
            declaration.changes.push(change);
            declaration.wire = json!({"fields": [format!("field{major}")]});
            proposed = compare(vec![declaration.clone()], &base, Some(&proposed))?;
        }
        assert_eq!(proposed.objects[0].history.len(), 6);
        assert_eq!(
            proposed,
            compare(vec![declaration.clone()], &base, Some(&proposed))?
        );
        assert!(compare(vec![declaration.clone()], &base, Some(&base)).is_err());
        let mut fabricated = proposed;
        let intermediate = &mut fabricated.objects[0].history[2];
        intermediate.wire = json!({"fields":["not-the-stored-shape"]});
        intermediate.descriptor_sha256 = intermediate.digest("id")?;
        assert!(compare(vec![declaration], &base, Some(&fabricated)).is_err());
        Ok(())
    }

    #[test]
    fn public_release_checks_reviewed_intermediate_commits_without_a_second_source_binding() -> Test
    {
        let base = initial(vec![record("id", &["1.0.0"], &["A"])]);
        let second = record("id", &["1.0.0", "2.0.0"], &["A", "B"]);
        let reviewed = compare(vec![second], &base, Some(&base))?;
        let third = record("id", &["1.0.0", "2.0.0", "3.0.0"], &["B"]);
        let final_state = compare(vec![third.clone()], &reviewed, Some(&reviewed))?;
        assert!(compare(vec![third.clone()], &base, Some(&final_state)).is_err());
        assert_eq!(
            final_state,
            merge(
                registry(vec![third]),
                Anchor::Released,
                Some(&base),
                Some(&final_state)
            )?
        );
        Ok(())
    }

    #[test]
    fn type_retirements_and_renames_need_permanent_reciprocal_tombstones() -> Test {
        let original = record("old", &["1.0.0"], &["A"]);
        let base = initial(vec![original.clone()]);
        let mut replacement = record("new", &["1.0.0"], &["A"]);
        assert!(compare(vec![original, replacement.clone()], &base, Some(&base)).is_err());
        replacement.changes[0].operation = ChangeOperation::Added;
        replacement.changes[0].renamed_from = Some("old".into());
        assert!(compare(vec![replacement.clone()], &base, Some(&base)).is_err());
        let mut tombstone = record("old", &["1.0.0", "2.0.0"], &[]);
        tombstone.changes[1].operation = ChangeOperation::Retired;
        tombstone.changes[1].renamed_to = Some("new".into());
        tombstone.wire = Value::Null;
        let next = compare(
            vec![replacement.clone(), tombstone.clone()],
            &base,
            Some(&base),
        )?;
        assert_eq!(next.objects.len(), 2);
        assert!(compare(vec![replacement.clone()], &next, Some(&next)).is_err());
        tombstone.changes[1].renamed_to = None;
        assert!(compare(vec![replacement, tombstone], &base, Some(&base)).is_err());
        Ok(())
    }

    #[test]
    fn syntax_and_unsupported_manifest_errors_are_distinct_from_initial_bootstrap() -> Test {
        assert!(strict_json::parse(br#"{"wire":{"x":1,"x":2}}"#).is_err());
        let dir = TempDir::new()?;
        let absent = dir.path().join("missing-previous");
        let destination = dir.path().join("history.json");
        let current = record("id", &["1.0.0"], &["A"]);
        assert!(
            synchronize(
                registry(vec![current.clone()]),
                Anchor::Source,
                Some(&absent),
                &destination,
                true
            )
            .is_err()
        );
        assert!(!destination.exists());
        fs::write(&absent, br#"{"schemaVersion":2,"objects":[]}"#)?;
        assert!(
            synchronize(
                registry(vec![current]),
                Anchor::Source,
                Some(&absent),
                &destination,
                true
            )
            .is_err()
        );
        assert!(!destination.exists());
        Ok(())
    }

    #[test]
    fn invalid_update_never_changes_destination_and_repeated_updates_are_byte_identical() -> Test {
        let temp = TempDir::new()?;
        let old_file = temp.path().join("base");
        let destination = temp.path().join("current");
        let current = record("id", &["1.0.0"], &["A"]);
        synchronize(
            registry(vec![current.clone()]),
            Anchor::Source,
            None,
            &old_file,
            true,
        )?;
        let bytes = fs::read(&old_file)?;
        fs::write(&destination, &bytes)?;
        let run = |entry, update| {
            synchronize(
                registry(vec![entry]),
                Anchor::Source,
                Some(&old_file),
                &destination,
                update,
            )
        };
        let mut changed_without_bump = current.clone();
        changed_without_bump.wire = json!({"renamed":true});
        for update in [false, true] {
            assert!(run(changed_without_bump.clone(), update).is_err());
            assert_eq!(fs::read(&destination)?, bytes);
        }
        let valid = record("id", &["1.0.0", "1.1.0"], &["A", "B"]);
        assert!(run(valid.clone(), false).is_err());
        run(valid.clone(), true)?;
        let updated_bytes = fs::read(&destination)?;
        run(valid.clone(), false)?;
        run(valid.clone(), true)?;
        assert_eq!(fs::read(&destination)?, updated_bytes);
        let mut corrupt = Snapshot::parse(&updated_bytes, &destination)?;
        let old = &mut corrupt.objects[0].history[0];
        old.wire = json!({"rewritten":"prior"});
        old.descriptor_sha256 = old.digest("id")?;
        let malformed = corrupt.canonical_bytes()?;
        fs::write(&destination, &malformed)?;
        assert!(run(valid, true).is_err());
        assert_eq!(fs::read(&destination)?, malformed);
        Ok(())
    }

    #[test]
    fn explicitly_registered_unused_types_are_reported_without_inventing_a_format() -> Test {
        let mut standalone = record("unused-state", &["1.0.0"], &["Unreferenced"]);
        standalone.formats.clear();
        let expected = merge(registry(vec![standalone]), Anchor::Source, None, None)?;
        assert!(expected.objects[0].history[0].formats.is_empty());
        Ok(())
    }

    #[test]
    fn reordered_source_wire_object_keys_do_not_change_canonical_history_bytes() -> Test {
        let mut model = record("id", &["1.0.0"], &["A"]);
        model.wire = json!({"tags": {"a": 1,"z": 2}});
        let snapshot = initial(vec![model]);
        let bytes = snapshot.canonical_bytes()?;
        let canonical = serde_json::to_string(&snapshot)?;
        let reordered = canonical.replace(r#"{"a":1,"z":2}"#, r#"{"z":2,"a":1}"#);
        assert_ne!(
            reordered, canonical,
            "fixture should reorder nested map keys"
        );
        let checked = Snapshot::parse(reordered.as_bytes(), Path::new("history.json"))?;
        assert_eq!(checked.canonical_bytes()?, bytes);
        Ok(())
    }

    #[test]
    fn malformed_owning_declarations_leave_the_existing_snapshot_intact() -> Test {
        let directory = TempDir::new()?;
        let trusted = directory.path().join("trusted.json");
        let destination = directory.path().join("proposed.json");
        let v1 = record("event", &["1.0.0"], &["A"]);
        synchronize(registry(vec![v1]), Anchor::Source, None, &trusted, true)?;
        let original_bytes = fs::read(&trusted)?;
        fs::write(&destination, &original_bytes)?;
        let v2 = record("event", &["1.0.0", "2.0.0"], &["B"]);
        let valid = &v2.changes[1];
        for malformed in [
            TypeChange {
                summary: String::new(),
                ..valid.clone()
            },
            TypeChange {
                previous_descriptor_sha256: Some("abcd".into()),
                ..valid.clone()
            },
            TypeChange {
                operation: ChangeOperation::Added,
                ..valid.clone()
            },
            TypeChange {
                renamed_from: Some("other-id".into()),
                ..valid.clone()
            },
            TypeChange {
                renamed_to: Some("event".into()),
                ..valid.clone()
            },
        ] {
            let mut entry = v2.clone();
            entry.changes[1] = malformed;
            let result = synchronize(
                registry(vec![entry]),
                Anchor::Source,
                Some(&trusted),
                &destination,
                true,
            );
            assert!(result.is_err());
            assert_eq!(fs::read(&destination)?, original_bytes);
        }
        Ok(())
    }

    #[test]
    fn mismatched_retirement_shape_and_revival_require_a_new_id() {
        let v1 = record("stable", &["1.0.0"], &["A"]);
        let base = initial(vec![v1]);
        let mut retired = record("stable", &["1.0.0", "2.0.0"], &["A"]);
        retired.changes[1].operation = ChangeOperation::Retired;
        assert!(compare(vec![retired.clone()], &base, Some(&base)).is_err());
        retired.wire = Value::Null;
        let after = compare(vec![retired.clone()], &base, Some(&base)).unwrap();
        let mut revived = record("stable", &["1.0.0", "2.0.0", "3.0.0"], &["C"]);
        revived.changes[1] = retired.changes[1].clone();
        assert!(compare(vec![revived], &after, Some(&after)).is_err());
    }

    #[test]
    fn forged_digest_and_wrong_wire_shape_cannot_be_used_as_a_trusted_prefix() -> Test {
        let mut original = record("original", &["1.2.3"], &["A", "B"]);
        let base = initial(vec![original.clone()]);
        let mut tampered = base.clone();
        tampered.objects[0].history[0].wire = json!({"variants": ["B", "A"]});
        assert!(Snapshot::parse(&tampered.canonical_bytes()?, Path::new("history.json")).is_err());
        let mut repeated = base.clone();
        repeated.objects.push(base.objects[0].clone());
        assert!(Snapshot::parse(&repeated.canonical_bytes()?, Path::new("history.json")).is_err());
        original.wire = Value::Null;
        assert!(merge(registry(vec![original]), Anchor::Source, None, None).is_err());
        Ok(())
    }
}
