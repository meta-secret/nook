//! Compile the application dependency graph and inventory all concrete Versioned implementations.
//! The durable-root traversal is independent of both per-crate registries and Rust imports.
mod compiler;
mod conversions;
mod document;
mod serde_model;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::{DiscoveredType, HistoricalPayload, TypeKind};
use document::Graph;
use serde_json::{Value, json};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct DiscoveryError(String);
type Result<T> = std::result::Result<T, DiscoveryError>;
fn err(msg: impl Into<String>) -> DiscoveryError {
    DiscoveryError(msg.into())
}
impl From<std::io::Error> for DiscoveryError {
    fn from(error: std::io::Error) -> Self {
        err(error.to_string())
    }
}
impl From<serde_json::Error> for DiscoveryError {
    fn from(error: serde_json::Error) -> Self {
        err(error.to_string())
    }
}

const ROOTS: &[(&str, &str)] = &[
    (
        "vaultProjection",
        "nook_core::vault::vault_format::vault_yaml::StoredVaultYaml",
    ),
    (
        "vaultProjection",
        "nook_auth2::auth::multi_device::state::VaultMetaRecord",
    ),
    ("vaultEvent", "nook_event_log::event::VaultEvent"),
    (
        "identityEvent",
        "nook_event_log::identity_control::wire::IdentityEvent",
    ),
    (
        "localIdentityKeyring",
        "nook_auth2::auth::local_identity_keyring::LocalIdentityKeyring",
    ),
    (
        "browserVault",
        "nook_wasm::storage::generation::GenerationState",
    ),
    (
        "browserVault",
        "nook_core::vault::vault_generation::VaultGenerationValue",
    ),
    (
        "browserVault",
        "nook_core::vault::vault_generation::VaultGenerationStore",
    ),
    (
        "browserVault",
        "nook_core::vault::vault_generation::VaultGenerationFormat",
    ),
];

const LEGACY_IDENTITY: &str = "nook_event_log::identity_control::wire::IdentityEventV1";
const IDENTITY_READER: &str =
    "nook_event_log::identity_control::wire::storage::StoredIdentityEvent";
const READER_ATTRIBUTE: &str = r#"#[serde(try_from = "storage::StoredIdentityEvent")]"#;

impl Graph {
    fn current_inventory(&self, root: &Path) -> Result<Vec<DiscoveredType>> {
        let current = self.check_families()?;
        let mut roots = Vec::with_capacity(ROOTS.len());
        for &(format, family) in ROOTS {
            let payload = current
                .get(family)
                .ok_or_else(|| err(format!("missing current payload for {family}")))?;
            roots.push((format, *payload));
        }
        inventory(root, self, &roots)
    }

    fn shape(&self, path: &str) -> Result<&document::Shape> {
        self.shapes
            .get(path)
            .ok_or_else(|| err(format!("no compiler descriptor for {path}")))?
            .as_ref()
            .map_err(|e| err(format!("{path}: {e}")))
    }
    fn closure(&self, start: &str, stop_at_versioned: bool) -> Result<BTreeSet<String>> {
        let mut seen = BTreeSet::new();
        let mut queue = vec![start.to_owned()];
        while let Some(path) = queue.pop() {
            if !seen.insert(path.to_string()) {
                continue;
            }
            if stop_at_versioned && path != start && self.versions.contains_key(&path) {
                continue;
            }
            let shape = self.shape(&path)?;
            if stop_at_versioned && shape.kind == "enum" && !self.versions.contains_key(&path) {
                return Err(err(format!(
                    "unregistered durable enum {path} in payload {start}"
                )));
            }
            let mut conversions = self.conversions.links(&path, &shape.definition["attrs"])?;
            // V1 predates the strict shared reader. Its original writer has no
            // such conversion. The live V2 descriptor includes the entire reader.
            if path == LEGACY_IDENTITY && stop_at_versioned && !conversions.remove(IDENTITY_READER)
            {
                return Err(err("missing strict identity reader for V1"));
            }
            for dependency in shape.links.iter().chain(&conversions) {
                if dependency == "nook_app_common::versioned::Current" {
                    return Err(err(format!(
                        "durable type {start} reaches projected alias {path}; pin its concrete revision"
                    )));
                }
                // Rustdoc reports generic arguments separately. These wrappers have no local
                // implementations of their own and are the only opaque types in today's formats.
                if !matches!(
                    dependency.as_str(),
                    "alloc::string::String"
                        | "alloc::vec::Vec"
                        | "core::option::Option"
                        | "semver::Version"
                ) {
                    queue.push(dependency.clone());
                }
            }
        }
        Ok(seen)
    }
}

fn inventory(root: &Path, graph: &Graph, roots: &[(&str, &str)]) -> Result<Vec<DiscoveredType>> {
    let mut families: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for &(family, start) in roots {
        for path in graph.closure(start, false)? {
            if graph.shape(&path)?.kind == "enum" && !graph.versions.contains_key(&path) {
                return Err(err(format!(
                    "unregistered durable enum {path} reachable from {family} via {start}: implement Versioned and list it in its owning crate"
                )));
            }
            families.entry(path).or_default().insert(family.into());
        }
    }
    let mut descriptions = BTreeMap::new();
    let mut payloads = BTreeMap::new();
    for (path, declaration) in &graph.versions {
        let shape = graph.shape(path)?;
        let type_kind = match shape.kind.as_str() {
            "enum" => TypeKind::Enum,
            "struct" => TypeKind::Struct,
            _ => return Err(err(format!("expected Versioned struct or enum at {path}"))),
        };
        let mut definitions = BTreeMap::new();
        for dependency in graph.closure(path, true)? {
            let archived = graph.archive_path(&dependency);
            match graph.versions.get(&dependency) {
                Some(child) if dependency != *path => {
                    let id = graph.family(&child.family)?.id;
                    definitions.insert(archived.to_owned(), json!({"versioned":id.wire_id()}));
                    continue;
                }
                Some(_) | None => {}
            }
            let value = if let Some(value) = descriptions.get(&dependency) {
                value
            } else {
                let sh = graph.shape(&dependency)?;
                let custom = crate::custom::wire(root, archived)
                    .map_err(|e| err(format!("{dependency}: {e}")))?;
                if graph.handwritten.contains(&dependency) && custom.is_none() {
                    return Err(err(format!(
                        "handwritten Serde implementation for {dependency} requires an explicit wire adapter"
                    )));
                }
                serde_model::check_hooks(archived, &sh.definition)?;
                let mut value = serde_model::definition(&sh.definition)?;
                if dependency == LEGACY_IDENTITY {
                    let attrs = value["attrs"]
                        .as_array_mut()
                        .ok_or_else(|| err("missing legacy identity attributes"))?;
                    let index = attrs
                        .iter()
                        .position(|item| item == READER_ATTRIBUTE)
                        .ok_or_else(|| err("unexpected legacy identity reader"))?;
                    attrs.remove(index);
                }
                graph.archive_references(&mut value);
                if let Some(name) = archived.rsplit("::").next() {
                    value["name"] = name.into();
                }
                if let Some(custom) = custom {
                    value["custom"] = custom;
                }
                descriptions.entry(dependency.clone()).or_insert(value)
            };
            definitions.insert(archived.to_owned(), value.clone());
        }
        let archive_path = graph.archive_path(path);
        let wire = json!({"root":archive_path,"definitions":definitions});
        payloads.insert(
            path.as_str(),
            HistoricalPayload {
                version: declaration.version.clone(),
                archive_path: archive_path.to_owned(),
                type_kind,
                wire,
            },
        );
    }
    let mut types = Vec::new();
    for family in graph.families.values() {
        let path = family.latest()?;
        let mut historical = family
            .history
            .iter()
            .map(|member| {
                payloads
                    .remove(member.as_str())
                    .ok_or_else(|| err(format!("missing payload {member}")))
            })
            .collect::<Result<Vec<_>>>()?;
        let current = historical
            .pop()
            .ok_or_else(|| err("missing live payload"))?;
        let formats = families.get(path).into_iter().flatten().cloned().collect();
        types.push(DiscoveredType {
            id: family.id,
            version: current.version,
            rust_type: path.to_owned(),
            archive_path: current.archive_path,
            type_kind: current.type_kind,
            formats,
            wire: current.wire,
            historical,
        });
    }
    Ok(types)
}

fn extend_graph(graph: &mut Graph, documents: Vec<std::path::PathBuf>) -> Result<()> {
    for path in documents {
        let value: Value = serde_json::from_slice(&fs::read(&path)?)?;
        document::add_document(graph, &value)
            .map_err(|e| err(format!("{}: {e}", path.display())))?;
    }
    Ok(())
}
pub fn discover(root: &Path) -> Result<Vec<DiscoveredType>> {
    let platform = root
        .join("nook-app/nook-platform/Cargo.toml")
        .canonicalize()?;
    let registry = root
        .join("tools/format-registry/Cargo.toml")
        .canonicalize()?;
    let mut web_graph = Graph::default();
    extend_graph(
        &mut web_graph,
        compiler::documents(
            &platform,
            Some("nook-wasm"),
            compiler::WEB_TARGET,
            &mut BTreeSet::new(),
            None,
        )?,
    )?;
    let web = web_graph.current_inventory(root)?;
    drop(web_graph);
    // Include native participants linked by the registry and ordinary library targets of
    // every platform workspace member, even a new crate omitted from the aggregate.
    let host = compiler::host_target()?;
    let mut native_graph = Graph::default();
    let mut documented = BTreeSet::new();
    extend_graph(
        &mut native_graph,
        compiler::documents(
            &registry,
            Some("nook-format-registry"),
            &host,
            &mut documented,
            None,
        )?,
    )?;
    extend_graph(
        &mut native_graph,
        compiler::documents(&platform, None, &host, &mut documented, None)?,
    )?;
    let native = native_graph.current_inventory(root)?;
    reconcile_targets(web, native)
}

fn reconcile_targets(
    web: Vec<DiscoveredType>,
    native: Vec<DiscoveredType>,
) -> Result<Vec<DiscoveredType>> {
    let mut all: BTreeMap<String, DiscoveredType> = BTreeMap::new();
    for item in web.into_iter().chain(native) {
        if let Some(first) = all.get(&item.rust_type) {
            if first.id != item.id
                || first.version != item.version
                || first.wire != item.wire
                || first.historical != item.historical
                || first.formats != item.formats
            {
                return Err(err(format!(
                    "native and WebAssembly contracts disagree for {}",
                    item.rust_type
                )));
            }
        } else {
            all.insert(item.rust_type.clone(), item);
        }
    }
    Ok(all.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_app_common::ObjectId;
    use semver::Version;
    use std::process::Command;

    #[test]
    fn shared_models_must_have_the_same_native_and_wasm_contract() -> Result<()> {
        let model = |rust_type: &str, wire: &str| DiscoveredType {
            id: ObjectId::VaultEvent,
            version: Version::new(1, 0, 0),
            historical: vec![],
            type_kind: TypeKind::Struct,
            rust_type: rust_type.into(),
            archive_path: rust_type.into(),
            formats: vec![],
            wire: json!(wire),
        };
        let all = reconcile_targets(
            vec![model("shared", "contract")],
            vec![model("shared", "contract"), model("nativeOnly", "other")],
        )?;
        assert_eq!(all.len(), 2);
        let conflict = reconcile_targets(
            vec![model("shared", "contract")],
            vec![model("shared", "other")],
        )
        .err()
        .ok_or_else(|| err("expected mismatched target descriptor error"))?;
        assert!(
            conflict
                .to_string()
                .contains("native and WebAssembly contracts disagree for shared")
        );
        Ok(())
    }

    fn write(root: &Path, path: &str, body: &str) -> Result<()> {
        let path = root.join(path);
        fs::create_dir_all(
            path.parent()
                .ok_or_else(|| err("missing fixture directory"))?,
        )?;
        fs::write(path, body)?;
        Ok(())
    }

    fn compiler_graph(root: &Path, target: &str) -> Result<Graph> {
        let mut graph = Graph::default();
        for path in compiler::documents(
            &root.join("Cargo.toml"),
            Some("nook-wasm"),
            target,
            &mut BTreeSet::new(),
            Some(&root.join("target")),
        )? {
            document::add_document(&mut graph, &serde_json::from_slice(&fs::read(path)?)?)?;
        }
        graph.check_families()?;
        Ok(graph)
    }

    /// Compile real path dependencies with hidden, unreferenced private types. The compiler
    /// must distinguish two traits with the same short name and resolve a cross-crate alias.
    #[test]
    fn compiler_finds_private_impls_and_newly_reachable_unregistered_enum() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        write(
            root,
            "Cargo.toml",
            "[workspace]\nmembers=['app','models','common','orphan']\nresolver='2'",
        )?;
        write(
            root,
            "common/Cargo.toml",
            "[package]\nname='nook-app-common'\nversion='0.1.0'\nedition='2024'",
        )?;
        write(
            root,
            "common/src/lib.rs",
            r#"
pub mod versioned {
    pub enum ObjectId { VaultMetaRecord, DeviceMode, VaultName, VaultType, VaultEvent, VaultOperation }
    pub struct Revision<const MAJOR: u64, const MINOR: u64, const PATCH: u64>;
    pub struct Initial<T>(T);
    pub struct Next<H, T>(H, T);
    pub trait Versioned { type Family; type Revision; }
    pub trait VersionFamily { const ID: ObjectId; type History; }
}
"#,
        )?;
        write(
            root,
            "models/Cargo.toml",
            "[package]\nname='models'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nnook-app-common={path='../common'}\nserde={version='1',features=['derive']}",
        )?;
        write(
            root,
            "models/src/lib.rs",
            r#"
use nook_app_common::versioned::*;
#[doc(hidden)] struct PrivateV1;
enum PrivateVersions { V1(PrivateV1) }
impl Versioned for PrivateV1 { type Revision = Revision<1,0,0>; type Family = PrivateVersions; }
impl VersionFamily for PrivateVersions { const ID: ObjectId = ObjectId::VaultMetaRecord; type History = Initial<PrivateV1>; }
#[cfg(not(target_arch="wasm32"))] struct HostOnlyV1;
#[cfg(not(target_arch="wasm32"))] enum HostOnlyVersions { V1(HostOnlyV1) }
#[cfg(not(target_arch="wasm32"))] impl Versioned for HostOnlyV1 { type Revision = Revision<1,0,0>; type Family = HostOnlyVersions; }
#[cfg(not(target_arch="wasm32"))] impl VersionFamily for HostOnlyVersions { const ID: ObjectId = ObjectId::DeviceMode; type History = Initial<HostOnlyV1>; }
enum UnusedV1 { A }
enum UnusedVersions { V1(UnusedV1) }
impl Versioned for UnusedV1 { type Revision = Revision<1,0,0>; type Family = UnusedVersions; }
impl VersionFamily for UnusedVersions { const ID: ObjectId = ObjectId::VaultName; type History = Initial<UnusedV1>; }
pub enum UnregisteredV1 { A }
pub type Nested = Option<Vec<UnregisteredV1>>;
#[derive(serde::Serialize,serde::Deserialize)] enum OnlyOnWire { Tag }
#[derive(serde::Serialize,serde::Deserialize)] struct Skipped { #[serde(skip)] hidden:Option<OnlyOnWire> }
#[derive(serde::Serialize,serde::Deserialize)] struct ReadOnly { #[serde(skip_serializing)] hidden:Option<OnlyOnWire> }
#[derive(serde::Deserialize)] struct Wire(OnlyOnWire);
#[derive(serde::Deserialize)] #[serde(try_from="Wire")] pub struct Converted;
impl TryFrom<Wire> for Converted {type Error=String; fn try_from(_:Wire)->Result<Self,String>{Ok(Self)} }

pub mod unrelated {pub trait Versioned {} impl Versioned for super::UnregisteredV1 {}}
"#,
        )?;
        write(
            root,
            "app/Cargo.toml",
            "[package]\nname='nook-wasm'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nmodels={path='../models'}\nnook-app-common={path='../common'}",
        )?;
        write(
            root,
            "orphan/Cargo.toml",
            "[package]\nname='orphan'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nnook-app-common={path='../common'}",
        )?;
        write(
            root,
            "orphan/src/lib.rs",
            r#"use nook_app_common::versioned::*;
struct OtherwiseUnlinkedV1;
enum OtherwiseUnlinkedVersions { V1(OtherwiseUnlinkedV1) }
impl Versioned for OtherwiseUnlinkedV1 { type Revision = Revision<1,0,0>; type Family = OtherwiseUnlinkedVersions; }
impl VersionFamily for OtherwiseUnlinkedVersions { const ID: ObjectId = ObjectId::VaultType; type History = Initial<OtherwiseUnlinkedV1>; }"#,
        )?;
        let app = r#"
use nook_app_common::versioned::*;
pub struct RootV1(models::Nested);
pub enum RootVersions { V1(RootV1) }
impl Versioned for RootV1 { type Revision = Revision<1,0,0>; type Family = RootVersions; }
impl VersionFamily for RootVersions { const ID: ObjectId = ObjectId::VaultEvent; type History = Initial<RootV1>; }
"#;
        write(root, "app/src/lib.rs", app)?;
        let output = Command::new("cargo")
            .current_dir(root)
            .args(["generate-lockfile", "--offline"])
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let graph = compiler_graph(root, compiler::WEB_TARGET)?;
        let found: Vec<_> = graph.versions.keys().map(String::as_str).collect();
        assert_eq!(
            found,
            ["models::PrivateV1", "models::UnusedV1", "nook_wasm::RootV1"]
        );
        assert!(
            compiler_graph(root, &compiler::host_target()?)?
                .versions
                .contains_key("models::HostOnlyV1")
        );
        let mut workspace = Graph::default();
        extend_graph(
            &mut workspace,
            compiler::documents(
                &root.join("Cargo.toml"),
                None,
                &compiler::host_target()?,
                &mut BTreeSet::new(),
                Some(&root.join("target")),
            )?,
        )?;
        assert!(
            workspace
                .versions
                .contains_key("orphan::OtherwiseUnlinkedV1")
        );
        assert!(
            !graph
                .closure("models::Skipped", false)?
                .contains("models::OnlyOnWire")
        );
        assert!(
            graph
                .closure("models::ReadOnly", false)?
                .contains("models::OnlyOnWire")
        );
        let converted = inventory(root, &graph, &[("fixture", "models::Converted")])
            .err()
            .ok_or_else(|| err("expected missing converter enum"))?;
        assert!(
            converted
                .to_string()
                .contains("unregistered durable enum models::OnlyOnWire"),
            "{converted}"
        );
        let roots = [("fixture", "nook_wasm::RootV1")];
        let failure = inventory(root, &graph, &roots)
            .err()
            .ok_or_else(|| err("expected coverage error"))?;
        assert!(
            failure
                .to_string()
                .contains("unregistered durable enum models::UnregisteredV1"),
            "{failure}"
        );
        let models = fs::read_to_string(root.join("models/src/lib.rs"))?;
        let fixed = format!(
            r#"{models}
pub enum UnregisteredVersions {{ V1(UnregisteredV1) }}
impl Versioned for UnregisteredV1 {{ type Revision = Revision<1,0,0>; type Family = UnregisteredVersions; }}
impl VersionFamily for UnregisteredVersions {{ const ID: ObjectId = ObjectId::VaultOperation; type History = Initial<UnregisteredV1>; }}"#
        );
        write(root, "models/src/lib.rs", &fixed)?;
        let graph = compiler_graph(root, compiler::WEB_TARGET)?;
        let baseline = inventory(root, &graph, &roots)?;
        let current = baseline
            .iter()
            .find(|item| item.id == ObjectId::VaultEvent)
            .ok_or_else(|| err("missing versioned root"))?;
        assert_eq!(current.rust_type, "nook_wasm::RootV1");
        assert_eq!(current.wire["root"], "nook_wasm::Root");
        assert_eq!(
            current.wire["definitions"]["nook_wasm::Root"]["name"],
            "Root"
        );
        let by_id = |list: Vec<DiscoveredType>| {
            list.into_iter()
                .map(|item| (item.id, item.wire))
                .collect::<BTreeMap<_, _>>()
        };
        let before = by_id(baseline);
        write(
            root,
            "models/src/lib.rs",
            &fixed.replace(
                "enum UnregisteredV1 { A }",
                "enum UnregisteredV1 { A, B(String) }",
            ),
        )?;
        let after = by_id(inventory(
            root,
            &compiler_graph(root, compiler::WEB_TARGET)?,
            &roots,
        )?);
        assert_ne!(
            before[&ObjectId::VaultOperation],
            after[&ObjectId::VaultOperation]
        );
        assert_eq!(before[&ObjectId::VaultEvent], after[&ObjectId::VaultEvent]);
        assert_eq!(
            before[&ObjectId::VaultEvent]["definitions"]["models::Unregistered"]["versioned"],
            "vault-operation"
        );

        let two = r#"
use nook_app_common::versioned::*;
pub struct RootV1(models::Nested);
pub struct RootV2(models::Nested, u64);
pub enum RootVersions { V1(RootV1), V2(RootV2) }
impl Versioned for RootV1 { type Family = RootVersions; type Revision = Revision<1,0,0>; }
impl Versioned for RootV2 { type Family = RootVersions; type Revision = Revision<2,0,0>; }
impl VersionFamily for RootVersions {
    const ID: ObjectId = ObjectId::VaultEvent;
    type History = Next<Initial<RootV1>, RootV2>;
}
"#;
        write(root, "app/src/lib.rs", two)?;
        let mut graph = compiler_graph(root, compiler::WEB_TARGET)?;
        let selected = graph.check_families()?;
        assert_eq!(selected.get("nook_wasm::Root"), Some(&"nook_wasm::RootV2"));
        assert_eq!(
            graph.archive_path("nook_wasm::OtherV1"),
            "nook_wasm::OtherV1"
        );
        let objects = inventory(root, &graph, &[("fixture", "nook_wasm::RootV2")])?;
        let root = objects
            .iter()
            .find(|item| item.id == ObjectId::VaultEvent)
            .ok_or_else(|| err("missing live root"))?;
        assert_eq!(root.version, Version::new(2, 0, 0));
        assert_eq!(root.archive_path, "nook_wasm::RootV2");
        assert_eq!(root.historical.len(), 1);
        assert_eq!(root.historical[0].wire, before[&ObjectId::VaultEvent]);

        let family = "nook_wasm::RootVersions";
        let mut declaration = graph
            .families
            .remove(family)
            .ok_or_else(|| err("missing family"))?;
        assert!(graph.check_families().is_err());
        declaration.history.remove(0);
        graph.families.insert(family.into(), declaration);
        assert!(graph.check_families().is_err());
        let v1 = "nook_wasm::RootV1";
        graph
            .families
            .get_mut(family)
            .ok_or_else(|| err("missing family"))?
            .history
            .insert(0, v1.into());
        graph.check_families()?;
        let identity = graph.family(family)?.id;
        graph
            .families
            .get_mut(family)
            .ok_or_else(|| err("missing family"))?
            .id = ObjectId::VaultName;
        assert!(graph.check_families().is_err());
        graph
            .families
            .get_mut(family)
            .ok_or_else(|| err("missing family"))?
            .id = identity;
        graph.check_families()?;
        graph
            .versions
            .get_mut(v1)
            .ok_or_else(|| err("missing payload"))?
            .version = Version::new(2, 0, 0);
        assert!(graph.check_families().is_err());
        Ok(())
    }
}
