//! Join callable per-crate inventories, compiler-discovered wire contracts, and authored histories.
mod custom;
mod custom_events;
mod discovery;
mod model;

pub use model::{
    ChangeOperation, DiscoveredType, Registry, TypeChange, TypeKind, TypeRecord, VariantChange,
};
use nook_app_common::VersionedObject;
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RegistryError {
    #[error(transparent)]
    Discovery(#[from] discovery::DiscoveryError),
    #[error("format registry I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Invalid(String),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum AuthoredHistory {
    Active(Vec<TypeChange>),
    Retired(Retired),
}

/// A retired ID keeps its last qualified type and kind after its Rust definition disappears.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Retired {
    rust_type: String,
    type_kind: TypeKind,
    changes: Vec<TypeChange>,
}

pub fn inventory(root: &Path) -> Result<Registry, RegistryError> {
    let mut linked = nook_auth2::VersionedTypes::all();
    linked.extend(nook_event_log::VersionedTypes::all());
    linked.extend(nook_core::VersionedTypes::all());
    linked.extend(nook_wasm::VersionedTypes::all());
    let declared = check_membership(linked, discovery::discover(root)?)?;
    read_histories(&root.join("tools/format-registry/history"), declared)
}

fn read_histories(
    directory: &Path,
    declared: Vec<DiscoveredType>,
) -> Result<Registry, RegistryError> {
    let mut records = BTreeMap::new();
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if path.extension().is_none_or(|ext| ext != "json") || !valid_id(id) {
            return Err(RegistryError::Invalid(format!(
                "invalid history filename {}",
                path.display()
            )));
        }
        let history: AuthoredHistory = serde_json::from_slice(&fs::read(&path)?)
            .map_err(|e| RegistryError::Invalid(format!("{}: {e}", path.display())))?;
        records.insert(id.to_owned(), history);
    }
    let mut types = Vec::new();
    for object in declared {
        let Some(AuthoredHistory::Active(changes)) = records.remove(&object.id) else {
            return Err(RegistryError::Invalid(format!(
                "{}: linked type needs an active history",
                object.id
            )));
        };
        if changes.last().is_none_or(|head| {
            head.version != object.version || head.operation == ChangeOperation::Retired
        }) {
            return Err(RegistryError::Invalid(format!(
                "{}: history head must match the compiled live version {}",
                object.id, object.version
            )));
        }
        types.push(TypeRecord {
            id: object.id,
            rust_type: object.rust_type,
            type_kind: object.type_kind,
            formats: object.formats,
            version: object.version,
            wire: object.wire,
            changes,
        });
    }
    for (id, record) in records {
        let AuthoredHistory::Retired(retired) = record else {
            return Err(RegistryError::Invalid(format!(
                "{id}: history has no registered type or declared retirement"
            )));
        };
        let version = retired
            .changes
            .last()
            .filter(|head| head.operation == ChangeOperation::Retired)
            .ok_or_else(|| RegistryError::Invalid(format!("{id}: expected terminal retirement")))?
            .version
            .clone();
        types.push(TypeRecord {
            id,
            rust_type: retired.rust_type,
            type_kind: retired.type_kind,
            formats: Vec::new(),
            version,
            wire: Value::Null,
            changes: retired.changes,
        });
    }
    types.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Registry {
        manifest_version: 1,
        types,
    })
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn check_membership(
    linked: Vec<VersionedObject>,
    compiled: Vec<DiscoveredType>,
) -> Result<Vec<DiscoveredType>, RegistryError> {
    let mut listed = BTreeMap::new();
    let mut ids = BTreeMap::new();
    for descriptor in linked {
        if !valid_id(descriptor.id())
            || listed.insert(descriptor.rust_type(), descriptor).is_some()
            || ids
                .insert(descriptor.id(), descriptor.rust_type())
                .is_some()
        {
            return Err(RegistryError::Invalid(format!(
                "invalid or duplicate registration {} ({})",
                descriptor.id(),
                descriptor.rust_type()
            )));
        }
    }
    for object in &compiled {
        let Some(entry) = listed.remove(object.rust_type.as_str()) else {
            return Err(RegistryError::Invalid(format!(
                "Versioned implementation {} is missing from its crate registry",
                object.rust_type
            )));
        };
        if entry.id() != object.id || entry.version() != object.version.to_string() {
            return Err(RegistryError::Invalid(format!(
                "{}: invoked identity/version differs from its Rust declaration",
                object.rust_type
            )));
        }
    }
    if let Some((path, _)) = listed.first_key_value() {
        return Err(RegistryError::Invalid(format!(
            "registered {path} has no matching compiler-discovered Versioned implementation"
        )));
    }
    Ok(compiled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_app_common::Versioned;
    use semver::Version;
    use serde_json::json;

    struct Unused;
    impl Versioned for Unused {
        const ID: &'static str = "unused";
        const VERSION: &'static str = "1.0.0";
    }

    fn discovered() -> DiscoveredType {
        let d = Unused::descriptor();
        DiscoveredType {
            id: d.id().into(),
            rust_type: d.rust_type().into(),
            type_kind: TypeKind::Struct,
            formats: vec![],
            version: Version::new(1, 0, 0),
            wire: json!({}),
        }
    }

    #[test]
    fn linked_unused_type_is_included_and_registry_drift_fails_both_directions() {
        let descriptor = Unused::descriptor();
        assert!(check_membership(vec![descriptor], vec![discovered()]).is_ok());
        assert!(check_membership(vec![], vec![discovered()]).is_err());
        assert!(check_membership(vec![descriptor], vec![]).is_err());
        assert!(check_membership(vec![descriptor, descriptor], vec![discovered()]).is_err());
        let mut wrong = discovered();
        wrong.version = Version::new(1, 1, 0);
        assert!(check_membership(vec![descriptor], vec![wrong]).is_err());
    }

    #[test]
    fn history_files_must_belong_to_a_live_type_or_record_its_retirement()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let active = dir.path().join("unused.json");
        let note = json!({"version":"1.0.0","operation":"baseline","summary":"First observed shape.","details":[]});
        assert!(read_histories(dir.path(), vec![discovered()]).is_err());
        fs::write(&active, serde_json::to_vec(&json!([note]))?)?;
        assert!(read_histories(dir.path(), vec![]).is_err());
        let mut changed = discovered();
        changed.version = Version::new(1, 1, 0);
        assert!(read_histories(dir.path(), vec![changed]).is_err());
        assert_eq!(
            read_histories(dir.path(), vec![discovered()])?.types[0].id,
            "unused"
        );

        let mut retired = Retired {
            rust_type: "models::Unused".to_owned(),
            type_kind: TypeKind::Struct,
            changes: vec![serde_json::from_value(note)?],
        };
        fs::write(&active, serde_json::to_vec(&retired)?)?;
        assert!(read_histories(dir.path(), vec![]).is_err());
        retired.changes.push(serde_json::from_value(json!({"version":"2.0.0","previousVersion":"1.0.0","operation":"retired","summary":"Retire the writer.","details":[]}))?);
        fs::write(&active, serde_json::to_vec(&retired)?)?;
        assert!(read_histories(dir.path(), vec![discovered()]).is_err());
        let snapshot = read_histories(dir.path(), vec![])?;
        assert_eq!(
            snapshot.types[0].changes[1].operation,
            ChangeOperation::Retired
        );
        assert_eq!(snapshot.types[0].changes.len(), 2);

        fs::write(&active, "invalid JSON")?;
        assert!(read_histories(dir.path(), vec![]).is_err());
        fs::rename(active, dir.path().join("Unknown.json"))?;
        assert!(read_histories(dir.path(), vec![]).is_err());
        Ok(())
    }
}
