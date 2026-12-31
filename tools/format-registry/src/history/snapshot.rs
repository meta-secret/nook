//! Read and validate the complete archive, including lineage across object IDs.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use serde::{Deserialize, Serialize};

use super::{CheckedChanges, Declarations, HistoryError, Object, Revision, strict_json};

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
        Self::parse(&bytes, path)
    }

    #[cfg(test)]
    pub(super) fn objects(&self) -> &[Object] {
        &self.objects
    }

    pub(super) fn index(&self) -> BTreeMap<&str, &[Revision]> {
        self.objects
            .iter()
            .map(|o| (o.id.as_str(), o.history.as_slice()))
            .collect()
    }

    fn validate(&self) -> Result<(), HistoryError> {
        if self.objects.is_empty() {
            return Err(HistoryError::UnsupportedSchema("history".to_owned()));
        }
        let mut ids = BTreeSet::new();
        for obj in &self.objects {
            if !ids.insert(&obj.id) {
                return Err(HistoryError::DuplicateObject(obj.id.to_owned()));
            }
            let changes = obj
                .history
                .iter()
                .map(|r| r.change.clone())
                .collect::<Vec<_>>();
            CheckedChanges::try_from(Declarations {
                id: &obj.id,
                changes: &changes,
            })?;
            for revision in &obj.history {
                revision.validate(&obj.id)?;
            }
        }
        let all = self.index();
        for obj in &self.objects {
            let Some((first, remaining)) = obj.history.split_first() else {
                return Err(HistoryError::EmptyHistory(obj.id.to_owned()));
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
                return Err(HistoryError::UnmatchedRenameSource(obj.id.to_owned()));
            }
            if let Some(target) = &last.renamed_to
                && all
                    .get(target.as_str())
                    .and_then(|h| h.first())
                    .and_then(|r| r.change.renamed_from.as_ref())
                    != Some(&obj.id)
            {
                return Err(HistoryError::UnmatchedRenameTarget(obj.id.to_owned()));
            }
        }
        // A rename is a directed chain of permanent IDs, never a cycle.
        let mut complete = BTreeSet::new();
        for object in &self.objects {
            let mut chain = BTreeSet::new();
            let mut id = object.id.as_str();
            while !complete.contains(id) {
                if !chain.insert(id) {
                    return Err(HistoryError::RenameCycle(id.to_owned()));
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

    pub(super) fn parse(bytes: &[u8], path: &Path) -> Result<Self, HistoryError> {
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
    fn reconciliation_begins_with_the_readable_v2_prefix() -> Result<(), Box<dyn std::error::Error>>
    {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("history.json");
        let archive = Snapshot::parse(&std::fs::read(&path)?, &path)?;
        let first = archive
            .objects
            .iter()
            .find(|entry| entry.id == "pending-identity-reconciliation")
            .and_then(|entry| entry.history.first())
            .ok_or("missing reconciliation payload")?;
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
    -> Result<(), Box<dyn std::error::Error>> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("history.json");
        let archive = Snapshot::parse(&std::fs::read(&path)?, &path)?;
        let first = |name: &str| {
            archive
                .objects
                .iter()
                .find(|entry| entry.id == name)
                .and_then(|entry| entry.history.first())
                .ok_or("missing V1")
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
            .ok_or("missing member fields")?;
        let signing = fields
            .iter()
            .find(|field| field["name"] == "signing_public_key")
            .ok_or("missing member key")?;
        assert_eq!(signing["ty"]["path"], key.rust_type);
        Ok(())
    }

    #[test]
    fn every_independent_child_is_tagged_and_signed_inputs_stay_fixed()
    -> Result<(), Box<dyn std::error::Error>> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("history.json");
        let archive = Snapshot::parse(&std::fs::read(&path)?, &path)?;
        let mut references = References::default();
        for entry in archive.objects {
            let current = entry.history.last().ok_or("missing active revision")?;
            if matches!(
                entry.id.as_str(),
                "identity-event" | "stored-vault-yaml" | "local-identity-keyring"
            ) {
                let (first, tagged) = entry
                    .history
                    .split_first()
                    .ok_or("missing released revision")?;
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
