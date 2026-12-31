use nook_app_common::{ObjectId, ObjectVersion};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Registry {
    pub manifest_version: u32,
    pub types: Vec<TypeRecord>,
}

impl From<Vec<TypeRecord>> for Registry {
    fn from(types: Vec<TypeRecord>) -> Self {
        Self {
            manifest_version: 1,
            types,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TypeKind {
    Struct,
    Enum,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TypeRecord {
    pub id: String,
    pub rust_type: String,
    pub type_kind: TypeKind,
    pub formats: Vec<String>,
    pub version: Version,
    pub wire: Value,
    pub changes: Vec<TypeChange>,
    /// Compiler evidence, never deserialized from a proposed release manifest.
    #[serde(skip)]
    pub historical: Vec<HistoricalPayload>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeOperation {
    Baseline,
    Added,
    Changed,
    Retired,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TypeChange {
    pub version: Version,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_version: Option<Version>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_descriptor_sha256: Option<String>,
    pub operation: ChangeOperation,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renamed_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renamed_to: Option<String>,
    pub details: Vec<VariantChange>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VariantChange {
    pub variants: Vec<String>,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiscoveredType {
    pub id: ObjectId,
    pub rust_type: String,
    pub archive_path: String,
    pub type_kind: TypeKind,
    pub formats: Vec<String>,
    pub version: ObjectVersion,
    pub historical: Vec<HistoricalPayload>,
    pub wire: Value,
}

impl DiscoveredType {
    /// These V1 writers remain archived after their readers were removed.
    /// Every other revision must still have a compiled payload, including
    /// the signed record declaration used by current checkpoints.
    pub(crate) fn archive_versions(&self) -> impl Iterator<Item = Version> {
        let retired = matches!(
            self.id,
            ObjectId::BrowserGenerationState
                | ObjectId::DeviceMode
                | ObjectId::EpochMetadataState
                | ObjectId::KeyringEvent
                | ObjectId::KeyringProvenance
                | ObjectId::LocalKeyStore
                | ObjectId::ReplicationType
                | ObjectId::StoredVaultYaml
                | ObjectId::VaultEvent
                | ObjectId::VaultMetaRecord
                | ObjectId::VaultOperation
                | ObjectId::VaultType
                | ObjectId::WrappedDeviceIdentity
        )
        .then_some(ObjectVersion::new(1));
        retired
            .into_iter()
            .chain(self.historical.iter().map(|payload| payload.version))
            .chain(std::iter::once(self.version))
            .map(TypeRecord::archive_version)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoricalPayload {
    pub archive_path: String,
    pub type_kind: TypeKind,
    pub version: ObjectVersion,
    pub wire: Value,
}

// The release archive predates numbered payloads. Preserve its exact
// descriptor spelling and digest without introducing SemVer into migrations.
impl TypeRecord {
    pub(crate) fn archive_version(number: ObjectVersion) -> Version {
        Version::new(number.get().into(), 0, 0)
    }
}

impl From<&HistoricalPayload> for Version {
    fn from(payload: &HistoricalPayload) -> Self {
        TypeRecord::archive_version(payload.version)
    }
}
