use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{DiscoveryError, Result};

const TOOLCHAIN: &str = "+nightly-2026-08-20";
pub(super) const WEB_TARGET: &str = "wasm32-unknown-unknown";

#[derive(Deserialize)]
struct Metadata {
    workspace_root: PathBuf,
    packages: Vec<Package>,
    workspace_members: Vec<String>,
    resolve: Resolve,
    target_directory: PathBuf,
}

pub(super) struct Document {
    pub workspace: PathBuf,
    pub file: PathBuf,
}
#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    source: Option<String>,
    targets: Vec<Target>,
}
#[derive(Deserialize)]
struct Target {
    name: String,
    kind: Vec<String>,
}
#[derive(Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}
#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<Dependency>,
}
#[derive(Deserialize)]
struct Dependency {
    pkg: String,
    dep_kinds: Vec<DependencyKind>,
}
#[derive(Deserialize)]
struct DependencyKind {
    kind: Option<String>,
}

fn run(command: &mut Command) -> Result<Vec<u8>> {
    let output = command.output()?;
    if !output.status.success() {
        return Err(DiscoveryError(format!(
            "compiler inventory command {command:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(output.stdout)
}

/// Ask Cargo for the resolved dependency graph for precisely the target being documented.
/// Each path dependency's private items are documented as items of its own crate.
pub(super) fn documents(
    manifest: &Path,
    root_package: Option<&str>,
    target: &str,
    documented: &mut BTreeSet<String>,
    cache_root: Option<&Path>,
) -> Result<Vec<Document>> {
    let directory = manifest
        .parent()
        .ok_or_else(|| DiscoveryError("manifest has no parent".into()))?;
    let mut metadata = Command::new("cargo");
    metadata
        .current_dir(directory)
        .args([
            TOOLCHAIN,
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            target,
            "--manifest-path",
        ])
        .arg(manifest);
    let metadata: Metadata = serde_json::from_slice(&run(&mut metadata)?)?;
    let packages: BTreeMap<_, _> = metadata
        .packages
        .iter()
        .map(|p| (p.id.as_str(), p))
        .collect();
    let nodes: BTreeMap<_, _> = metadata
        .resolve
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n))
        .collect();
    let mut pending = match root_package {
        Some(root) => {
            let found = metadata
                .packages
                .iter()
                .filter(|p| p.name == root && p.source.is_none())
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>();
            if found.len() != 1 {
                return Err(DiscoveryError(format!(
                    "expected one local root package {root}"
                )));
            }
            found
        }
        None => metadata
            .workspace_members
            .iter()
            .map(String::as_str)
            .collect(),
    };
    let mut seen = BTreeSet::new();
    let mut libs = BTreeMap::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let node = nodes
            .get(id)
            .ok_or_else(|| DiscoveryError(format!("missing Cargo node {id}")))?;
        pending.extend(
            node.deps
                .iter()
                .filter(|d| d.dep_kinds.iter().any(|k| k.kind.is_none()))
                .map(|d| d.pkg.as_str()),
        );
        let package = packages
            .get(id)
            .ok_or_else(|| DiscoveryError(format!("missing Cargo package {id}")))?;
        if package.source.is_some() || documented.contains(id) {
            continue;
        }
        let target = package.targets.iter().find(|t| {
            t.kind.iter().any(|k| {
                matches!(
                    k.as_str(),
                    "lib" | "rlib" | "cdylib" | "staticlib" | "dylib"
                )
            })
        });
        if let Some(target) = target
            && libs.insert(target.name.replace('-', "_"), id).is_some()
        {
            return Err(DiscoveryError(format!(
                "ambiguous local library target {}",
                target.name
            )));
        }
    }
    if libs.is_empty() {
        return Ok(Vec::new());
    }
    // Rustdoc writes <crate>.json under target/<triple>/doc. Isolate checkouts
    // and distinct manifests even when CI gives all processes one CARGO_TARGET_DIR.
    let identity = hex::encode(Sha256::digest(
        manifest.canonicalize()?.as_os_str().as_encoded_bytes(),
    ));
    let target_dir = cache_root
        .unwrap_or(&metadata.target_directory)
        .join("format-registry-rustdoc")
        .join(identity);
    let mut docs = Command::new("cargo");
    docs.current_dir(directory).args([TOOLCHAIN, "doc", "--locked", "--no-deps", "--target", target, "--manifest-path"]).arg(manifest)
        .arg("--target-dir").arg(&target_dir)
        .env("RUSTDOCFLAGS", "-Z unstable-options --output-format json --document-private-items --document-hidden-items");
    for id in libs.values() {
        docs.arg("-p").arg(id);
    }
    run(&mut docs)?;
    documented.extend(libs.values().map(|id| (*id).to_owned()));
    Ok(libs
        .into_keys()
        .map(|name| Document {
            workspace: metadata.workspace_root.clone(),
            file: target_dir
                .join(target)
                .join("doc")
                .join(format!("{name}.json")),
        })
        .collect())
}

pub(super) fn host_target() -> Result<String> {
    let output = run(Command::new("rustc").args([TOOLCHAIN, "-vV"]))?;
    String::from_utf8_lossy(&output)
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .map(str::to_owned)
        .ok_or_else(|| DiscoveryError("missing rustc host triple".into()))
}
