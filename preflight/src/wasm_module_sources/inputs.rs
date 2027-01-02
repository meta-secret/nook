use super::local_resolution::ModuleResolver;
#[cfg(test)]
use super::projects::{WebSurface, WebWorkspace};
use super::{ExportResolutionFailure, ForwardedExport, GENERATED_WASM_PATHS, WasmModuleSources};
use crate::javascript_literals::{JavaScriptLiteral, JavaScriptLiteralFailure};
use crate::javascript_references::{CheckedSource, JavaScriptName, ModuleSpecifier};
use crate::rust_wasm_names::IndexedExports;
use crate::wasm_dynamic_aliases::WasmScript;
use crate::wasm_svelte_sources::SvelteScripts;
use crate::wasm_web_sources::WebSourceInventory;
use oxc_resolver::ResolveError;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use thiserror::Error;

type CachedModule = Result<Rc<ParsedModule>, Arc<ModuleReadFailure>>;

pub(super) enum ModuleSnapshot {
    Script(CachedModule),
    Component {
        instance: Box<CheckedScript>,
        module: Rc<ParsedModule>,
    },
}

pub(crate) struct ScriptInput<'a> {
    pub(crate) path: &'a Path,
    pub(crate) source: &'a str,
}

pub(crate) struct CheckedScript {
    source: CheckedSource,
    tree: tree_sitter::Tree,
}

impl TryFrom<&Path> for ModuleSnapshot {
    type Error = ModuleReadFailure;

    fn try_from(path: &Path) -> Result<Self, Self::Error> {
        match path.extension().and_then(OsStr::to_str) {
            Some("svelte") => {
                let SvelteScripts { instance, module } = SvelteScripts::try_from(path)?;
                Ok(Self::Component {
                    instance: Box::new(instance),
                    module: Rc::new(module.into()),
                })
            }
            _ => Ok(Self::Script(
                ParsedModule::read(path).map(Rc::new).map_err(Arc::new),
            )),
        }
    }
}

impl ModuleSnapshot {
    fn module(&self) -> CachedModule {
        match self {
            Self::Script(snapshot) => snapshot.clone(),
            Self::Component { module, .. } => Ok(Rc::clone(module)),
        }
    }
}

/// Parsed authored modules are shared by all application contexts in this scan.
pub(crate) struct ModuleInputs {
    pub(super) modules: Rc<HashMap<PathBuf, ModuleSnapshot>>,
    pub(super) resolver: ModuleResolver,
    // Probes may continue through other exports. Never publish findings when
    // a resolved authored dependency was unreadable, even outside the web tree.
    pub(super) unreadable: OnceCell<Arc<ModuleReadFailure>>,
}

pub(crate) struct ModuleSource<'scan> {
    pub(crate) path: &'scan Path,
    pub(crate) inputs: &'scan ModuleInputs,
}

pub(super) struct ParsedModule {
    pub(super) source: CheckedSource,
    pub(super) tree: tree_sitter::Tree,
    pub(super) imports: HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>,
    pub(super) exports: Vec<ForwardedExport>,
}

#[derive(Debug, Error)]
pub(crate) enum ModuleReadFailure {
    #[error("cannot read {}: {source}", .path.display())]
    SourceRead { path: PathBuf, source: io::Error },
    #[error("cannot initialize the parser for {}: {source}", .path.display())]
    Language {
        path: PathBuf,
        source: tree_sitter::LanguageError,
    },
    #[error("missing syntax tree for {}", .path.display())]
    ParseUnavailable { path: PathBuf },
    #[error("invalid static module reference")]
    StaticReference(#[from] JavaScriptLiteralFailure),
    #[error("invalid Svelte source range")]
    InvalidProjection,
    #[error("invalid script text")]
    ScriptText(#[from] std::str::Utf8Error),
    #[error("cannot resolve an authored module")]
    Resolution(#[source] ResolveError),
    #[error("invalid package target")]
    InvalidPackageTarget,
}

impl From<&ModuleReadFailure> for io::ErrorKind {
    fn from(cause: &ModuleReadFailure) -> Self {
        match cause {
            ModuleReadFailure::SourceRead { source, .. } => source.kind(),
            ModuleReadFailure::Language { .. } | ModuleReadFailure::Resolution(_) => Self::Other,
            ModuleReadFailure::ParseUnavailable { .. }
            | ModuleReadFailure::StaticReference(_)
            | ModuleReadFailure::InvalidProjection
            | ModuleReadFailure::ScriptText(_)
            | ModuleReadFailure::InvalidPackageTarget => Self::InvalidData,
        }
    }
}

impl ParsedModule {
    fn read(path: &Path) -> Result<Self, ModuleReadFailure> {
        let source = fs::read_to_string(path).map_err(|source| ModuleReadFailure::SourceRead {
            path: path.to_path_buf(),
            source,
        })?;
        let script = CheckedScript::try_from(ScriptInput {
            path,
            source: &source,
        })?;
        Ok(script.into())
    }
}

impl TryFrom<ScriptInput<'_>> for CheckedScript {
    type Error = ModuleReadFailure;

    fn try_from(input: ScriptInput<'_>) -> Result<Self, Self::Error> {
        let ScriptInput { path, source } = input;
        let language = match path.extension().and_then(|extension| extension.to_str()) {
            Some("tsx" | "jsx") => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Some(_) | None => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        };
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&language)
            .map_err(|source| ModuleReadFailure::Language {
                path: path.to_path_buf(),
                source,
            })?;
        let tree =
            parser
                .parse(source, None)
                .ok_or_else(|| ModuleReadFailure::ParseUnavailable {
                    path: path.to_path_buf(),
                })?;
        let source = CheckedSource::try_from(JavaScriptLiteral {
            node: tree.root_node(),
            source,
        })?;
        Ok(Self { source, tree })
    }
}

impl From<CheckedScript> for ParsedModule {
    fn from(script: CheckedScript) -> Self {
        let CheckedScript { source, tree } = script;
        let imports =
            WasmModuleSources::collect_imported_bindings(tree.root_node(), &source, HashMap::new());
        let exports = WasmModuleSources::collect_forwarded_exports(
            tree.root_node(),
            &source,
            &imports,
            Vec::new(),
        );
        Self {
            source,
            tree,
            imports,
            exports,
        }
    }
}

impl ModuleSource<'_> {
    pub(crate) fn check_script(&self, exports: &IndexedExports) -> io::Result<Vec<usize>> {
        let snapshot = self
            .inputs
            .modules
            .get(self.path)
            .ok_or(io::ErrorKind::NotFound)?;
        let mut lines = match snapshot {
            ModuleSnapshot::Script(_) => Vec::new(),
            ModuleSnapshot::Component { instance, .. } => WasmScript {
                source: &instance.source,
                tree: &instance.tree,
                source_path: self,
                exports,
            }
            .check(),
        };
        let module = snapshot
            .module()
            .map_err(|cause| io::Error::new(io::ErrorKind::from(cause.as_ref()), cause))?;
        lines.extend(
            WasmScript {
                source: &module.source,
                tree: &module.tree,
                source_path: self,
                exports,
            }
            .check(),
        );
        lines.sort_unstable();
        lines.dedup();
        Ok(lines)
    }
}

impl ModuleInputs {
    pub(crate) fn source<'scan>(&'scan self, path: &'scan Path) -> ModuleSource<'scan> {
        ModuleSource { path, inputs: self }
    }
    #[cfg(test)]
    pub(crate) fn for_directory(root: &Path) -> io::Result<Self> {
        Ok(Self {
            modules: Rc::default(),
            unreadable: OnceCell::new(),
            resolver: WebWorkspace::at(root)?.resolver(WebSurface::Standalone)?,
        })
    }

    pub(super) fn parse(
        files: impl Iterator<Item = PathBuf>,
    ) -> io::Result<HashMap<PathBuf, ModuleSnapshot>> {
        // A web component is an authored input. Optional generated modules keep
        // their original read result until a project actually requests them.
        files
            .map(|path| {
                let module =
                    ModuleSnapshot::try_from(path.as_path()).map_err(|cause| match cause {
                        ModuleReadFailure::StaticReference(error) => {
                            io::Error::from(crate::ScanError::StaticReference(error))
                        }
                        cause => io::Error::new(io::ErrorKind::from(&cause), cause),
                    })?;
                Ok((path, module))
            })
            .collect()
    }

    pub(super) fn module(&self, path: &Path) -> Result<Rc<ParsedModule>, ExportResolutionFailure> {
        let module = match self.modules.get(path) {
            Some(snapshot) => snapshot.module(),
            None => ModuleSnapshot::try_from(path)
                .map_err(Arc::new)
                .and_then(|snapshot| snapshot.module()),
        };
        let cause = match module {
            Ok(module) => return Ok(module),
            Err(cause) => cause,
        };
        let stem = WasmModuleSources::strip_module_extension(path.to_path_buf());
        if path
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(WebSourceInventory::is_supported_web_source_extension)
            && !GENERATED_WASM_PATHS
                .iter()
                .any(|generated| stem.ends_with(generated))
        {
            self.unreadable.get_or_init(|| Arc::clone(&cause));
        }
        Err(ExportResolutionFailure::Read(cause))
    }

    // Per-symbol searches legitimately miss external packages and unrelated
    // bindings. A resolver failure must still abort publication of findings.
    pub(super) fn observe_resolution(&self, error: &ResolveError) {
        let failure = match error {
            ResolveError::Ignored(_)
            | ResolveError::NotFound(_)
            | ResolveError::MatchedAliasNotFound(..)
            | ResolveError::Builtin { .. }
            | ResolveError::ExtensionAlias(..)
            | ResolveError::Specifier(_)
            | ResolveError::PathNotSupported(_)
            | ResolveError::InvalidModuleSpecifier(..)
            | ResolveError::PackagePathNotExported { .. }
            | ResolveError::PackageImportNotDefined(..) => return,
            // This variant embeds the authored target text.
            ResolveError::InvalidPackageTarget(..) => ModuleReadFailure::InvalidPackageTarget,
            other => ModuleReadFailure::Resolution(other.clone()),
        };
        self.unreadable.get_or_init(|| Arc::new(failure));
    }

    pub(crate) fn finish(self) -> Result<(), Arc<ModuleReadFailure>> {
        match self.unreadable.into_inner() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ModuleInputs, ModuleSource, ModuleSpecifier, WebSurface, WebWorkspace};
    use crate::wasm_module_sources::WasmModuleSources;
    use crate::wasm_module_sources::local_resolution::ModuleResolutionFailure;
    use std::cell::OnceCell;
    use std::collections::{BTreeMap, HashSet};
    use std::error::Error;
    use std::fs;
    use std::io;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::slice;
    use tempfile::TempDir;

    struct SourceFixture {
        directory: TempDir,
        root: PathBuf,
    }

    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct AliasConfiguration {
        compiler_options: AliasPaths,
    }

    #[derive(serde::Serialize)]
    struct AliasPaths {
        paths: BTreeMap<String, Vec<String>>,
    }

    impl SourceFixture {
        fn create() -> anyhow::Result<Self> {
            let directory = tempfile::tempdir()?;
            let root = directory.path().canonicalize()?.join("nook-web");
            fs::create_dir(&root)?;
            Ok(Self { directory, root })
        }

        fn inputs(&self, files: &[PathBuf]) -> anyhow::Result<ModuleInputs> {
            let config = self.root.join("tsconfig.json");
            let surface = match config.is_file() {
                true => WebSurface::StandaloneProject(config),
                false => WebSurface::Standalone,
            };
            Ok(ModuleInputs {
                modules: Rc::new(ModuleInputs::parse(files.iter().cloned())?),
                unreadable: OnceCell::new(),
                resolver: WebWorkspace::at(self.directory.path())?.resolver(surface)?,
            })
        }

        fn consumer(&self) -> PathBuf {
            self.root.join("consumer.ts")
        }

        fn configuration(&self, target: &str) -> anyhow::Result<()> {
            let configuration = AliasConfiguration {
                compiler_options: AliasPaths {
                    paths: BTreeMap::from([("$bridge".to_owned(), vec![target.to_owned()])]),
                },
            };
            fs::write(
                self.root.join("tsconfig.json"),
                serde_json::to_vec(&configuration)?,
            )?;
            Ok(())
        }
    }

    #[test]
    fn cached_cyclic_exports_keep_each_query_independent() -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let consumer = fixture.consumer();
        let bridge = fixture.root.join("bridge.ts");
        let cycle = fixture.root.join("cycle.ts");
        fs::write(&consumer, "")?;
        fs::write(
            &bridge,
            "export * from './cycle'; export { generate_secret_id } from '$app-wasm';",
        )?;
        fs::write(
            &cycle,
            "export * from './bridge'; export { connect } from 'socket-lib';",
        )?;
        let inputs = fixture.inputs(&[consumer.clone(), bridge, cycle])?;
        let source = ModuleSource {
            path: &consumer,
            inputs: &inputs,
        };
        assert!(WasmModuleSources::is_wasm_callable_export(
            &"./bridge".into(),
            &"generate_secret_id".into(),
            &source
        ));
        assert!(!WasmModuleSources::is_wasm_callable_export(
            &"./bridge".into(),
            &"connect".into(),
            &source
        ));
        assert!(WasmModuleSources::is_wasm_callable_export(
            &"./cycle".into(),
            &"generate_secret_id".into(),
            &source
        ));
        Ok(())
    }

    #[test]
    fn a_new_inventory_observes_replaced_module_and_configuration() -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let consumer = fixture.consumer();
        let bridge = fixture.root.join("bridge.ts");
        fs::write(&consumer, "")?;
        fs::write(&bridge, "export { generate_secret_id } from '$app-wasm';")?;
        fixture.configuration("./bridge.ts")?;
        let files = vec![consumer.clone(), bridge.clone()];
        let first = fixture.inputs(&files)?;
        let source = ModuleSource {
            path: &consumer,
            inputs: &first,
        };
        assert!(WasmModuleSources::is_wasm_callable_export(
            &"$bridge".into(),
            &"generate_secret_id".into(),
            &source
        ));
        fs::write(&bridge, "export { generate_secret_id } from 'unrelated';")?;
        fixture.configuration("./missing.ts")?;
        let second = fixture.inputs(&files)?;
        let updated = ModuleSource {
            path: &consumer,
            inputs: &second,
        };
        assert!(!WasmModuleSources::is_wasm_callable_export(
            &"./bridge".into(),
            &"generate_secret_id".into(),
            &updated
        ));
        assert!(matches!(
            ModuleSpecifier::from("$bridge").resolve(&updated),
            Err(ModuleResolutionFailure::Resolve(_))
        ));
        assert!(WasmModuleSources::is_wasm_callable_export(
            &"$bridge".into(),
            &"generate_secret_id".into(),
            &source
        ));
        Ok(())
    }

    #[test]
    fn a_resolved_module_keeps_the_original_read_failure_in_the_scan() -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let bridge = fixture.root.join("bridge.ts");
        fs::write(&bridge, [0xff])?;
        let inputs = fixture.inputs(slice::from_ref(&bridge))?;
        fs::remove_file(&bridge)?;
        let Err(failure) = inputs.module(&bridge) else {
            anyhow::bail!("invalid module must fail");
        };
        assert!(
            failure
                .source()
                .and_then(Error::source)
                .and_then(<dyn Error>::downcast_ref::<io::Error>)
                .is_some_and(|cause| cause.kind() == io::ErrorKind::InvalidData)
        );
        assert!(matches!(inputs.finish(), Err(error)
            if error.source().and_then(<dyn Error>::downcast_ref::<io::Error>)
                .is_some_and(|cause| cause.kind() == io::ErrorKind::InvalidData)));
        Ok(())
    }

    #[test]
    fn forwarded_exports_keep_the_original_read_error_across_siblings() -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let bridge = fixture.root.join("bridge.ts");
        let broken = fixture.root.join("broken.ts");
        let unrelated = fixture.root.join("other.ts");
        fs::write(
            &bridge,
            "export * from './broken'; export * from './other';",
        )?;
        fs::write(&broken, [0xff])?;
        fs::write(&unrelated, "export const unrelated = 0;")?;
        let inputs = fixture.inputs(&[bridge, broken, unrelated])?;
        let consumer = fixture.consumer();
        let source = inputs.source(&consumer);
        let Err(error) = WasmModuleSources::wasm_callable_export_name(
            &"./bridge".into(),
            &"generate_secret_id".into(),
            &source,
            &HashSet::new(),
        ) else {
            anyhow::bail!("an unreadable dependency must fail the query");
        };
        assert!(
            error
                .source()
                .and_then(Error::source)
                .and_then(<dyn Error>::downcast_ref::<io::Error>)
                .is_some_and(|cause| cause.kind() == io::ErrorKind::InvalidData)
        );
        assert!(inputs.finish().is_err());
        Ok(())
    }

    #[test]
    fn unreadable_preloads_and_unlisted_modules_keep_query_behavior() -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let consumer = fixture.consumer();
        fs::write(&consumer, "")?;
        fs::write(fixture.root.join("tsconfig.json"), "malformed")?;
        let Err(error) = fixture.inputs(&[]) else {
            anyhow::bail!("malformed tsconfig must fail");
        };
        assert!(
            error
                .chain()
                .any(|source| source.is::<oxc_resolver::ResolveError>())
        );
        fs::rename(
            fixture.root.join("tsconfig.json"),
            fixture.root.join("unused.json"),
        )?;
        let inputs = fixture.inputs(&[consumer.clone(), fixture.root.join("absent.ts")])?;
        let source = ModuleSource {
            path: &consumer,
            inputs: &inputs,
        };
        assert!(matches!(
            ModuleSpecifier::from("$missing").resolve(&source),
            Err(ModuleResolutionFailure::Resolve(_))
        ));
        let external = fixture.directory.path().join("external.ts");
        fs::write(&external, "export { generate_secret_id } from '$app-wasm';")?;
        assert!(WasmModuleSources::is_wasm_callable_export(
            &"../external".into(),
            &"generate_secret_id".into(),
            &source
        ));
        fs::remove_file(&external)?;
        assert!(!WasmModuleSources::is_wasm_callable_export(
            &"../external".into(),
            &"generate_secret_id".into(),
            &source
        ));
        Ok(())
    }
}
