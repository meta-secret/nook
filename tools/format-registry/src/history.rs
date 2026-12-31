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
use snapshot::Snapshot;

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
    fn previous(&self) -> BTreeMap<&'a str, &'a [Revision]> {
        match self {
            Self::Source {
                prefix: SourcePrefix::Bootstrap,
                ..
            } => BTreeMap::new(),
            Self::Source {
                prefix: SourcePrefix::Previous(previous),
                ..
            } => previous.index(),
            Self::Release { previous, .. } => previous.index(),
        }
    }

    fn staged(&self) -> BTreeMap<&'a str, &'a [Revision]> {
        match self {
            Self::Source {
                proposed: Proposal::Stored(snapshot),
                ..
            }
            | Self::Release {
                proposed: snapshot, ..
            } => snapshot.index(),
            Self::Source {
                proposed: Proposal::Unwritten,
                ..
            } => BTreeMap::new(),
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

fn text_present(text: &str) -> bool {
    !text.is_empty() && text.trim() == text
}

struct Declarations<'a> {
    id: &'a str,
    changes: &'a [TypeChange],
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
        let Some((first, remaining)) = changes.split_first() else {
            return Err(HistoryError::MissingHistory(id.to_owned()));
        };
        if !text_present(id) {
            return Err(HistoryError::MissingHistory(id.to_owned()));
        }
        let mut prior: Option<&TypeChange> = None;
        for change in changes {
            if !text_present(&change.summary) {
                return Err(HistoryError::MissingSummary(id.to_owned()));
            }
            if change.previous_version.as_ref() != prior.map(|old| &old.version) {
                return Err(HistoryError::WrongPredecessor(id.to_owned()));
            }
            if let Some(digest) = &change.previous_descriptor_sha256
                && (prior.is_none()
                    || digest.len() != 64
                    || !digest
                        .bytes()
                        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
            {
                return Err(HistoryError::MalformedPredecessorDigest(id.to_owned()));
            }
            if let Some(old) = prior {
                if matches!(old.operation, ChangeOperation::Retired) {
                    return Err(HistoryError::RevivedId(id.to_owned()));
                }
                if !change.version.cmp_precedence(&old.version).is_gt() {
                    return Err(HistoryError::NonIncreasingVersion(id.to_owned()));
                }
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
                    || !text_present(source)
                    || source == id)
            {
                return Err(HistoryError::InvalidRenameSource(id.to_owned()));
            }
            if let Some(target) = &change.renamed_to
                && (!matches!(change.operation, ChangeOperation::Retired)
                    || !text_present(target)
                    || target == id)
            {
                return Err(HistoryError::InvalidRenameTarget(id.to_owned()));
            }
            prior = Some(change);
        }
        Ok(Self {
            first,
            head: remaining.last().unwrap_or(first),
        })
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
            changes: &record.changes,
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
        if !text_present(&self.rust_type)
            || self.formats.iter().any(|format| !text_present(format))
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
            let record = &declared.record;
            let id = record.id.clone();
            let base = trusted.get(id.as_str()).copied().unwrap_or_default();
            let archive = match staged.get(id.as_str()) {
                Some(saved) if saved.starts_with(base) => *saved,
                Some(_) => {
                    return Err(HistoryError::RewrittenPrefix(id.to_owned()));
                }
                None if !matches!(
                    input,
                    Comparison::Source {
                        proposed: Proposal::Unwritten,
                        ..
                    }
                ) && !base.is_empty() =>
                {
                    return Err(HistoryError::OmittedObject(id.to_owned()));
                }
                None => base,
            };
            if !matches!(
                input,
                Comparison::Source {
                    prefix: SourcePrefix::Bootstrap,
                    ..
                }
            ) && base.is_empty()
                && declared.introduction != ChangeOperation::Added
            {
                return Err(HistoryError::MissingAddition(id.to_owned()));
            }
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
                match archive.iter().find(|entry| entry.change.version == version) {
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
            let revision = Revision::try_from(declared)?;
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
                return Err(HistoryError::DuplicateRegistration(id.to_owned()));
            }
        }
        for id in trusted.keys().chain(staged.keys()) {
            if !objects.contains_key(*id) {
                return Err(HistoryError::DisappearedObject((*id).to_owned()));
            }
        }
        Snapshot::try_from(objects.into_values().collect::<Vec<_>>())
    }
}

#[cfg(test)]
mod tests {
    use std::{error::Error as StdError, fs, path::Path};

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

    fn initial(types: Vec<TypeRecord>) -> Result<Snapshot, HistoryError> {
        Registry { types }.compare(Comparison::Source {
            prefix: &SourcePrefix::Bootstrap,
            proposed: Proposal::Unwritten,
        })
    }

    fn compare(
        types: Vec<TypeRecord>,
        previous: &Snapshot,
        existing: &Snapshot,
    ) -> Result<Snapshot, HistoryError> {
        Registry { types }.compare(Comparison::Source {
            prefix: &SourcePrefix::Previous(previous.clone()),
            proposed: Proposal::Stored(existing),
        })
    }

    #[test]
    fn all_registered_models_emitted_in_id_order_and_only_changed_history_grows() -> Test {
        let mut alpha = record("a", &["1.0.0"], &["Read", "Write"]);
        alpha.type_kind = TypeKind::Struct;
        alpha.formats.clear();
        alpha.wire = json!({"fields":["name"]});
        let beta = record("b", &["1.0.0"], &["One"]);
        let base = initial(vec![beta.clone(), alpha.clone()])?;
        assert_eq!(base.objects()[0].id, "a");
        assert!(base.objects()[0].history[0].formats.is_empty());
        assert_eq!(base, initial(vec![alpha.clone(), beta.clone()])?);
        let next_beta = record(
            "b",
            &["1.0.0", "2.7.0-beta.2"],
            &["One", "ArbitraryNewVariant"],
        );
        let updated = compare(vec![next_beta.clone(), alpha.clone()], &base, &base)?;
        assert_eq!(updated.objects()[0], base.objects()[0]);
        assert_eq!(updated.objects()[1].history.len(), 2);
        assert_eq!(
            updated.objects()[1].history[0],
            base.objects()[1].history[0]
        );
        assert_eq!(
            updated,
            compare(vec![alpha.clone(), next_beta], &base, &updated)?
        );
        Ok(())
    }

    #[test]
    fn retained_reader_after_retired_v1_still_matches_its_writer() -> Test {
        let versions = ["1.0.0", "2.0.0", "3.0.0"];
        let first = initial(vec![record("keyring", &versions[..1], &["Retired"])])?;
        let second = record("keyring", &versions[..2], &["Supported"]);
        let base = compare(vec![second.clone()], &first, &first)?;
        let mut current = record("keyring", &versions, &["Latest"]);
        current.historical.push(crate::HistoricalPayload {
            archive_path: second.rust_type,
            type_kind: second.type_kind,
            version: nook_app_common::ObjectVersion::new(2),
            wire: second.wire,
        });
        let updated = compare(vec![current.clone()], &base, &base)?;
        current.historical[0].wire = base.objects()[0].history[0].wire.clone();
        assert!(matches!(
            compare(vec![current], &base, &updated),
            Err(HistoryError::HistoricalPayloadMismatch(id)) if id=="keyring"
        ));
        Ok(())
    }

    #[test]
    fn arbitrary_persisted_shape_changes_cannot_reuse_a_version() -> Test {
        let original = record("event", &["1.2.0"], &["Pin"]);
        let base = initial(vec![original.clone()])?;
        for altered in [
            json!({"variants":["Pin","Passkey"]}),
            json!({"variants":[]}),
            json!({"variants":["Credential"]}),
            json!({"tag":"kind","variants":["Pin"]}),
            json!({"variants":[{"Pin":{"wrapped":"bytes"}}]}),
        ] {
            let mut next = original.clone();
            next.wire = altered;
            assert!(
                matches!(compare(vec![next], &base, &base), Err(HistoryError::UnversionedChange(id)) if id=="event")
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_missing_reused_downgraded_versions_and_nonmonotonic_semver() -> Test {
        let original = record("id", &["2.0.0-rc.2"], &["A"]);
        let base = initial(vec![original.clone()])?;
        for invalid_version in ["1.99.99", "2.0.0-rc.1", "2.0.0-rc.2+build"] {
            let invalid = record("id", &["2.0.0-rc.2", invalid_version], &["B"]);
            assert!(compare(vec![invalid], &base, &base).is_err());
        }
        let stable = record("id", &["2.0.0-rc.2", "2.0.0"], &["A", "B"]);
        assert!(compare(vec![stable.clone()], &base, &base).is_ok());
        let mut missing = stable.clone();
        missing.changes[1].previous_version = None;
        assert!(compare(vec![missing], &base, &base).is_err());
        let mut mismatched = stable;
        mismatched.version = semver::Version::new(2, 1, 0);
        assert!(compare(vec![mismatched], &base, &base).is_err());
        assert!(compare(vec![], &base, &base).is_err());
        assert!(compare(vec![original.clone(), original], &base, &base).is_err());
        Ok(())
    }

    #[test]
    fn preserves_unbounded_history_and_requires_attested_intermediate_shapes() -> Test {
        let mut declaration = record("id", &["1.0.0"], &["A"]);
        let base = initial(vec![declaration.clone()])?;
        let mut proposed = base.clone();
        for major in 2..=6 {
            let previous_digest = proposed.objects()[0]
                .history
                .last()
                .ok_or("missing previous history")?
                .descriptor_sha256
                .clone();
            let old = declaration
                .changes
                .last()
                .ok_or("missing previous declaration")?
                .version
                .clone();
            let new = semver::Version::new(major, 0, 0);
            declaration.version = new.clone();
            let change = serde_json::from_value(json!({
                "version":new, "previousVersion":old,"operation":"changed","summary":format!("Change {major}"),
                "previousDescriptorSha256":previous_digest, "details":[]
            }))?;
            declaration.changes.push(change);
            declaration.wire = json!({"fields": [format!("field{major}")]});
            proposed = compare(vec![declaration.clone()], &base, &proposed)?;
        }
        assert_eq!(proposed.objects()[0].history.len(), 6);
        assert_eq!(
            proposed,
            compare(vec![declaration.clone()], &base, &proposed)?
        );
        assert!(compare(vec![declaration.clone()], &base, &base).is_err());
        let mut fabricated = proposed.objects().to_vec();
        let intermediate = &mut fabricated[0].history[2];
        intermediate.wire = json!({"fields":["not-the-stored-shape"]});
        intermediate.descriptor_sha256 = intermediate.digest("id")?;
        assert!(compare(vec![declaration], &base, &Snapshot::try_from(fabricated)?).is_err());
        Ok(())
    }

    #[test]
    fn public_release_checks_reviewed_intermediate_commits_without_a_second_source_binding() -> Test
    {
        let base = initial(vec![record("id", &["1.0.0"], &["A"])])?;
        let second = record("id", &["1.0.0", "2.0.0"], &["A", "B"]);
        let reviewed = compare(vec![second], &base, &base)?;
        let third = record("id", &["1.0.0", "2.0.0", "3.0.0"], &["B"]);
        let final_state = compare(vec![third.clone()], &reviewed, &reviewed)?;
        assert!(compare(vec![third.clone()], &base, &final_state).is_err());
        assert_eq!(
            final_state,
            Registry { types: vec![third] }.compare(Comparison::Release {
                previous: &base,
                proposed: &final_state
            })?
        );
        Ok(())
    }

    #[test]
    fn type_retirements_and_renames_need_permanent_reciprocal_tombstones() -> Test {
        let original = record("old", &["1.0.0"], &["A"]);
        let base = initial(vec![original.clone()])?;
        let mut replacement = record("new", &["1.0.0"], &["A"]);
        assert!(compare(vec![original, replacement.clone()], &base, &base).is_err());
        replacement.changes[0].operation = ChangeOperation::Added;
        replacement.changes[0].renamed_from = Some("old".into());
        assert!(compare(vec![replacement.clone()], &base, &base).is_err());
        let mut tombstone = record("old", &["1.0.0", "2.0.0"], &[]);
        tombstone.changes[1].operation = ChangeOperation::Retired;
        tombstone.changes[1].renamed_to = Some("new".into());
        tombstone.wire = Value::Null;
        let next = compare(vec![replacement.clone(), tombstone.clone()], &base, &base)?;
        assert_eq!(next.objects().len(), 2);
        assert!(compare(vec![replacement.clone()], &next, &next).is_err());
        tombstone.changes[1].renamed_to = None;
        assert!(compare(vec![replacement, tombstone], &base, &base).is_err());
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
            HistoryPlan::Update(SourceBase::Previous(absent.clone()))
                .synchronize(ArchiveRequest {
                    registry: Registry {
                        types: vec![current.clone()]
                    },
                    snapshot: &destination
                })
                .is_err()
        );
        assert!(!destination.exists());
        fs::write(&absent, br#"{"schemaVersion":2,"objects":[]}"#)?;
        assert!(
            HistoryPlan::Update(SourceBase::Previous(absent.clone()))
                .synchronize(ArchiveRequest {
                    registry: Registry {
                        types: vec![current]
                    },
                    snapshot: &destination
                })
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
        HistoryPlan::Update(SourceBase::Bootstrap).synchronize(ArchiveRequest {
            registry: Registry {
                types: vec![current.clone()],
            },
            snapshot: &old_file,
        })?;
        let bytes = fs::read(&old_file)?;
        fs::write(&destination, &bytes)?;
        let run = |entry, plan: HistoryPlan| {
            plan.synchronize(ArchiveRequest {
                registry: Registry { types: vec![entry] },
                snapshot: &destination,
            })
        };
        let check = || HistoryPlan::Check(SourceBase::Previous(old_file.clone()));
        let update = || HistoryPlan::Update(SourceBase::Previous(old_file.clone()));
        let mut changed_without_bump = current.clone();
        changed_without_bump.wire = json!({"renamed":true});
        for plan in [check(), update()] {
            assert!(run(changed_without_bump.clone(), plan).is_err());
            assert_eq!(fs::read(&destination)?, bytes);
        }
        let valid = record("id", &["1.0.0", "1.1.0"], &["A", "B"]);
        assert!(run(valid.clone(), check()).is_err());
        run(valid.clone(), update())?;
        let updated_bytes = fs::read(&destination)?;
        run(valid.clone(), check())?;
        run(valid.clone(), update())?;
        assert_eq!(fs::read(&destination)?, updated_bytes);
        let mut corrupt = Snapshot::parse(&updated_bytes, &destination)?
            .objects()
            .to_vec();
        let old = &mut corrupt[0].history[0];
        old.wire = json!({"rewritten":"prior"});
        old.descriptor_sha256 = old.digest("id")?;
        let mut malformed = serde_json::to_vec_pretty(&Snapshot::try_from(corrupt)?)?;
        malformed.push(b'\n');
        fs::write(&destination, &malformed)?;
        assert!(run(valid, update()).is_err());
        assert_eq!(fs::read(&destination)?, malformed);
        Ok(())
    }

    #[test]
    fn reordered_source_wire_object_keys_do_not_change_canonical_history_bytes() -> Test {
        let mut model = record("id", &["1.0.0"], &["A"]);
        model.wire = json!({"tags": {"a": 1,"z": 2}});
        let snapshot = initial(vec![model])?;
        let bytes = publication::CanonicalSnapshot::try_from(&snapshot)?;
        let canonical = serde_json::to_string(&snapshot)?;
        let reordered = canonical.replace(r#"{"a":1,"z":2}"#, r#"{"z":2,"a":1}"#);
        assert_ne!(
            reordered, canonical,
            "fixture should reorder nested map keys"
        );
        let checked = Snapshot::parse(reordered.as_bytes(), Path::new("history.json"))?;
        assert_eq!(publication::CanonicalSnapshot::try_from(&checked)?, bytes);
        Ok(())
    }

    #[test]
    fn malformed_owning_declarations_leave_the_existing_snapshot_intact() -> Test {
        let directory = TempDir::new()?;
        let trusted = directory.path().join("trusted.json");
        let destination = directory.path().join("proposed.json");
        let v1 = record("event", &["1.0.0"], &["A"]);
        HistoryPlan::Update(SourceBase::Bootstrap).synchronize(ArchiveRequest {
            registry: Registry { types: vec![v1] },
            snapshot: &trusted,
        })?;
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
            let result = HistoryPlan::Update(SourceBase::Previous(trusted.clone())).synchronize(
                ArchiveRequest {
                    registry: Registry { types: vec![entry] },
                    snapshot: &destination,
                },
            );
            assert!(result.is_err());
            assert_eq!(fs::read(&destination)?, original_bytes);
        }
        Ok(())
    }

    #[test]
    fn mismatched_retirement_shape_and_revival_require_a_new_id() -> Test {
        let v1 = record("stable", &["1.0.0"], &["A"]);
        let base = initial(vec![v1])?;
        let mut retired = record("stable", &["1.0.0", "2.0.0"], &["A"]);
        retired.changes[1].operation = ChangeOperation::Retired;
        assert!(compare(vec![retired.clone()], &base, &base).is_err());
        retired.wire = Value::Null;
        let after = compare(vec![retired.clone()], &base, &base)?;
        let mut revived = record("stable", &["1.0.0", "2.0.0", "3.0.0"], &["C"]);
        revived.changes[1] = retired.changes[1].clone();
        assert!(compare(vec![revived], &after, &after).is_err());
        Ok(())
    }

    #[test]
    fn forged_digest_and_wrong_wire_shape_cannot_be_used_as_a_trusted_prefix() -> Test {
        let mut original = record("original", &["1.2.3"], &["A", "B"]);
        let base = initial(vec![original.clone()])?;
        let mut tampered = serde_json::to_value(&base)?;
        tampered["objects"][0]["history"][0]["wire"] = json!({"variants": ["B", "A"]});
        assert!(
            Snapshot::parse(&serde_json::to_vec(&tampered)?, Path::new("history.json")).is_err()
        );
        let mut repeated = serde_json::to_value(&base)?;
        repeated["objects"] = json!([base.objects()[0], base.objects()[0]]);
        assert!(
            Snapshot::parse(&serde_json::to_vec(&repeated)?, Path::new("history.json")).is_err()
        );
        original.wire = Value::Null;
        assert!(initial(vec![original]).is_err());
        Ok(())
    }
}
