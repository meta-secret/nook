#[path = "../../../nook-app/nook-platform/nook-i18n/src/release_routes.rs"]
mod release_routes;

use crate::catalogs::Catalogs;
use crate::render::{HEADER, Output, typescript_string};
use release_routes::ReleaseRoute;
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

#[derive(Debug, thiserror::Error)]
pub(crate) enum WebSurfaceError {
    #[error("conflicting release chooser route {0}")]
    ConflictingRoute(&'static str),
    #[error("cannot encode release routes: {0}")]
    EncodeRoutes(#[source] serde_json::Error),
    #[error("cannot read research labels: {0}")]
    ReadLabels(#[from] std::io::Error),
    #[error("cannot decode research labels: {0}")]
    DecodeLabels(#[source] serde_json::Error),
    #[error("cannot format research labels: {0}")]
    FormatLabels(#[from] std::fmt::Error),
}

pub(super) struct WebSurfaces<'a> {
    pub(super) root: &'a Path,
}

impl ReleaseRoute {
    fn verify(self) -> Result<(), WebSurfaceError> {
        for &path in self.relative_paths() {
            if Self::from_relative_path(path) != Some(self) {
                return Err(WebSurfaceError::ConflictingRoute(path));
            }
        }
        Ok(())
    }
}

impl WebSurfaces<'_> {
    pub(super) fn render(self) -> Result<Vec<Output>, WebSurfaceError> {
        let mut routes = Vec::new();
        for route in ReleaseRoute::ALL {
            route.verify()?;
            routes.push(serde_json::json!({
                "file": route.file(),
                "suffix": route.suffix(),
                "paths": route.relative_paths(),
            }));
        }
        let serialized =
            serde_json::to_string_pretty(&routes).map_err(WebSurfaceError::EncodeRoutes)? + "\n";
        let routes_output = self
            .root
            .join("nook-app/nook-web/nook-web-shared/config/generated-release-routes.json");
        Ok(vec![
            Output {
                path: routes_output,
                content: serialized,
            },
            self.research_labels()?,
        ])
    }

    /// The research workflow is an English-only experiment. Render its step labels at build time.
    fn research_labels(self) -> Result<Output, WebSurfaceError> {
        let feature = self
            .root
            .join("nook-app/nook-web/nook-web-research/src/experiments/vault-auth-workflow");
        let messages: BTreeMap<String, String> =
            serde_json::from_slice(&fs::read(feature.join("locales/en.json"))?)
                .map_err(WebSurfaceError::DecodeLabels)?;
        let mut source = format!("{HEADER}\nexport const VAULT_AUTH_STEPS = {{\n");
        for (name, label) in &messages {
            writeln!(
                source,
                "  {}: {},",
                Catalogs::pascal_case(name),
                typescript_string(label)
            )?;
        }
        source.push_str("} as const\n");
        Ok(Output {
            path: feature.join("_shared/generated-step-labels.ts"),
            content: source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_and_malformed_research_labels_are_distinct() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        assert!(matches!(
            WebSurfaces {root:root.path()}.research_labels(),
            Err(WebSurfaceError::ReadLabels(source)) if source.kind() == std::io::ErrorKind::NotFound
        ));
        let locales = root.path().join(
            "nook-app/nook-web/nook-web-research/src/experiments/vault-auth-workflow/locales",
        );
        fs::create_dir_all(&locales)?;
        fs::write(locales.join("en.json"), b"{")?;
        assert!(matches!(
            WebSurfaces {root:root.path()}.research_labels(),
            Err(WebSurfaceError::DecodeLabels(source)) if source.is_eof()
        ));
        Ok(())
    }
}
