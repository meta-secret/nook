//! Compile the application dependency graph and inventory all concrete Versioned implementations.
//! The durable-root traversal is independent of both per-crate registries and Rust imports.
mod compiler;
mod conversions;
mod document;
mod serde_model;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::{DiscoveredType, TypeKind};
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

impl Graph {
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
            let conversions = self.conversions.links(&path, &shape.definition["attrs"])?;
            for dependency in shape.links.iter().chain(&conversions) {
                // Rustdoc reports generic arguments separately. These wrappers have no local
                // implementations of their own and are the only opaque types in today's formats.
                if !matches!(
                    dependency.as_str(),
                    "alloc::string::String" | "alloc::vec::Vec" | "core::option::Option"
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
    let mut types = Vec::new();
    for (path, (id, version)) in &graph.versions {
        let shape = graph.shape(path)?;
        let type_kind = match shape.kind.as_str() {
            "enum" => TypeKind::Enum,
            "struct" => TypeKind::Struct,
            _ => return Err(err(format!("expected Versioned struct or enum at {path}"))),
        };
        let mut definitions = BTreeMap::new();
        for dependency in graph.closure(path, true)? {
            if dependency != *path
                && let Some((child, _)) = graph.versions.get(&dependency)
            {
                definitions.insert(dependency, json!({"versioned":child}));
                continue;
            }
            let value = if let Some(value) = descriptions.get(&dependency) {
                value
            } else {
                let sh = graph.shape(&dependency)?;
                let custom = crate::custom::wire(root, &dependency)
                    .map_err(|e| err(format!("{dependency}: {e}")))?;
                if graph.handwritten.contains(&dependency) && custom.is_none() {
                    return Err(err(format!(
                        "handwritten Serde implementation for {dependency} requires an explicit wire adapter"
                    )));
                }
                serde_model::check_hooks(&dependency, &sh.definition)?;
                let mut value = serde_model::definition(&sh.definition)?;
                if let Some(custom) = custom {
                    value["custom"] = custom;
                }
                descriptions.entry(dependency.clone()).or_insert(value)
            };
            definitions.insert(dependency, value.clone());
        }
        let wire = json!({"root":path,"definitions":definitions});
        let formats = families.get(path).into_iter().flatten().cloned().collect();
        types.push(DiscoveredType {
            id: id.clone(),
            version: version.clone(),
            rust_type: path.clone(),
            type_kind,
            formats,
            wire,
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
    let web = inventory(root, &web_graph, ROOTS)?;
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
    let native = inventory(root, &native_graph, ROOTS)?;
    let mut all: BTreeMap<String, DiscoveredType> = BTreeMap::new();
    for item in web.into_iter().chain(native) {
        if let Some(first) = all.get(&item.rust_type) {
            if first.id != item.id
                || first.version != item.version
                || first.wire != item.wire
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
mod tests;
