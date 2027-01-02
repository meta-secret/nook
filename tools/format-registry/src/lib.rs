//! Join callable per-crate inventories, compiler-discovered wire contracts, and authored histories.
mod custom;
mod custom_events;
mod discovery;
mod history;
mod model;

pub use history::{ArchiveRequest, HistoryError, HistoryPlan, SourceBase};

pub use custom::{CodecError, StaticCodec, StaticNameError};
pub use custom_events::CheckpointField;
pub use discovery::{
    DiscoveryError, KeyringNameError, KeyringRename, ObjectIdError, ProtectionParameter,
    VersionMember,
};
pub use model::{
    ChangeOperation, DiscoveredType, HistoricalPayload, TypeChange, TypeKind, TypeRecord,
    VariantChange,
};
use nook_app_common::{ObjectId, VersionedObject};
use serde::{
    Deserialize,
    de::{
        DeserializeOwned,
        value::{Error as NameError, StrDeserializer},
    },
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RegistryError {
    #[error("{0}")]
    Discovery(#[from] DiscoveryError),
    #[error("format registry I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("{path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("invalid history filename {}", .0.display())]
    InvalidFilename(PathBuf),
    #[error("duplicate registration {id:?} ({path})")]
    DuplicateRegistration { id: ObjectId, path: String },
    #[error("{id:?}: linked type needs an active history")]
    MissingActiveHistory { id: ObjectId },
    #[error("{id:?}: history must match archived and compiled revisions through {version}")]
    RevisionMismatch {
        id: ObjectId,
        version: semver::Version,
    },
    #[error("{0}: expected terminal retirement")]
    MissingRetirement(String),
    #[error("Versioned implementation {0} is missing from its crate registry")]
    MissingRegistration(String),
    #[error("{0}: invoked identity/version differs from its Rust declaration")]
    BindingMismatch(String),
    #[error("registered {0} has no matching compiler-discovered Versioned implementation")]
    MissingImplementation(String),
}

// Only joining the compiler's declarations to the linked inventories and
// authored histories can produce the input to an archive comparison.
pub struct Registry {
    types: Vec<TypeRecord>,
}

struct CompiledTypes(Vec<DiscoveredType>);
struct RegisteredTypes(Vec<DiscoveredType>);

/// A retired ID keeps its last qualified type and kind after its Rust definition disappears.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Retired {
    rust_type: String,
    type_kind: TypeKind,
    changes: Vec<TypeChange>,
}

impl Registry {
    /// # Errors
    /// Rejects target, registration and history disagreements before any archive operation.
    pub fn discover(root: &Path) -> Result<Self, RegistryError> {
        let mut linked = nook_auth2::VersionedTypes::all();
        linked.extend(nook_event_log::VersionedTypes::all());
        linked.extend(nook_core::VersionedTypes::all());
        linked.extend(nook_wasm::VersionedTypes::all());
        CompiledTypes::discover(root)?
            .check_membership(linked)?
            .read_histories(&root.join("tools/format-registry/history"))
    }
}

impl RegisteredTypes {
    // Compiler membership determines which released file shape to decode.
    fn read_history<T: DeserializeOwned>(path: &Path) -> Result<T, RegistryError> {
        serde_json::from_slice(&fs::read(path)?).map_err(|source| RegistryError::Parse {
            path: path.to_owned(),
            source,
        })
    }

    fn read_histories(self, directory: &Path) -> Result<Registry, RegistryError> {
        let Self(declared) = self;
        let mut registered = BTreeMap::new();
        let mut retired = BTreeMap::new();
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();
            let stem = match (
                path.extension(),
                path.file_stem().and_then(std::ffi::OsStr::to_str),
            ) {
                (Some(ext), Some(stem)) if ext == "json" && Self::valid_id(stem) => stem,
                _ => return Err(RegistryError::InvalidFilename(path)),
            };
            // Keep the authored spelling for the archive. A retired family can
            // outlive its Rust variant, but must still provide a tombstone.
            match ObjectId::deserialize(StrDeserializer::<NameError>::new(stem)) {
                Ok(id) => {
                    registered.insert(id, (stem.to_owned(), path));
                }
                Err(_) => {
                    retired.insert(stem.to_owned(), path);
                }
            }
        }
        let mut types = Vec::new();
        for object in declared {
            let id = object.id;
            let version = TypeRecord::archive_version(object.version);
            let Some((stem, path)) = registered.remove(&id) else {
                return Err(RegistryError::MissingActiveHistory { id });
            };
            let changes: Vec<TypeChange> = Self::read_history(&path)?;
            match changes.last() {
                Some(head)
                    if head.operation != ChangeOperation::Retired
                        && changes
                            .iter()
                            .map(|entry| entry.version.clone())
                            .eq(object.archive_versions()) => {}
                _ => {
                    return Err(RegistryError::RevisionMismatch { id, version });
                }
            }
            types.push(TypeRecord {
                id: stem,
                rust_type: object.archive_path,
                type_kind: object.type_kind,
                formats: object.formats,
                version,
                wire: object.wire,
                historical: object.historical,
                changes,
            });
        }
        retired.extend(registered.into_values());
        for (id, path) in retired {
            let history: Retired = Self::read_history(&path)?;
            let version = history
                .changes
                .last()
                .filter(|head| head.operation == ChangeOperation::Retired)
                .ok_or_else(|| RegistryError::MissingRetirement(id.clone()))?
                .version
                .clone();
            types.push(TypeRecord {
                id,
                rust_type: history.rust_type,
                type_kind: history.type_kind,
                formats: Vec::new(),
                version,
                wire: Value::Null,
                historical: Vec::new(),
                changes: history.changes,
            });
        }
        types.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Registry { types })
    }
}

impl CompiledTypes {
    fn check_membership(
        self,
        linked: Vec<VersionedObject>,
    ) -> Result<RegisteredTypes, RegistryError> {
        let Self(compiled) = self;
        let mut listed = BTreeMap::new();
        let mut ids = BTreeSet::new();
        let mut types = BTreeSet::new();
        for descriptor in &linked {
            let path = descriptor.rust_type().name();
            match listed.insert(path, descriptor) {
                None if ids.insert(descriptor.id())
                    && types.insert(descriptor.rust_type().id()) => {}
                Some(_) | None => {
                    return Err(RegistryError::DuplicateRegistration {
                        id: descriptor.id(),
                        path: path.to_owned(),
                    });
                }
            }
        }
        for object in &compiled {
            match listed.remove(object.rust_type.as_str()) {
                None => {
                    return Err(RegistryError::MissingRegistration(object.rust_type.clone()));
                }
                Some(entry) if entry.id() == object.id && entry.version() == object.version => {}
                Some(_) => {
                    return Err(RegistryError::BindingMismatch(object.rust_type.clone()));
                }
            }
        }
        if let Some((path, _)) = listed.first_key_value() {
            return Err(RegistryError::MissingImplementation((*path).to_owned()));
        }
        Ok(RegisteredTypes(compiled))
    }
}

impl RegisteredTypes {
    fn valid_id(id: &str) -> bool {
        !id.is_empty()
            && !id.starts_with('-')
            && !id.ends_with('-')
            && id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_app_common::{Current, ObjectVersion, VersionFamily, Versioned};
    use serde_json::json;

    #[derive(Debug, thiserror::Error)]
    pub(super) enum RegistryTestError {
        #[error("{0}")]
        Registry(#[from] RegistryError),
        #[error("{0}")]
        History(#[from] HistoryError),
        #[error("{0}")]
        Io(#[from] std::io::Error),
        #[error("{0}")]
        Json(#[from] serde_json::Error),
        #[error("missing reconciliation payload")]
        ReconciliationPayload,
        #[error("missing V1")]
        FirstRevision,
        #[error("missing member fields")]
        MemberFields,
        #[error("missing member key")]
        MemberKey,
        #[error("missing active revision")]
        ActiveRevision,
        #[error("missing released revision")]
        ReleasedRevision,
        #[error("missing previous history")]
        PreviousHistory,
        #[error("missing previous declaration")]
        PreviousDeclaration,
    }

    struct UnusedV1;
    enum UnusedVersions {
        V1(UnusedV1),
    }

    impl Versioned for UnusedV1 {
        const VERSION: ObjectVersion = ObjectVersion::new(1);
        type Family = UnusedVersions;
    }

    impl VersionFamily for UnusedVersions {
        const ID: ObjectId = ObjectId::VaultName;
        type Current = UnusedV1;

        fn version(&self) -> ObjectVersion {
            let Self::V1(value) = self;
            VersionedObject::version_of(value)
        }

        fn curr(self) -> Current<Self> {
            let Self::V1(value) = self;
            value
        }
    }

    type Unused = Current<UnusedVersions>;
    impl UnusedV1 {
        fn discovered() -> DiscoveredType {
            let d = Self::descriptor();
            DiscoveredType {
                id: d.id(),
                rust_type: d.rust_type().name().into(),
                archive_path: d.rust_type().name().into(),
                type_kind: TypeKind::Struct,
                formats: vec![],
                version: d.version(),
                historical: Vec::new(),
                wire: json!({}),
            }
        }
    }

    #[test]
    fn linked_unused_type_is_included_and_registry_drift_fails_both_directions()
    -> Result<(), RegistryError> {
        let descriptor = Unused::descriptor();
        let compiled = || CompiledTypes(vec![Unused::discovered()]);
        assert_eq!(UnusedVersions::V1(UnusedV1).version(), descriptor.version());
        let UnusedV1 = UnusedVersions::V1(UnusedV1).curr();
        compiled().check_membership(vec![descriptor])?;
        assert!(compiled().check_membership(vec![]).is_err());
        assert!(
            CompiledTypes(vec![])
                .check_membership(vec![descriptor])
                .is_err()
        );
        assert!(
            compiled()
                .check_membership(vec![descriptor, descriptor])
                .is_err()
        );
        let mut wrong = Unused::discovered();
        wrong.id = ObjectId::VaultType;
        assert!(
            CompiledTypes(vec![wrong])
                .check_membership(vec![descriptor])
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn distinct_rust_types_cannot_share_a_persistent_identity() {
        let compiled = CompiledTypes(vec![Unused::discovered()]);
        let linked = vec![Unused::descriptor(), nook_core::VaultName::descriptor()];
        assert!(matches!(
            compiled.check_membership(linked),
            Err(RegistryError::DuplicateRegistration {
                id: ObjectId::VaultName,
                ..
            })
        ));
    }

    #[test]
    fn archive_only_v1_is_limited_to_retired_readers() {
        let v1 = ObjectVersion::new(1);
        let v2 = ObjectVersion::new(2);
        let mut payload = Unused::discovered();
        payload.version = v2;
        for id in [
            ObjectId::BrowserGenerationState,
            ObjectId::DeviceMode,
            ObjectId::EpochMetadataState,
            ObjectId::KeyringEvent,
            ObjectId::KeyringProvenance,
            ObjectId::LocalKeyStore,
            ObjectId::ReplicationType,
            ObjectId::StoredVaultYaml,
            ObjectId::VaultEvent,
            ObjectId::VaultMetaRecord,
            ObjectId::VaultOperation,
            ObjectId::VaultType,
            ObjectId::WrappedDeviceIdentity,
        ] {
            payload.id = id;
            assert!(
                payload
                    .archive_versions()
                    .eq([v1, v2].map(TypeRecord::archive_version))
            );
        }
        payload.id = ObjectId::RecordTypeDeclaration;
        assert!(
            payload
                .archive_versions()
                .eq([TypeRecord::archive_version(v2)])
        );
    }

    #[test]
    fn history_files_must_belong_to_a_live_type_or_record_its_retirement()
    -> Result<(), RegistryTestError> {
        let active_types = || {
            CompiledTypes(vec![Unused::discovered()]).check_membership(vec![Unused::descriptor()])
        };
        let retired_types = || CompiledTypes(Vec::new()).check_membership(Vec::new());
        let dir = tempfile::tempdir()?;
        let active = dir.path().join("vault-name.json");
        let note = json!({"version":"1.0.0","operation":"baseline","summary":"First observed shape.","details":[]});
        assert!(matches!(
            active_types()?.read_histories(dir.path()),
            Err(RegistryError::MissingActiveHistory {
                id: ObjectId::VaultName
            })
        ));
        fs::write(&active, serde_json::to_vec(&json!([note]))?)?;
        assert!(retired_types()?.read_histories(dir.path()).is_err());
        let mut changed: TypeChange = serde_json::from_value(note.clone())?;
        changed.version = semver::Version::new(1, 1, 0);
        fs::write(&active, serde_json::to_vec(&[changed])?)?;
        assert!(matches!(
            active_types()?.read_histories(dir.path()),
            Err(RegistryError::RevisionMismatch {
                id: ObjectId::VaultName,
                ..
            })
        ));
        fs::write(&active, serde_json::to_vec(&[&note])?)?;
        assert_eq!(
            active_types()?.read_histories(dir.path())?.types[0].id,
            "vault-name"
        );

        let mut retired = Retired {
            rust_type: "models::Unused".to_owned(),
            type_kind: TypeKind::Struct,
            changes: vec![serde_json::from_value(note)?],
        };
        fs::write(&active, serde_json::to_vec(&retired)?)?;
        assert!(retired_types()?.read_histories(dir.path()).is_err());
        retired.changes.push(serde_json::from_value(json!({"version":"2.0.0","previousVersion":"1.0.0","operation":"retired","summary":"Retire the writer.","details":[]}))?);
        fs::write(&active, serde_json::to_vec(&retired)?)?;
        assert!(active_types()?.read_histories(dir.path()).is_err());
        let snapshot = retired_types()?.read_histories(dir.path())?;
        assert_eq!(
            snapshot.types[0].changes[1].operation,
            ChangeOperation::Retired
        );
        assert_eq!(snapshot.types[0].changes.len(), 2);

        let archived = dir.path().join("former-object.json");
        fs::rename(&active, &archived)?;
        fs::write(
            &active,
            serde_json::to_vec(&[&snapshot.types[0].changes[0]])?,
        )?;
        let mixed = active_types()?.read_histories(dir.path())?;
        assert_eq!(mixed.types[0].id, "former-object");
        assert_eq!(mixed.types[0].changes, snapshot.types[0].changes);
        assert_eq!(mixed.types[1].id, "vault-name");

        fs::write(&active, "invalid JSON")?;
        assert!(matches!(
            retired_types()?.read_histories(dir.path()),
            Err(RegistryError::Parse {path,source}) if path == active && source.is_syntax()
        ));
        fs::rename(active, dir.path().join("Unknown.json"))?;
        assert!(retired_types()?.read_histories(dir.path()).is_err());
        Ok(())
    }
}
