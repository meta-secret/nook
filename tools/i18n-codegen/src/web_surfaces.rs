#[path = "../../../nook-app/nook-platform/nook-i18n/src/release_routes.rs"]
mod release_routes;

use crate::render::{HEADER, Output, pascal_case, typescript_string};
use release_routes::ReleaseRoute;
use std::{collections::BTreeMap, error::Error, fmt::Write, fs, path::Path};

pub(crate) fn outputs(root: &Path) -> Result<Vec<Output>, Box<dyn Error>> {
    let mut routes = Vec::new();
    for route in ReleaseRoute::ALL {
        for path in route.relative_paths() {
            if ReleaseRoute::from_relative_path(path) != Some(route) {
                return Err(format!("conflicting release chooser route {path}").into());
            }
        }
        routes.push(serde_json::json!({
            "file": route.file(),
            "suffix": route.suffix(),
            "paths": route.relative_paths(),
        }));
    }
    let serialized = serde_json::to_string_pretty(&routes)? + "\n";
    let routes_output =
        root.join("nook-app/nook-web/nook-web-shared/config/generated-release-routes.json");
    Ok(vec![(routes_output, serialized), research_labels(root)?])
}

/// The research workflow is an English-only experiment. Render its step labels at build time.
fn research_labels(root: &Path) -> Result<Output, Box<dyn Error>> {
    let feature =
        root.join("nook-app/nook-web/nook-web-research/src/experiments/vault-auth-workflow");
    let messages: BTreeMap<String, String> =
        serde_json::from_slice(&fs::read(feature.join("locales/en.json"))?)?;
    let mut source = format!("{HEADER}\nexport const VAULT_AUTH_STEPS = {{\n");
    for (name, label) in &messages {
        writeln!(
            source,
            "  {}: {},",
            pascal_case(name),
            typescript_string(label)
        )?;
    }
    source.push_str("} as const\n");
    Ok((feature.join("_shared/generated-step-labels.ts"), source))
}
