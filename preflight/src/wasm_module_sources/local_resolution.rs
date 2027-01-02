use super::inputs::{ModuleReadFailure, ModuleSource};
use super::projects::{WebSurface, WebWorkspace};
use super::{
    Component, GENERATED_WASM_PATHS, MODULE_EXTENSIONS, OsStr, Path, PathBuf, WASM_FACADE_PATHS,
    WasmModuleSources,
};
use crate::ScanError;
use oxc_resolver::{
    ResolveError, ResolveOptions, Resolver, Restriction, TsConfig, TsconfigDiscovery,
    TsconfigOptions, TsconfigReferences,
};
use std::io;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, derive_more::From)]
#[from(String, &str)]
pub(crate) struct ModuleSpecifier(Rc<str>);

pub(super) struct ModuleResolver {
    resolver: Resolver,
    workspace: WebWorkspace,
    bindings: GeneratedBindings,
}

struct LoadedProject {
    resolver: Resolver,
    config: Arc<TsConfig>,
}

// Only standalone projects with a successfully loaded config can override
// a conventional binding name. Built-in projects use their selected entry.
enum GeneratedBindings {
    Declarations,
    AppTest,
    AppAlias,
    MockAuth,
    LocalOnly,
    Standalone(Arc<TsConfig>),
}

enum ModuleEntry {
    Authored,
    WasmDeclarations,
    WasmRuntime,
}

impl ModuleSpecifier {
    fn entry(&self, bindings: &GeneratedBindings) -> ModuleEntry {
        let Self(module) = self;
        let module: &str = module;
        match bindings {
            GeneratedBindings::Standalone(config)
                if matches!(module, "nook-wasm" | "$app-wasm")
                    && !config.resolve_path_alias_or_base_url(module).is_empty() =>
            {
                ModuleEntry::Authored
            }
            GeneratedBindings::Declarations | GeneratedBindings::Standalone(_) => match module {
                "nook-wasm" | "$app-wasm" => ModuleEntry::WasmDeclarations,
                _ => ModuleEntry::Authored,
            },
            GeneratedBindings::AppTest => match module {
                "nook-wasm" => ModuleEntry::WasmRuntime,
                "$app-wasm" => ModuleEntry::WasmDeclarations,
                _ => ModuleEntry::Authored,
            },
            GeneratedBindings::AppAlias => match module {
                "$app-wasm" => ModuleEntry::WasmDeclarations,
                _ => ModuleEntry::Authored,
            },
            GeneratedBindings::MockAuth => match module {
                "nook-wasm" => ModuleEntry::WasmRuntime,
                _ => ModuleEntry::Authored,
            },
            GeneratedBindings::LocalOnly => ModuleEntry::Authored,
        }
    }
}

impl WebWorkspace {
    pub(super) fn resolver(&self, surface: WebSurface) -> io::Result<ModuleResolver> {
        let (resolver, bindings) = match surface {
            WebSurface::StandaloneProject(path) => {
                let LoadedProject { resolver, config } = self.load_project(&path)?;
                (resolver, GeneratedBindings::Standalone(config))
            }
            WebSurface::Standalone => (self.local_resolver(), GeneratedBindings::Declarations),
            WebSurface::App => (
                self.load_project(&self.web.join("nook-web-app/config/tsconfig.paths.json"))?
                    .resolver,
                GeneratedBindings::Declarations,
            ),
            WebSurface::AppTest => (
                self.load_project(&self.web.join("nook-web-app/config/tsconfig.paths.json"))?
                    .resolver,
                GeneratedBindings::AppTest,
            ),
            WebSurface::Vault => (
                self.load_project(&self.web.join("nook-web-shared/config/tsconfig.paths.json"))?
                    .resolver,
                GeneratedBindings::AppAlias,
            ),
            WebSurface::Sentinel => (
                self.load_project(
                    &self
                        .web
                        .join("nook-vault-sentinel/config/tsconfig.paths.json"),
                )?
                .resolver,
                GeneratedBindings::AppAlias,
            ),
            WebSurface::Research => (
                self.load_project(
                    &self
                        .web
                        .join("nook-web-research/config/tsconfig.paths.json"),
                )?
                .resolver,
                GeneratedBindings::LocalOnly,
            ),
            WebSurface::ExtensionRuntime => (self.local_resolver(), GeneratedBindings::LocalOnly),
            WebSurface::MockAuth => (self.local_resolver(), GeneratedBindings::MockAuth),
        };
        Ok(ModuleResolver {
            resolver,
            workspace: self.clone(),
            bindings,
        })
    }

    fn local_resolver(&self) -> Resolver {
        Resolver::new(self.local_options())
    }

    fn load_project(&self, path: &Path) -> io::Result<LoadedProject> {
        let mut options = self.local_options();
        options.tsconfig = Some(TsconfigDiscovery::Manual(TsconfigOptions {
            config_file: path.to_path_buf(),
            references: TsconfigReferences::Disabled,
        }));
        let resolver = Resolver::new(options);
        let config =
            resolver
                .resolve_tsconfig(path)
                .map_err(|source| ScanError::TypeScriptProject {
                    path: path.to_path_buf(),
                    source,
                })?;
        Ok(LoadedProject { resolver, config })
    }

    fn local_options(&self) -> ResolveOptions {
        let mut options = ModuleResolver::options();
        let boundary = self.root.clone();
        options
            .restrictions
            .push(Restriction::Fn(Arc::new(move |path| {
                path.starts_with(&boundary)
            })));
        options
    }
}

impl ModuleResolver {
    fn options() -> ResolveOptions {
        ResolveOptions {
            extensions: MODULE_EXTENSIONS
                .iter()
                .map(|ext| format!(".{ext}"))
                .collect(),
            extension_alias: [
                ("js", &["ts", "tsx", "js"][..]),
                ("jsx", &["tsx", "jsx"]),
                ("mjs", &["mts", "mjs"]),
                ("cjs", &["cts", "cjs"]),
            ]
            .into_iter()
            .map(|(ext, targets)| {
                (
                    ext.to_owned(),
                    targets.iter().map(|ext| format!(".{ext}")).collect(),
                )
            })
            .collect(),
            // Third-party package code isn't authored WASM policy input.
            modules: Vec::new(),
            main_fields: Vec::new(),
            ..ResolveOptions::default()
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ModuleResolutionFailure {
    #[error("module source has no parent directory")]
    ParentlessSource,
    #[error("module is outside the repository")]
    OutsideRepository,
    #[error("could not resolve module")]
    Resolve(#[source] ResolveError),
    #[error("{0}")]
    Unreadable(#[source] Arc<ModuleReadFailure>),
}

impl ModuleSpecifier {
    pub(super) fn resolve(
        &self,
        source: &ModuleSource<'_>,
    ) -> Result<PathBuf, ModuleResolutionFailure> {
        let Self(module) = self;
        let module: &str = module;
        let resolver = &source.inputs.resolver;
        let parent = source
            .path
            .parent()
            .ok_or(ModuleResolutionFailure::ParentlessSource)?;
        // Generated WASM glue is deliberately absent in a sealed source checkout.
        // Its known Rust-owned identity remains valid before the artifact is built.
        match self.entry(&resolver.bindings) {
            ModuleEntry::WasmRuntime => {
                return Ok(resolver
                    .workspace
                    .web
                    .join(super::VAULT_WASM_PATH)
                    .with_extension("js"));
            }
            ModuleEntry::WasmDeclarations => {
                return Ok(resolver
                    .workspace
                    .web
                    .join(super::VAULT_WASM_PATH)
                    .with_extension("d.ts"));
            }
            ModuleEntry::Authored => {}
        }
        if module.starts_with('.') || Path::new(module).is_absolute() {
            let target = WasmModuleSources::normalize_local_module_path(&parent.join(module));
            if target.starts_with(&resolver.workspace.root)
                && GENERATED_WASM_PATHS.iter().any(|name| {
                    WasmModuleSources::strip_module_extension(target.clone()).ends_with(name)
                })
            {
                return Ok(target);
            }
        }
        let target = resolver
            .resolver
            .resolve(parent, module)
            .map_err(|error| source.inputs.observe_resolution(error))?
            .into_path_buf();
        if target.starts_with(&resolver.workspace.root) {
            Ok(target)
        } else {
            Err(ModuleResolutionFailure::OutsideRepository)
        }
    }
}

impl WasmModuleSources<'_> {
    pub(super) fn is_known_wasm_path(path: &Path) -> bool {
        GENERATED_WASM_PATHS
            .iter()
            .chain(WASM_FACADE_PATHS)
            .any(|name| path.ends_with(name))
    }
}

impl WasmModuleSources<'_> {
    pub(super) fn strip_module_extension(mut path: PathBuf) -> PathBuf {
        if let Some(name) = path
            .file_name()
            .and_then(OsStr::to_str)
            .and_then(|name| name.strip_suffix(".d.ts"))
        {
            return path.with_file_name(name);
        }
        if path
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|extension| MODULE_EXTENSIONS.contains(&extension))
        {
            path.set_extension("");
        }
        path
    }
}

impl WasmModuleSources<'_> {
    pub(super) fn normalize_local_module_path(path: &Path) -> PathBuf {
        let mut normalized = PathBuf::new();
        for component in path.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    normalized.pop();
                }
                component => normalized.push(component.as_os_str()),
            }
        }
        normalized
    }
}

#[cfg(test)]
mod tests {
    use super::super::inputs::{ModuleInputs, ModuleSource};
    use std::fs;

    use super::{ModuleSpecifier, WasmModuleSources};
    use crate::javascript_references::JavaScriptName;
    use crate::wasm_module_sources::SymbolQuery;

    #[test]
    fn follows_arbitrary_local_reexport_chains() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = &directory.path().canonicalize()?;
        fs::write(root.join("bridge.ts"), "export * from '$app-wasm';")?;
        let consumer = root.join("consumer.ts");
        fs::write(&consumer, "")?;
        assert_eq!(
            (WasmModuleSources {
                module: &"./bridge".into(),
                source_path: &ModuleSource {
                    path: &consumer,
                    inputs: &ModuleInputs::for_directory(root)?
                }
            })
            .resolve()?,
            ModuleSpecifier::from("./bridge")
        );
        directory.close()?;
        Ok(())
    }

    #[test]
    fn follows_import_then_export_facades() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = &directory.path().canonicalize()?;
        fs::write(
            root.join("bridge.ts"),
            "import { generate_secret_id as secret } from '$app-wasm'; export { secret as generate_secret_id };",
        )?;
        let consumer = root.join("consumer.ts");
        fs::write(&consumer, "")?;
        assert_eq!(
            SymbolQuery {
                module: &"./bridge".into(),
                exported_name: &"generate_secret_id".into(),
                source_path: &ModuleSource {
                    path: &consumer,
                    inputs: &ModuleInputs::for_directory(root)?
                }
            }
            .resolve()?,
            JavaScriptName::from("generate_secret_id")
        );
        directory.close()?;
        Ok(())
    }

    #[test]
    fn follows_commonjs_facade_exports() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = &directory.path().canonicalize()?;
        fs::write(
            root.join("bridge.cjs"),
            "module.exports = require('nook-wasm');",
        )?;
        let consumer = root.join("consumer.ts");
        fs::write(&consumer, "")?;
        assert_eq!(
            SymbolQuery {
                module: &"./bridge.cjs".into(),
                exported_name: &"generate_secret_id".into(),
                source_path: &ModuleSource {
                    path: &consumer,
                    inputs: &ModuleInputs::for_directory(root)?
                }
            }
            .resolve()?,
            JavaScriptName::from("generate_secret_id")
        );
        directory.close()?;
        Ok(())
    }
}
