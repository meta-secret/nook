//! Compile the application dependency graph and inventory all concrete Versioned implementations.
//! The durable-root traversal is independent of both per-crate registries and Rust imports.
mod compiler;
mod conversions;
mod document;
mod frozen;
mod nested;
mod serde_model;
mod source_span;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::{DiscoveredType, HistoricalPayload, TypeKind};
use document::{Graph, Link};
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
        "pendingSimpleGenesis",
        "nook_wasm::storage::identity_record::simple_genesis::PendingSimpleGenesis",
    ),
    (
        "pendingIdentityReconciliation",
        "nook_wasm::storage::identity_record::reconciliation::progress::PendingIdentityReconciliation",
    ),
    (
        "localIdentityRecovery",
        "nook_wasm::storage::identity_record::recovery::cleanup::LocalIdentityRecovery",
    ),
    (
        "identityDirectory",
        "nook_auth2::auth::identity_directory::IdentityDirectory",
    ),
    (
        "deviceAccessProfile",
        "nook_core::vault::device_access::DeviceAccessProfile",
    ),
    (
        "passkeySecret",
        "nook_core::secrets::secret_types::PasskeySecret",
    ),
    (
        "secretSearchCatalogBucket",
        "nook_core::vault::vault_search_catalog::SecretSearchCatalogBucket",
    ),
    (
        "githubCheckpoint",
        "nook_wasm::storage::github_events::discovery::checkpoint::GitHubCheckpoint",
    ),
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
        self.check_object_version_wire()?;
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
            if stop_at_versioned
                && shape.kind == "enum"
                && !self.versions.contains_key(&path)
                && !self.frozen_component((start, &path))
                && !self.identity_adapter(&path)?
            {
                return Err(err(format!(
                    "unregistered durable enum {path} in payload {start}"
                )));
            }
            let mut conversions = self.conversions.links(&path, &shape.definition["attrs"])?;
            // V1 predates the strict shared reader. Its original writer has no
            // such conversion. The live V2 descriptor includes the entire reader.
            if path == LEGACY_IDENTITY
                && stop_at_versioned
                && !conversions.remove(&Link::Concrete(IDENTITY_READER.into()))
            {
                return Err(err("missing strict identity reader for V1"));
            }
            for dependency in shape.links.iter().chain(&conversions) {
                let dependency = match dependency {
                    Link::Concrete(path) => path,
                    Link::Nested(name) => {
                        let family = self.nested_family(name)?;
                        if !stop_at_versioned {
                            queue.push(family.current.clone());
                        }
                        continue;
                    }
                };
                if dependency == "nook_app_common::versioned::Current" {
                    return Err(err(format!(
                        "durable type {start} reaches projected alias {path}; pin its concrete revision"
                    )));
                }
                if stop_at_versioned && self.versions.contains_key(dependency) {
                    self.fixed_child((start, &path, dependency))?;
                }
                // Rustdoc reports generic arguments separately. These wrappers have no local
                // implementations of their own and are the only opaque types in today's formats.
                if !matches!(
                    dependency.as_str(),
                    "alloc::string::String"
                        | "alloc::vec::Vec"
                        | "alloc::collections::btree::map::BTreeMap"
                        | "core::option::Option"
                        | "semver::Version"
                        | document::OBJECT_VERSION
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
            if graph.shape(&path)?.kind == "enum"
                && !graph.versions.contains_key(&path)
                && !graph.frozen_component((start, &path))
                && !graph.identity_adapter(&path)?
            {
                return Err(err(format!(
                    "unregistered durable enum {path} reachable from {family} via {start}: implement Versioned and list it in its owning crate"
                )));
            }
            if !graph.predates_directory_registration((family, start, &path))? {
                families.entry(path).or_default().insert(family.into());
            }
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
                let reader = crate::custom_events::EvidenceReader::validate(&dependency)
                    .map_err(|e| err(format!("{dependency}: {e}")))?;
                if reader {
                    if !graph.derived_writers.contains(&dependency)
                        || !graph.deserializers.contains(&dependency)
                        || !graph.handwritten.contains(&dependency)
                    {
                        return Err(err(format!(
                            "{dependency} requires a derived writer and a strict map reader"
                        )));
                    }
                } else if graph.handwritten.contains(&dependency) && custom.is_none() {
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
                graph.archive_references(&mut value)?;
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
        let mut wire = json!({"root":archive_path,"definitions":definitions});
        if let Some(tag) = graph.outer_tag(declaration)? {
            wire["envelope"] = tag;
        } else if let Some(namespace) = crate::custom::RecordNamespace(root)
            .describe((path, declaration.version))
            .map_err(|error| err(format!("{path}: {error}")))?
        {
            wire["envelope"] = namespace;
        }
        payloads.insert(
            path.as_str(),
            HistoricalPayload {
                version: declaration.version,
                archive_path: archive_path.to_owned(),
                type_kind,
                wire,
            },
        );
    }
    let mut types = Vec::new();
    for (name, family) in &graph.families {
        let members = graph.payloads(name)?;
        let mut historical = members
            .iter()
            .map(|&member| {
                payloads
                    .remove(member)
                    .ok_or_else(|| err(format!("missing payload {member}")))
            })
            .collect::<Result<Vec<_>>>()?;
        let current = historical
            .pop()
            .ok_or_else(|| err("missing live payload"))?;
        // A signed ancestor can still reference V1 while a newly written
        // projection reaches this same identity through Nested<F>.
        let formats = members
            .iter()
            .filter_map(|&member| families.get(member))
            .flatten()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        types.push(DiscoveredType {
            id: family.id,
            version: current.version,
            rust_type: family.current.clone(),
            archive_path: current.archive_path,
            type_kind: current.type_kind,
            formats,
            wire: current.wire,
            historical,
        });
    }
    Ok(types)
}

fn extend_graph(graph: &mut Graph, documents: Vec<compiler::Document>) -> Result<()> {
    for document in documents {
        let value: Value = serde_json::from_slice(&fs::read(&document.file)?)?;
        document::add_document(graph, (&value, &document.workspace))
            .map_err(|e| err(format!("{}: {e}", document.file.display())))?;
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
    use nook_app_common::{ObjectId, ObjectVersion};
    use std::process::Command;

    #[test]
    fn shared_models_must_have_the_same_native_and_wasm_contract() -> Result<()> {
        let model = |rust_type: &str, wire: &str| DiscoveredType {
            id: ObjectId::VaultEvent,
            version: ObjectVersion::new(1),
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
        extend_graph(
            &mut graph,
            compiler::documents(
                &root.join("Cargo.toml"),
                Some("nook-wasm"),
                target,
                &mut BTreeSet::new(),
                Some(&root.join("target")),
            )?,
        )?;
        graph.check_families()?;
        Ok(graph)
    }

    const FIXTURE_COMMON: &str = r#"
pub mod versioned {
    pub struct ObjectVersion(core::num::NonZeroU32);
    impl ObjectVersion {
        pub const fn new(value: u32) -> Self {
            Self(core::num::NonZeroU32::new(value).expect("positive version"))
        }
    }
    pub enum ObjectId { VaultMetaRecord, DeviceMode, VaultName, VaultType, VaultEvent, VaultOperation }
    pub mod nested {
        pub struct Nested<F>(super::ObjectVersion, F);
        pub struct Reader;
        impl Reader {
            pub fn variant<F, V>(&self, _: fn(V) -> F) -> Result<(), ()> { Ok(()) }
        }
        pub trait ReadNested: super::VersionFamily {
            const CURRENT_VARIANT: fn(Self::Current) -> Self;
            fn read_older(_: &mut Reader) -> Result<(), ()> { Ok(()) }
        }
    }
    pub type Current<T> = <T as VersionFamily>::Current;
    pub trait Versioned: Sized {
        type Family;
        const VERSION: ObjectVersion;
        fn upgrade<T: Versioned<Family = Self::Family> + From<Self>>(self) -> T { T::from(self) }
    }
    pub trait VersionFamily: Sized {
        const ID: ObjectId;
        type Current: Versioned;
        const CURRENT: ObjectVersion = Self::Current::VERSION;
        #[must_use]
        fn curr(self) -> Current<Self>;
        fn advance(self) -> Self { self }
    }
}
"#;

    #[test]
    fn child_only_upgrade_keeps_a_parent_with_nested_containers_byte_identical() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        write(
            root,
            "Cargo.toml",
            "[workspace]\nmembers=['app','common']\nresolver='2'",
        )?;
        write(
            root,
            "common/Cargo.toml",
            "[package]\nname='nook-app-common'\nversion='0.1.0'\nedition='2024'",
        )?;
        write(root, "common/src/lib.rs", FIXTURE_COMMON)?;
        write(
            root,
            "app/Cargo.toml",
            "[package]\nname='nook-wasm'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nnook-app-common={path='../common'}\nserde={version='1',features=['derive']}",
        )?;
        let source = r#"
use nook_app_common::versioned::{*,nested::Nested};
#[derive(serde::Serialize)] struct ChildV1(String);
impl Versioned for ChildV1 { const VERSION: ObjectVersion = ObjectVersion::new(1); type Family=ChildVersions; }
#[derive(serde::Serialize)] #[serde(untagged)]
enum ChildVersions { V1(ChildV1) }
impl nested::ReadNested for ChildVersions { const CURRENT_VARIANT: fn(Self::Current) -> Self = Self::V1; }
impl VersionFamily for ChildVersions {
    const ID: ObjectId = ObjectId::VaultName;
    type Current = ChildV1;
    fn curr(self) -> Current<Self> { let Self::V1(child) = self; child }
}
struct ParentV1 { children: Option<Vec<Nested<ChildVersions>>> }
impl Versioned for ParentV1 { const VERSION: ObjectVersion = ObjectVersion::new(1); type Family=ParentVersions; }
enum ParentVersions { V1(ParentV1) }
impl VersionFamily for ParentVersions {
    const ID: ObjectId = ObjectId::VaultEvent;
    type Current = ParentV1;
    fn curr(self) -> Current<Self> { let Self::V1(parent) = self; parent }
}
struct Foreign;
"#;
        write(root, "app/src/lib.rs", source)?;
        let output = Command::new("cargo")
            .current_dir(root)
            .args(["generate-lockfile", "--offline"])
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let discover = |text: &str| -> Result<BTreeMap<ObjectId, DiscoveredType>> {
            write(root, "app/src/lib.rs", text)?;
            let graph = compiler_graph(root, compiler::WEB_TARGET)?;
            let records = inventory(root, &graph, &[("project", "nook_wasm::ParentV1")])?;
            Ok(records
                .into_iter()
                .map(|record| (record.id, record))
                .collect())
        };
        let before = discover(source)?;
        let reader = "fn read_older(reader: &mut nested::Reader) -> Result<(), ()> { reader.variant(Self::V1) }";
        let curr = "match self { Self::V1(child) => child.upgrade(), Self::V2(child) => child }";
        let advance = r#"fn advance(self) -> Self {
        match self { Self::V1(child) => Self::V2(child.upgrade()), current @ Self::V2(_) => current }
    }"#;
        let upgraded = source
            .replace("V1(ChildV1)", "V1(ChildV1), V2(ChildV2)")
            .replace("= Self::V1;", &format!("= Self::V2; {reader}"))
            .replace("let Self::V1(child) = self; child", curr)
            .replace(
                "type Current = ChildV1;",
                &format!("type Current = ChildV2; {advance}"),
            )
            + r#"
#[derive(serde::Serialize)] enum ChildV2 { Named(String), Unnamed }
impl From<ChildV1> for ChildV2 { fn from(value: ChildV1) -> Self { Self::Named(value.0) } }
impl Versioned for ChildV2 { const VERSION: ObjectVersion = ObjectVersion::new(2); type Family=ChildVersions; }
"#;
        let after = discover(&upgraded)?;
        let parent = &after[&ObjectId::VaultEvent];
        assert_eq!(&before[&ObjectId::VaultEvent], parent);
        let field = &parent.wire["definitions"]["nook_wasm::Parent"]["body"]["fields"][0]["ty"];
        let element = &field["args"]["angle_bracketed"]["args"][0]["type"]["args"]["angle_bracketed"]
            ["args"][0]["type"];
        assert_eq!(
            element,
            &json!({"nested":"vault-name","encoding":"[version,payload]"})
        );
        let child = &after[&ObjectId::VaultName];
        assert_eq!(child.formats, ["project"]);
        assert_eq!(child.version, ObjectVersion::new(2));
        assert_eq!(child.historical[0].wire, before[&ObjectId::VaultName].wire);
        // Adjacent declared revisions need not be consecutive integers.
        let sparse = upgraded.replace("V2", "V4").replace("new(2)", "new(4)");
        assert_eq!(
            discover(&sparse)?[&ObjectId::VaultName].version,
            ObjectVersion::new(4)
        );
        let missing_conversion = upgraded
            .replace("child.upgrade()", "ChildV2::Named(child.0)")
            .replace("impl From<ChildV1> for ChildV2 { fn from(value: ChildV1) -> Self { Self::Named(value.0) } }", "");
        for (candidate, reason) in [
            (
                source.to_owned()
                    + "\nstruct ChildV2; impl Versioned for ChildV2 { const VERSION: ObjectVersion = ObjectVersion::new(2); type Family=ChildVersions; }",
                "no family owns",
            ),
            (
                source.replace(
                    "impl nested::ReadNested for ChildVersions { const CURRENT_VARIANT: fn(Self::Current) -> Self = Self::V1; }",
                    "",
                ),
                "requires ReadNested",
            ),
            (
                upgraded.replace("type Current = ChildV2;", "type Current = ChildV1;")
                    .replace(curr, "match self { Self::V1(child) => child, Self::V2(ChildV2::Named(s)) => ChildV1(s), Self::V2(ChildV2::Unnamed) => ChildV1(String::new()) }")
                    .replace("= Self::V2;", "= Self::V1;"),
                "final variant",
            ),
            (upgraded.replace(reader, ""), "requires read_older"),
            (
                upgraded.replace("reader.variant(Self::V1)", "reader.variant(Self::V2)"),
                "requires read_older",
            ),
            (
                upgraded.replace("reader.variant(Self::V1)", "reader.variant(Self::V1)?; reader.variant(Self::V1)"),
                "duplicate historical",
            ),
            (
                upgraded.replace("reader.variant(Self::V1)", "reader.variant(Self::V1)?; reader.variant(Self::V2)"),
                "requires read_older",
            ),
            (
                upgraded.replace(
                    "type Current = ChildV2;",
                    "type Current = ChildV2; const CURRENT: ObjectVersion = ObjectVersion::new(1);",
                ),
                "derive CURRENT",
            ),
            (
                upgraded.replace("V1(ChildV1), V2(ChildV2)", "V2(ChildV2), V1(ChildV1)"),
                "invalid revision",
            ),
            (upgraded.replace(advance, ""), "missing advance"),
            (missing_conversion, "missing adjacent From"),
            (
                upgraded.clone()
                    + "\nimpl From<ParentV1> for ChildV2 { fn from(_: ParentV1) -> Self { Self::Unnamed } }",
                "foreign conversion",
            ),
            (
                upgraded.clone()
                    + "\nimpl From<ChildV2> for ChildV1 { fn from(_: ChildV2) -> Self { Self(String::new()) } }",
                "non-adjacent",
            ),
        ] {
            let error = discover(&candidate).expect_err("malformed enum family");
            assert!(error.to_string().contains(reason), "{reason}: {error}");
        }
        for invalid in [
            source.replace("Nested<ChildVersions>", "Nested<Foreign>"),
            source.replace("Nested<ChildVersions>", "Nested<ChildV1>"),
            source.replace("Nested<ChildVersions>", "Current<ChildVersions>"),
            source.replace("Nested<ChildVersions>", "ChildV1"),
            source.replace("Nested<ChildVersions>", "Wrapper")
                + "\nstruct Wrapper { child: ChildV1 }",
            source.replace("Nested<ChildVersions>", "ChildVersions"),
            source.replace("#[serde(untagged)]", ""),
            source.replace("V1(ChildV1)", "V1(Foreign)"),
            source.replace("V1(ChildV1)", "V1(ChildV1, ChildV1)"),
            source.replace("V1(ChildV1)", "V1{child:ChildV1}"),
            source.replace("V1(ChildV1)", "V1(ChildV1), V2(ChildV1)"),
            source.replace(
                "const VERSION: ObjectVersion = ObjectVersion::new(1);",
                "const VERSION: ObjectVersion = ObjectVersion::new(0);",
            ),
            upgraded.replace("V1(ChildV1), V2(ChildV2)", "V1(ChildV1)"),
            upgraded.replace("type Family=ChildVersions;", "type Family=ParentVersions;"),
        ] {
            assert!(
                discover(&invalid).is_err(),
                "accepted malformed child: {invalid}"
            );
        }
        Ok(())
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
        write(root, "common/src/lib.rs", FIXTURE_COMMON)?;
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
impl Versioned for PrivateV1 { /* café 本 */ const VERSION: ObjectVersion = ObjectVersion::new(1); type Family = PrivateVersions; }
impl VersionFamily for PrivateVersions {
    const ID: ObjectId = ObjectId::VaultMetaRecord; type Current = PrivateV1;
    fn curr(self) -> Current<Self> { let Self::V1(value) = self; value }
}
#[cfg(not(target_arch="wasm32"))] struct HostOnlyV1;
#[cfg(not(target_arch="wasm32"))] enum HostOnlyVersions { V1(HostOnlyV1) }
#[cfg(not(target_arch="wasm32"))] impl Versioned for HostOnlyV1 { const VERSION: ObjectVersion = ObjectVersion::new(1); type Family = HostOnlyVersions; }
#[cfg(not(target_arch="wasm32"))] impl VersionFamily for HostOnlyVersions {
    const ID: ObjectId = ObjectId::DeviceMode; type Current = HostOnlyV1;
    fn curr(self) -> Current<Self> { let Self::V1(value) = self; value }
}
enum UnusedV1 { A }
enum UnusedVersions { V1(UnusedV1) }
impl Versioned for UnusedV1 { const VERSION: ObjectVersion = ObjectVersion::new(1); type Family = UnusedVersions; }
impl VersionFamily for UnusedVersions {
    const ID: ObjectId = ObjectId::VaultName; type Current = UnusedV1;
    fn curr(self) -> Current<Self> { let Self::V1(value) = self; value }
}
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
impl Versioned for OtherwiseUnlinkedV1 { const VERSION: ObjectVersion = ObjectVersion::new(1); type Family = OtherwiseUnlinkedVersions; }
impl VersionFamily for OtherwiseUnlinkedVersions {
    const ID: ObjectId = ObjectId::VaultType; type Current = OtherwiseUnlinkedV1;
    fn curr(self) -> Current<Self> { let Self::V1(value) = self; value }
}"#,
        )?;
        let app = r#"
use nook_app_common::versioned::*;
pub struct RootV1(models::Nested);
pub enum RootVersions { V1(RootV1) }
impl Versioned for RootV1 { const VERSION: ObjectVersion = ObjectVersion::new(1); type Family = RootVersions; }
impl VersionFamily for RootVersions {
    const ID: ObjectId = ObjectId::VaultEvent; type Current = RootV1;
    fn curr(self) -> Current<Self> { let Self::V1(value) = self; value }
}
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
impl Versioned for UnregisteredV1 {{ const VERSION: ObjectVersion = ObjectVersion::new(1); type Family = UnregisteredVersions; }}
impl VersionFamily for UnregisteredVersions {{
    const ID: ObjectId = ObjectId::VaultOperation; type Current = UnregisteredV1;
    fn curr(self) -> Current<Self> {{ let Self::V1(value) = self; value }}
}}"#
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
pub struct RootV2(u64);
pub enum RootVersions { V1(RootV1), V2(RootV2) }
impl Versioned for RootV1 { type Family = RootVersions; const VERSION: ObjectVersion = ObjectVersion::new(1); }
impl Versioned for RootV2 { type Family = RootVersions; const VERSION: ObjectVersion = ObjectVersion::new(2); }
impl VersionFamily for RootVersions {
    const ID: ObjectId = ObjectId::VaultEvent;
    type Current = RootV2;
    fn curr(self) -> Current<Self> {
        match self { Self::V1(old) => old.upgrade(), Self::V2(value) => value }
    }
    fn advance(self) -> Self {
        match self { Self::V1(old) => Self::V2(old.upgrade()), current @ Self::V2(_) => current }
    }
}
impl From<RootV1> for RootV2 {
    fn from(old: RootV1) -> Self { Self(u64::from(old.0.is_some())) }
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
        assert_eq!(root.version, ObjectVersion::new(2));
        assert_eq!(root.archive_path, "nook_wasm::RootV2");
        assert_eq!(root.historical.len(), 1);
        assert_eq!(root.historical[0].wire, before[&ObjectId::VaultEvent]);

        let family = "nook_wasm::RootVersions";
        let mut declaration = graph
            .families
            .remove(family)
            .ok_or_else(|| err("missing family"))?;
        assert!(graph.check_families().is_err());
        declaration.current = "nook_wasm::RootV1".into();
        graph.families.insert(family.into(), declaration);
        assert!(graph.check_families().is_err());
        let v1 = "nook_wasm::RootV1";
        graph
            .families
            .get_mut(family)
            .ok_or_else(|| err("missing family"))?
            .current = "nook_wasm::RootV2".into();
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
            .version = ObjectVersion::new(2);
        assert!(graph.check_families().is_err());
        Ok(())
    }
}
