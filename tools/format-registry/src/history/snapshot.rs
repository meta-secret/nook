//! Read and validate the complete archive, including lineage across object IDs.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use serde::{Deserialize, Serialize};

use super::{CheckedChanges, Declarations, HistoryError, Object, strict_json};

// Only this transport record may be deserialized. Snapshot is created after
// schema, digest, declaration and rename-lineage validation.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SnapshotFile {
    schema_version: u32,
    objects: Vec<Object>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Snapshot {
    schema_version: u32,
    objects: Vec<Object>,
}

#[derive(Default)]
pub(super) struct SnapshotIndex<'a> {
    objects: BTreeMap<&'a str, &'a Object>,
}

pub(super) enum Archived<'a> {
    Present(&'a Object),
    Absent,
}

impl<'a> From<&'a Snapshot> for SnapshotIndex<'a> {
    fn from(snapshot: &'a Snapshot) -> Self {
        Self {
            objects: snapshot
                .objects
                .iter()
                .map(|object| (object.id.as_str(), object))
                .collect(),
        }
    }
}

impl SnapshotIndex<'_> {
    pub(super) fn find(&self, id: &str) -> Archived<'_> {
        match self.objects.get(id) {
            Some(object) => Archived::Present(object),
            None => Archived::Absent,
        }
    }

    pub(super) fn check_retention(
        &self,
        current: &BTreeMap<String, Object>,
    ) -> Result<(), HistoryError> {
        for object in self.objects.values() {
            if !current.contains_key(&object.id) {
                return Err(HistoryError::DisappearedObject(object.id.clone()));
            }
        }
        Ok(())
    }
}

impl TryFrom<Vec<Object>> for Snapshot {
    type Error = HistoryError;

    fn try_from(objects: Vec<Object>) -> Result<Self, HistoryError> {
        let snapshot = Self {
            schema_version: Self::VERSION,
            objects,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
}

impl Snapshot {
    const VERSION: u32 = 1;

    pub(super) fn read_previous(path: &Path) -> Result<Self, HistoryError> {
        let bytes = fs::read(path).map_err(|source| HistoryError::ReadPrevious {
            path: path.to_owned(),
            source,
        })?;
        Self::try_from(SnapshotSource {
            bytes: &bytes,
            path,
        })
    }

    fn validate(&self) -> Result<(), HistoryError> {
        if self.objects.is_empty() {
            return Err(HistoryError::UnsupportedSchema("history".to_owned()));
        }
        let mut all = BTreeMap::new();
        for obj in &self.objects {
            if all.contains_key(obj.id.as_str()) {
                return Err(HistoryError::DuplicateObject(obj.id.to_owned()));
            }
            let checked = CheckedChanges::try_from(Declarations {
                id: &obj.id,
                changes: obj
                    .history
                    .iter()
                    .map(|revision| &revision.change)
                    .collect(),
            })?;
            for revision in &obj.history {
                revision.validate(&obj.id)?;
            }
            all.insert(obj.id.as_str(), checked);
        }
        for (id, checked) in &all {
            let source = checked.first.renamed_from.as_deref();
            let reciprocal = source
                .and_then(|key| all.get(key))
                .and_then(|history| history.head.renamed_to.as_deref());
            if source.is_some() && reciprocal != Some(*id) {
                return Err(HistoryError::UnmatchedRenameSource((*id).to_owned()));
            }
            let target = checked.head.renamed_to.as_deref();
            let reciprocal = target
                .and_then(|key| all.get(key))
                .and_then(|history| history.first.renamed_from.as_deref());
            if target.is_some() && reciprocal != Some(*id) {
                return Err(HistoryError::UnmatchedRenameTarget((*id).to_owned()));
            }
        }
        // A rename is a directed chain of permanent IDs, never a cycle.
        let mut chains = RenameChains {
            all,
            complete: BTreeSet::new(),
        };
        for object in &self.objects {
            chains.check(&object.id)?;
        }
        Ok(())
    }
}

struct RenameChains<'a> {
    all: BTreeMap<&'a str, CheckedChanges<'a>>,
    complete: BTreeSet<&'a str>,
}

impl<'a> RenameChains<'a> {
    fn check(&mut self, mut id: &'a str) -> Result<(), HistoryError> {
        let mut chain = BTreeSet::new();
        while !self.complete.contains(id) {
            if !chain.insert(id) {
                return Err(HistoryError::RenameCycle(id.to_owned()));
            }
            let next = self.all.get(id).and_then(|h| h.head.renamed_to.as_deref());
            let Some(target) = next else { break };
            id = target;
        }
        self.complete.extend(chain);
        Ok(())
    }
}

pub(super) struct SnapshotSource<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) path: &'a Path,
}

impl TryFrom<SnapshotSource<'_>> for Snapshot {
    type Error = HistoryError;

    fn try_from(source: SnapshotSource<'_>) -> Result<Self, Self::Error> {
        let SnapshotSource { bytes, path } = source;
        let parse_error = |source| HistoryError::Parse {
            path: path.to_owned(),
            source,
        };
        let value = strict_json::parse(bytes).map_err(parse_error)?;
        let mut history: SnapshotFile =
            serde_json::from_value(value.clone()).map_err(parse_error)?;
        // Flattened authored change records must not discard unknown fields.
        if serde_json::to_value(&history)? != value {
            return Err(HistoryError::NoncanonicalFields(path.display().to_string()));
        }
        // Product dependencies enable serde_json's preserve_order. Canonicalize
        // every archived wire map as well as the newly compiled descriptor.
        for object in &mut history.objects {
            for revision in &mut object.history {
                revision.wire.sort_all_objects();
            }
        }
        match history.schema_version {
            Self::VERSION => Self::try_from(history.objects),
            _ => Err(HistoryError::UnsupportedSchema("history".to_owned())),
        }
    }
}

#[cfg(test)]
mod tests {
    //! Audit the exact set of approved child references in the checked release.
    //! Snapshot verification separately matches each shape to the compiler.
    use super::{BTreeSet, Path, Snapshot};
    use crate::tests::RegistryTestError;
    use serde_json::Value;

    #[derive(Default)]
    struct References {
        nested: BTreeSet<(String, String)>,
        fixed: BTreeSet<(String, String)>,
    }

    impl References {
        fn collect(mut self, source: (&str, &Value)) -> Self {
            let (owner, wire) = source;
            let mut pending = vec![wire];
            while let Some(value) = pending.pop() {
                match value {
                    Value::Object(fields) => {
                        if let Some(Value::String(id)) = fields.get("nested") {
                            assert_eq!(fields.len(), 2);
                            assert_eq!(fields["encoding"], "{version:Vn,data}");
                            self.nested.insert((owner.into(), id.clone()));
                        }
                        if let Some(Value::String(id)) = fields.get("versioned") {
                            self.fixed.insert((owner.into(), id.clone()));
                        }
                        pending.extend(fields.values());
                    }
                    Value::Array(items) => pending.extend(items),
                    _ => {}
                }
            }
            self
        }
    }

    #[test]
    fn reconciliation_begins_with_the_readable_v2_prefix() -> Result<(), RegistryTestError> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("history.json");
        let archive = Snapshot::read_previous(&path)?;
        let first = archive
            .objects
            .iter()
            .find(|entry| entry.id == "pending-identity-reconciliation")
            .and_then(|entry| entry.history.first())
            .ok_or(RegistryTestError::ReconciliationPayload)?;
        assert_eq!(first.change.version, semver::Version::new(2, 0, 0));
        assert!(first.change.previous_version.is_none());
        assert!(
            first
                .rust_type
                .ends_with("::PendingIdentityReconciliationV2")
        );
        assert_eq!(
            first.wire["envelope"]["recordKeyPrefix"],
            "pending_identity_reconciliation_v2:"
        );
        Ok(())
    }

    #[test]
    fn directory_v1_records_the_member_key_without_rewriting_the_existing_key_archive()
    -> Result<(), RegistryTestError> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("history.json");
        let archive = Snapshot::read_previous(&path)?;
        let first = |name: &str| {
            archive
                .objects
                .iter()
                .find(|entry| entry.id == name)
                .and_then(|entry| entry.history.first())
                .ok_or(RegistryTestError::FirstRevision)
        };
        let directory = first("identity-directory")?;
        assert_eq!(directory.formats, ["identityDirectory"]);
        let key = first("device-signing-public-key")?;
        assert_eq!(
            key.formats,
            ["identityEvent", "vaultEvent", "vaultProjection"]
        );
        let definitions = &directory.wire["definitions"];
        assert_eq!(
            definitions[&key.rust_type]["versioned"],
            "device-signing-public-key"
        );
        let member = &definitions["nook_auth2::auth::identity::IdentityMember"];
        let fields = member["body"]["fields"]
            .as_array()
            .ok_or(RegistryTestError::MemberFields)?;
        let signing = fields
            .iter()
            .find(|field| field["name"] == "signing_public_key")
            .ok_or(RegistryTestError::MemberKey)?;
        assert_eq!(signing["ty"]["path"], key.rust_type);
        Ok(())
    }

    #[test]
    fn every_independent_child_is_tagged_and_signed_inputs_stay_fixed()
    -> Result<(), RegistryTestError> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("history.json");
        let archive = Snapshot::read_previous(&path)?;
        let mut references = References::default();
        for entry in archive.objects {
            let current = entry
                .history
                .last()
                .ok_or(RegistryTestError::ActiveRevision)?;
            if matches!(
                entry.id.as_str(),
                "identity-event" | "stored-vault-yaml" | "local-identity-keyring"
            ) {
                let (first, tagged) = entry
                    .history
                    .split_first()
                    .ok_or(RegistryTestError::ReleasedRevision)?;
                assert_eq!(first.change.version.major, 1);
                assert!(first.wire.get("envelope").is_none());
                assert!(!tagged.is_empty());
                for revision in tagged {
                    let tag = format!("V{}", revision.change.version.major);
                    assert_eq!(
                        revision.wire["envelope"],
                        serde_json::json!({"tag":"version","content":"data","value":tag})
                    );
                }
            }
            references = references.collect((&entry.id, &current.wire));
        }
        let pairs = |entries: &[(&str, &str)]| {
            entries
                .iter()
                .map(|&(owner, child)| (owner.to_owned(), child.to_owned()))
                .collect::<BTreeSet<_>>()
        };
        assert_eq!(
            references.nested,
            pairs(&[
                ("stored-vault-yaml", "vault-name"),
                ("stored-vault-yaml", "vault-store-identity"),
                ("stored-vault-yaml", "device-mode"),
                ("stored-vault-yaml", "vault-type"),
                ("stored-vault-yaml", "replication-type"),
                ("stored-vault-yaml", "sentinel-configuration"),
                ("stored-vault-yaml", "record-type-declaration"),
                ("record-type-declaration", "secret-type"),
                ("local-identity-keyring", "wrapped-device-identity"),
                ("identity-event", "identity-provenance"),
                ("identity-provenance", "creation-rp-id"),
            ])
        );
        assert_eq!(
            references.fixed,
            pairs(&[
                // The identity_directory_v1 namespace fixes the member key scalar.
                ("identity-directory", "device-signing-public-key"),
                // These types participate in canonical signed bodies.
                ("identity-event", "device-signing-public-key"),
                ("identity-event", "identity-control-operation"),
                ("identity-control-operation", "recovery-strength"),
                ("identity-control-operation", "device-signing-public-key"),
                ("identity-control-operation", "identity-mount-target"),
                ("identity-control-operation", "member-device"),
                ("identity-mount-target", "s3-key-prefix"),
                ("vault-event", "device-signing-public-key"),
                ("vault-event", "vault-operation"),
                ("vault-operation", "secret-type"),
                ("vault-operation", "device-signing-public-key"),
                ("vault-operation", "epoch-metadata-state"),
                ("vault-operation", "epoch-vault-name"),
                ("epoch-metadata-state", "record-type-declaration"),
                // The partitioner classifies records before projection encoding.
                ("vault-meta-record", "secret-type"),
                ("vault-meta-record", "device-signing-public-key"),
            ])
        );
        Ok(())
    }
}

#[cfg(test)]
mod comparison_tests {
    use std::{fs, path::Path};

    use super::super::*;
    use super::{SnapshotFile, SnapshotSource};
    use crate::tests::RegistryTestError;
    use serde_json::json;
    use tempfile::TempDir;

    struct Model<'a> {
        id: &'a str,
        versions: &'a [&'a str],
    }

    impl<'a> Model<'a> {
        fn v1(id: &'a str) -> Self {
            Self {
                id,
                versions: &["1.0.0"],
            }
        }

        fn v2(id: &'a str) -> Self {
            Self {
                id,
                versions: &["1.0.0", "2.0.0"],
            }
        }

        fn record(self, variants: &[&str]) -> serde_json::Result<TypeRecord> {
            let Self { id, versions } = self;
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
        }
    }

    struct ArchiveFixture<'a> {
        previous: &'a Snapshot,
        existing: &'a Snapshot,
    }

    impl<'a> From<&'a Snapshot> for ArchiveFixture<'a> {
        fn from(previous: &'a Snapshot) -> Self {
            Self {
                previous,
                existing: previous,
            }
        }
    }

    impl ArchiveFixture<'_> {
        fn initial(types: Vec<TypeRecord>) -> Result<Snapshot, HistoryError> {
            Registry { types }.compare(Comparison::Source {
                prefix: &SourcePrefix::Bootstrap,
                proposed: Proposal::Unwritten,
            })
        }

        fn compare(self, types: Vec<TypeRecord>) -> Result<Snapshot, HistoryError> {
            Registry { types }.compare(Comparison::Source {
                prefix: &SourcePrefix::Previous(self.previous.clone()),
                proposed: Proposal::Stored(self.existing),
            })
        }
    }

    #[test]
    fn all_registered_models_emitted_in_id_order_and_only_changed_history_grows()
    -> Result<(), RegistryTestError> {
        let mut alpha = Model::v1("a").record(&["Read", "Write"])?;
        alpha.type_kind = TypeKind::Struct;
        alpha.formats.clear();
        alpha.wire = json!({"fields":["name"]});
        let beta = Model::v1("b").record(&["One"])?;
        let base = ArchiveFixture::initial(vec![beta.clone(), alpha.clone()])?;
        assert_eq!(base.objects[0].id, "a");
        assert!(base.objects[0].history[0].formats.is_empty());
        assert_eq!(
            base,
            ArchiveFixture::initial(vec![alpha.clone(), beta.clone()])?
        );
        let next_beta = Model {
            id: "b",
            versions: &["1.0.0", "2.7.0-beta.2"],
        }
        .record(&["One", "ArbitraryNewVariant"])?;
        let updated =
            ArchiveFixture::from(&base).compare(vec![next_beta.clone(), alpha.clone()])?;
        assert_eq!(updated.objects[0], base.objects[0]);
        assert_eq!(updated.objects[1].history.len(), 2);
        assert_eq!(updated.objects[1].history[0], base.objects[1].history[0]);
        assert_eq!(
            updated,
            ArchiveFixture {
                previous: &base,
                existing: &updated
            }
            .compare(vec![alpha.clone(), next_beta])?
        );
        Ok(())
    }

    #[test]
    fn retained_reader_after_retired_v1_still_matches_its_writer() -> Result<(), RegistryTestError>
    {
        let versions = ["1.0.0", "2.0.0", "3.0.0"];
        let first = ArchiveFixture::initial(vec![
            Model {
                id: "keyring",
                versions: &versions[..1],
            }
            .record(&["Retired"])?,
        ])?;
        let second = Model {
            id: "keyring",
            versions: &versions[..2],
        }
        .record(&["Supported"])?;
        let base = ArchiveFixture::from(&first).compare(vec![second.clone()])?;
        let mut current = Model {
            id: "keyring",
            versions: &versions,
        }
        .record(&["Latest"])?;
        current.historical.push(crate::HistoricalPayload {
            archive_path: second.rust_type,
            type_kind: second.type_kind,
            version: nook_app_common::ObjectVersion::new(2),
            wire: second.wire,
        });
        let updated = ArchiveFixture::from(&base).compare(vec![current.clone()])?;
        current.historical[0].wire = base.objects[0].history[0].wire.clone();
        assert!(matches!(
            ArchiveFixture {previous:&base, existing:&updated}.compare(vec![current]),
            Err(HistoryError::HistoricalPayloadMismatch(id)) if id=="keyring"
        ));
        Ok(())
    }

    #[test]
    fn arbitrary_persisted_shape_changes_cannot_reuse_a_version() -> Result<(), RegistryTestError> {
        let original = Model {
            id: "event",
            versions: &["1.2.0"],
        }
        .record(&["Pin"])?;
        let base = ArchiveFixture::initial(vec![original.clone()])?;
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
                matches!(ArchiveFixture::from(&base).compare(vec![next]), Err(HistoryError::UnversionedChange(id)) if id=="event")
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_missing_reused_downgraded_versions_and_nonmonotonic_semver()
    -> Result<(), RegistryTestError> {
        let original = Model {
            id: "id",
            versions: &["2.0.0-rc.2"],
        }
        .record(&["A"])?;
        let base = ArchiveFixture::initial(vec![original.clone()])?;
        for invalid_version in ["1.99.99", "2.0.0-rc.1", "2.0.0-rc.2+build"] {
            let invalid = Model {
                id: "id",
                versions: &["2.0.0-rc.2", invalid_version],
            }
            .record(&["B"])?;
            assert!(ArchiveFixture::from(&base).compare(vec![invalid]).is_err());
        }
        let stable = Model {
            id: "id",
            versions: &["2.0.0-rc.2", "2.0.0"],
        }
        .record(&["A", "B"])?;
        ArchiveFixture::from(&base).compare(vec![stable.clone()])?;
        let mut missing = stable.clone();
        missing.changes[1].previous_version = None;
        assert!(ArchiveFixture::from(&base).compare(vec![missing]).is_err());
        let mut mismatched = stable;
        mismatched.version = semver::Version::new(2, 1, 0);
        assert!(
            ArchiveFixture::from(&base)
                .compare(vec![mismatched])
                .is_err()
        );
        assert!(ArchiveFixture::from(&base).compare(vec![]).is_err());
        assert!(
            ArchiveFixture::from(&base)
                .compare(vec![original.clone(), original])
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn preserves_unbounded_history_and_requires_attested_intermediate_shapes()
    -> Result<(), RegistryTestError> {
        let mut declaration = Model::v1("id").record(&["A"])?;
        let base = ArchiveFixture::initial(vec![declaration.clone()])?;
        let mut proposed = base.clone();
        for major in 2..=6 {
            let previous_digest = proposed.objects[0]
                .history
                .last()
                .ok_or(RegistryTestError::PreviousHistory)?
                .descriptor_sha256
                .clone();
            let old = declaration
                .changes
                .last()
                .ok_or(RegistryTestError::PreviousDeclaration)?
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
            proposed = ArchiveFixture {
                previous: &base,
                existing: &proposed,
            }
            .compare(vec![declaration.clone()])?;
        }
        assert_eq!(proposed.objects[0].history.len(), 6);
        assert_eq!(
            proposed,
            ArchiveFixture {
                previous: &base,
                existing: &proposed
            }
            .compare(vec![declaration.clone()])?
        );
        assert!(
            ArchiveFixture::from(&base)
                .compare(vec![declaration.clone()])
                .is_err()
        );
        let mut fabricated = proposed.objects.to_vec();
        let intermediate = &mut fabricated[0].history[2];
        intermediate.wire = json!({"fields":["not-the-stored-shape"]});
        intermediate.descriptor_sha256 = intermediate.digest("id")?;
        assert!(
            ArchiveFixture {
                previous: &base,
                existing: &Snapshot::try_from(fabricated)?
            }
            .compare(vec![declaration])
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn public_release_checks_reviewed_intermediate_commits_without_a_second_source_binding()
    -> Result<(), RegistryTestError> {
        let base = ArchiveFixture::initial(vec![Model::v1("id").record(&["A"])?])?;
        let second = Model::v2("id").record(&["A", "B"])?;
        let reviewed = ArchiveFixture::from(&base).compare(vec![second])?;
        let third = Model {
            id: "id",
            versions: &["1.0.0", "2.0.0", "3.0.0"],
        }
        .record(&["B"])?;
        let final_state = ArchiveFixture::from(&reviewed).compare(vec![third.clone()])?;
        assert!(
            ArchiveFixture {
                previous: &base,
                existing: &final_state
            }
            .compare(vec![third.clone()])
            .is_err()
        );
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
    fn type_retirements_and_renames_need_permanent_reciprocal_tombstones()
    -> Result<(), RegistryTestError> {
        let original = Model::v1("old").record(&["A"])?;
        let base = ArchiveFixture::initial(vec![original.clone()])?;
        let mut replacement = Model::v1("new").record(&["A"])?;
        assert!(
            ArchiveFixture::from(&base)
                .compare(vec![original, replacement.clone()])
                .is_err()
        );
        replacement.changes[0].operation = ChangeOperation::Added;
        replacement.changes[0].renamed_from = Some("old".into());
        assert!(
            ArchiveFixture::from(&base)
                .compare(vec![replacement.clone()])
                .is_err()
        );
        let mut tombstone = Model::v2("old").record(&[])?;
        tombstone.changes[1].operation = ChangeOperation::Retired;
        tombstone.changes[1].renamed_to = Some("new".into());
        tombstone.wire = Value::Null;
        let next =
            ArchiveFixture::from(&base).compare(vec![replacement.clone(), tombstone.clone()])?;
        assert_eq!(next.objects.len(), 2);
        assert!(
            ArchiveFixture::from(&next)
                .compare(vec![replacement.clone()])
                .is_err()
        );
        tombstone.changes[1].renamed_to = None;
        assert!(
            ArchiveFixture::from(&base)
                .compare(vec![replacement, tombstone])
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn syntax_and_unsupported_manifest_errors_are_distinct_from_initial_bootstrap()
    -> Result<(), RegistryTestError> {
        let dir = TempDir::new()?;
        let previous = dir.path().join("previous.json");
        let destination = dir.path().join("history.json");
        let current = Model::v1("id").record(&["A"])?;
        let update = || {
            HistoryPlan::Update(SourceBase::Previous(previous.clone())).synchronize(
                ArchiveRequest {
                    registry: Registry {
                        types: vec![current.clone()],
                    },
                    snapshot: &destination,
                },
            )
        };
        assert!(
            matches!(update(), Err(HistoryError::ReadPrevious {source,..}) if source.kind()==std::io::ErrorKind::NotFound)
        );
        assert!(!destination.exists());

        fs::write(&previous, br#"{"wire":{"x":1,"x":2}}"#)?;
        assert!(matches!(update(), Err(HistoryError::Parse {path,..}) if path==previous));
        assert!(!destination.exists());

        let valid = ArchiveFixture::initial(vec![current.clone()])?;
        let unsupported = SnapshotFile {
            schema_version: 2,
            objects: valid.objects,
        };
        fs::write(&previous, serde_json::to_vec(&unsupported)?)?;
        assert!(matches!(update(), Err(HistoryError::UnsupportedSchema(_))));
        assert!(!destination.exists());
        Ok(())
    }

    #[test]
    fn invalid_update_never_changes_destination_and_repeated_updates_are_byte_identical()
    -> Result<(), RegistryTestError> {
        let temp = TempDir::new()?;
        let old_file = temp.path().join("base");
        let destination = temp.path().join("current");
        let current = Model::v1("id").record(&["A"])?;
        HistoryPlan::Update(SourceBase::Bootstrap).synchronize(ArchiveRequest {
            registry: Registry {
                types: vec![current.clone()],
            },
            snapshot: &old_file,
        })?;
        let bytes = fs::read(&old_file)?;
        fs::write(&destination, &bytes)?;
        let request = |entry| ArchiveRequest {
            registry: Registry { types: vec![entry] },
            snapshot: &destination,
        };
        let check = || HistoryPlan::Check(SourceBase::Previous(old_file.clone()));
        let update = || HistoryPlan::Update(SourceBase::Previous(old_file.clone()));
        let mut changed_without_bump = current.clone();
        changed_without_bump.wire = json!({"renamed":true});
        for plan in [check(), update()] {
            assert!(
                plan.synchronize(request(changed_without_bump.clone()))
                    .is_err()
            );
            assert_eq!(fs::read(&destination)?, bytes);
        }
        let valid = Model {
            id: "id",
            versions: &["1.0.0", "1.1.0"],
        }
        .record(&["A", "B"])?;
        assert!(check().synchronize(request(valid.clone())).is_err());
        update().synchronize(request(valid.clone()))?;
        let updated_bytes = fs::read(&destination)?;
        check().synchronize(request(valid.clone()))?;
        update().synchronize(request(valid.clone()))?;
        assert_eq!(fs::read(&destination)?, updated_bytes);
        let mut corrupt = Snapshot::try_from(SnapshotSource {
            bytes: &updated_bytes,
            path: &destination,
        })?
        .objects
        .to_vec();
        let old = &mut corrupt[0].history[0];
        old.wire = json!({"rewritten":"prior"});
        old.descriptor_sha256 = old.digest("id")?;
        let mut malformed = serde_json::to_vec_pretty(&Snapshot::try_from(corrupt)?)?;
        malformed.push(b'\n');
        fs::write(&destination, &malformed)?;
        assert!(update().synchronize(request(valid)).is_err());
        assert_eq!(fs::read(&destination)?, malformed);
        Ok(())
    }

    #[test]
    fn reordered_source_wire_object_keys_do_not_change_canonical_history_bytes()
    -> Result<(), RegistryTestError> {
        let mut model = Model::v1("id").record(&["A"])?;
        model.wire = json!({"tags": {"a": 1,"z": 2}});
        let snapshot = ArchiveFixture::initial(vec![model])?;
        let bytes = publication::CanonicalSnapshot::try_from(&snapshot)?;
        let canonical = serde_json::to_string(&snapshot)?;
        let reordered = canonical.replace(r#"{"a":1,"z":2}"#, r#"{"z":2,"a":1}"#);
        assert_ne!(
            reordered, canonical,
            "fixture should reorder nested map keys"
        );
        let checked = Snapshot::try_from(SnapshotSource {
            bytes: reordered.as_bytes(),
            path: Path::new("history.json"),
        })?;
        assert_eq!(publication::CanonicalSnapshot::try_from(&checked)?, bytes);
        Ok(())
    }

    #[test]
    fn malformed_owning_declarations_leave_the_existing_snapshot_intact()
    -> Result<(), RegistryTestError> {
        let directory = TempDir::new()?;
        let trusted = directory.path().join("trusted.json");
        let destination = directory.path().join("proposed.json");
        let v1 = Model::v1("event").record(&["A"])?;
        HistoryPlan::Update(SourceBase::Bootstrap).synchronize(ArchiveRequest {
            registry: Registry { types: vec![v1] },
            snapshot: &trusted,
        })?;
        let original_bytes = fs::read(&trusted)?;
        fs::write(&destination, &original_bytes)?;
        let v2 = Model::v2("event").record(&["B"])?;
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
    fn mismatched_retirement_shape_and_revival_require_a_new_id() -> Result<(), RegistryTestError> {
        let v1 = Model::v1("stable").record(&["A"])?;
        let base = ArchiveFixture::initial(vec![v1])?;
        let mut retired = Model::v2("stable").record(&["A"])?;
        retired.changes[1].operation = ChangeOperation::Retired;
        assert!(
            ArchiveFixture::from(&base)
                .compare(vec![retired.clone()])
                .is_err()
        );
        retired.wire = Value::Null;
        let after = ArchiveFixture::from(&base).compare(vec![retired.clone()])?;
        let mut revived = Model {
            id: "stable",
            versions: &["1.0.0", "2.0.0", "3.0.0"],
        }
        .record(&["C"])?;
        revived.changes[1] = retired.changes[1].clone();
        assert!(ArchiveFixture::from(&after).compare(vec![revived]).is_err());
        Ok(())
    }

    #[test]
    fn forged_digest_and_wrong_wire_shape_cannot_be_used_as_a_trusted_prefix()
    -> Result<(), RegistryTestError> {
        let mut original = Model {
            id: "original",
            versions: &["1.2.3"],
        }
        .record(&["A", "B"])?;
        let base = ArchiveFixture::initial(vec![original.clone()])?;
        let mut tampered = SnapshotFile {
            schema_version: base.schema_version,
            objects: base.objects.clone(),
        };
        tampered.objects[0].history[0].wire = json!({"variants": ["B", "A"]});
        assert!(matches!(
            Snapshot::try_from(SnapshotSource {
                bytes: &serde_json::to_vec(&tampered)?,
                path: Path::new("history.json")
            }),
            Err(HistoryError::RevisionDigestMismatch(id)) if id == "original"
        ));
        let mut repeated = SnapshotFile {
            schema_version: base.schema_version,
            objects: base.objects,
        };
        repeated.objects.push(repeated.objects[0].clone());
        assert!(matches!(
            Snapshot::try_from(SnapshotSource {
                bytes: &serde_json::to_vec(&repeated)?,
                path: Path::new("history.json")
            }),
            Err(HistoryError::DuplicateObject(id)) if id == "original"
        ));
        original.wire = Value::Null;
        assert!(ArchiveFixture::initial(vec![original]).is_err());
        Ok(())
    }
}
