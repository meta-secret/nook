use super::bindings::{ImportOrigin, ModuleBindings, ModuleSyntax};
use super::exports::ExportCollector;
use super::local_resolution::{ModuleResolutionFailure, ModuleResolver};
#[cfg(test)]
use super::projects::{WebSurface, WebWorkspace};
use super::{ExportResolutionFailure, ForwardedExport, GENERATED_WASM_PATHS, WasmModuleSources};
use crate::javascript_literals::{JavaScriptLiteral, JavaScriptLiteralFailure};
#[cfg(test)]
use crate::javascript_references::ModuleSpecifier;
use crate::javascript_references::{CheckedSource, JavaScriptName, ScriptEnvironment, ScriptRoot};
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
use tree_sitter_typescript::{LANGUAGE_TSX, LANGUAGE_TYPESCRIPT};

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
    pub(super) imports: HashMap<JavaScriptName, ImportOrigin>,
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
        let (language, environment) = match path.extension().and_then(OsStr::to_str) {
            Some("tsx" | "jsx") => (LANGUAGE_TSX, ScriptEnvironment::Script),
            Some("cjs" | "cts") => (LANGUAGE_TYPESCRIPT, ScriptEnvironment::CommonJs),
            Some(_) | None => (LANGUAGE_TYPESCRIPT, ScriptEnvironment::Script),
        };
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&language.into())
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
        let source = CheckedSource::try_from(ScriptRoot {
            environment,
            root: JavaScriptLiteral {
                node: tree.root_node(),
                source,
            },
        })?;
        Ok(Self { source, tree })
    }
}

impl From<CheckedScript> for ParsedModule {
    fn from(script: CheckedScript) -> Self {
        let CheckedScript { source, tree } = script;
        let bindings = ModuleBindings::from(ModuleSyntax {
            node: tree.root_node(),
            source: &source,
        });
        let exports = ExportCollector {
            bindings: &bindings,
            exports: Vec::new(),
        }
        .collect(tree.root_node())
        .exports;
        let imports = bindings.imports;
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
    pub(super) fn observe_resolution(&self, error: ResolveError) -> ModuleResolutionFailure {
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
            | ResolveError::PackageImportNotDefined(..) => {
                return ModuleResolutionFailure::Resolve(error);
            }
            // This variant embeds the authored target text.
            ResolveError::InvalidPackageTarget(..) => ModuleReadFailure::InvalidPackageTarget,
            other => ModuleReadFailure::Resolution(other),
        };
        let failure = Arc::new(failure);
        self.unreadable.get_or_init(|| Arc::clone(&failure));
        ModuleResolutionFailure::Unreadable(failure)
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
    use super::{
        ModuleInputs, ModuleReadFailure, ModuleSource, ModuleSpecifier, ParsedModule, WebSurface,
        WebWorkspace,
    };
    use crate::javascript_literals::JavaScriptLiteralFailure;
    use crate::javascript_references::JavaScriptName;
    use crate::wasm_module_sources::bindings::{ForwardedMember, ImportOrigin};
    use crate::wasm_module_sources::local_resolution::ModuleResolutionFailure;
    use crate::wasm_module_sources::{ExportResolutionFailure, ForwardedExport, SymbolQuery};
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
    fn namespace_forwarding_distinguishes_a_quoted_star_from_a_namespace() -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let bridge = fixture.root.join("bridge.ts");
        fs::write(
            &bridge,
            r#"import { "*" as literal } from "$app-wasm";
               import * as namespace from "$app-wasm";
               export const fake = literal.generate_secret_id;
               export { namespace as api };"#,
        )?;
        let inputs = fixture.inputs(&[bridge])?;
        let consumer = fixture.consumer();
        let source = inputs.source(&consumer);
        assert!(matches!(
            SymbolQuery {
                module: &"./bridge".into(),
                exported_name: &"fake".into(),
                source_path: &source
            }
            .resolve(),
            Err(ExportResolutionFailure::NoMatchingExport)
        ));
        let namespace = (SymbolQuery {
            module: &"./bridge".into(),
            exported_name: &"api".into(),
            source_path: &source,
        })
        .namespace()?;
        assert_eq!(
            namespace.resolve(&source)?,
            ModuleSpecifier::from("$app-wasm").resolve(&source)?,
        );
        inputs.finish()?;
        Ok(())
    }

    #[test]
    fn empty_clause_and_explicit_local_exports_do_not_forward_wildcards() -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let empty = fixture.root.join("empty.ts");
        let bridge = fixture.root.join("bridge.ts");
        fs::write(&empty, "export {} from '$app-wasm';")?;
        fs::write(
            &bridge,
            "export * from '$app-wasm'; const local = 0; export { local as connect }; export const generate_secret_id = 0;",
        )?;
        let inputs = fixture.inputs(&[empty, bridge])?;
        let consumer = fixture.consumer();
        let source = inputs.source(&consumer);
        assert!(matches!(
            SymbolQuery {
                module: &"./empty".into(),
                exported_name: &"connect".into(),
                source_path: &source
            }
            .resolve(),
            Err(ExportResolutionFailure::NoMatchingExport)
        ));
        for name in ["connect", "generate_secret_id"] {
            assert!(matches!(
                SymbolQuery {
                    module: &"./bridge".into(),
                    exported_name: &name.into(),
                    source_path: &source
                }
                .resolve(),
                Err(ExportResolutionFailure::NoMatchingExport)
            ));
        }
        assert_eq!(
            SymbolQuery {
                module: &"./bridge".into(),
                exported_name: &"other".into(),
                source_path: &source
            }
            .resolve()?,
            JavaScriptName::from("other")
        );
        inputs.finish()?;
        Ok(())
    }

    #[test]
    fn malformed_explicit_names_and_sources_retain_the_literal_cause() -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let bridge = fixture.root.join("bridge.ts");
        for text in [
            r#"export { entry as "bad\uD800" } from "$app-wasm";"#,
            r#"import { entry } from "$app-wasm"; export { entry } from "bad\uD800";"#,
            r#"import * as api from "$app-wasm"; export default api["bad\uD800"];"#,
            r#"module.exports = { good: api.f, bad: api["bad\uD800"] };"#,
            r#"module.exports.named = require("bad\uD800").f;"#,
        ] {
            fs::write(&bridge, text)?;
            let Err(
                error @ ModuleReadFailure::StaticReference(JavaScriptLiteralFailure::QuotedLiteral(
                    _,
                )),
            ) = ParsedModule::read(&bridge)
            else {
                anyhow::bail!("expected a static module reference failure");
            };
            assert!(matches!(
                error.source().and_then(Error::source),
                Some(cause) if cause.is::<serde_json::Error>()
            ));
        }
        Ok(())
    }

    #[test]
    fn checked_declarators_keep_their_member_origins_and_independent_siblings() -> anyhow::Result<()>
    {
        let fixture = SourceFixture::create()?;
        let bridge = fixture.root.join("bridge.ts");
        fs::write(
            &bridge,
            r#"
            import * as api from "./library";
            export const { a } = api, local = 7, dynamic = api[index], picked = api["f\x6fo"];
            export let missing, last = api.bar;
            export { picked as renamed, last as last };
            export function* sequence() {}
            export class Local {}
        "#,
        )?;
        let module = ParsedModule::read(&bridge)?;
        let library = ModuleSpecifier::from("./library");
        assert_eq!(
            module.imports.get(&"picked".into()),
            Some(&ImportOrigin::Named(ForwardedMember {
                imported: "foo".into(),
                module: library.clone()
            }))
        );
        assert_eq!(
            module.exports,
            [
                ForwardedExport::Local {
                    exported: "a".into()
                },
                ForwardedExport::Local {
                    exported: "local".into()
                },
                ForwardedExport::Local {
                    exported: "dynamic".into()
                },
                ForwardedExport::Named {
                    exported: "picked".into(),
                    imported: "foo".into(),
                    module: library.clone()
                },
                ForwardedExport::Local {
                    exported: "missing".into()
                },
                ForwardedExport::Named {
                    exported: "last".into(),
                    imported: "bar".into(),
                    module: library.clone()
                },
                ForwardedExport::Named {
                    exported: "renamed".into(),
                    imported: "foo".into(),
                    module: library.clone()
                },
                ForwardedExport::Named {
                    exported: "last".into(),
                    imported: "bar".into(),
                    module: library
                },
                ForwardedExport::Local {
                    exported: "sequence".into()
                },
                ForwardedExport::Local {
                    exported: "Local".into()
                },
            ]
        );
        Ok(())
    }

    #[test]
    fn common_js_shares_member_evidence_without_leaking_nested_or_dynamic_requires()
    -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let bridge = fixture.root.join("bridge.cjs");
        fs::write(
            &bridge,
            r#"
            const api = require("./library");
            const shorthand = api.foo;
            const dynamic = require(name);
            function inspect(require) {
                const other = require("nook-wasm");
                module.exports.shadow = require("nook-wasm").shadow;
            }
            function setup(api) { exports.shadow = api.shadow; }
            function nested() { const hidden = require("other"); }
            module.exports = {
                local, unknown: other.fn, [name]: api.computed, ...rest, first: api.foo,
                ignored: api[key], hidden: hidden.fn, dynamic: dynamic.fn, shorthand
            };
            module.exports.latest = require("./another").bar;
            exports["last"] = api.last;
            exports.unrelated = local;
            module.exports = api;
        "#,
        )?;
        let module = ParsedModule::read(&bridge)?;
        let library = ModuleSpecifier::from("./library");
        assert_eq!(
            module.imports.get(&"api".into()),
            Some(&ImportOrigin::Namespace(library.clone()))
        );
        assert_eq!(
            module.exports,
            [
                ForwardedExport::Named {
                    exported: "first".into(),
                    imported: "foo".into(),
                    module: library.clone()
                },
                ForwardedExport::Named {
                    exported: "shorthand".into(),
                    imported: "foo".into(),
                    module: library.clone()
                },
                ForwardedExport::Named {
                    exported: "latest".into(),
                    imported: "bar".into(),
                    module: "./another".into()
                },
                ForwardedExport::Named {
                    exported: "last".into(),
                    imported: "last".into(),
                    module: library.clone()
                },
                ForwardedExport::CommonJs { module: library },
            ]
        );
        Ok(())
    }

    #[test]
    fn default_exports_follow_only_the_matching_syntax_and_import() -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let bridge = fixture.root.join("bridge.ts");
        for source in [
            "const fn = 0; export default fn;",
            "const fn = 0; export { fn as default };",
        ] {
            fs::write(&bridge, source)?;
            assert_eq!(
                ParsedModule::read(&bridge)?.exports,
                [ForwardedExport::LocalBinding {
                    exported: "default".into(),
                    local: "fn".into(),
                }]
            );
        }
        for source in [
            "export default class {};",
            "export default function* () {};",
            "export default function named() {};",
            "export default unknown.foo;",
            "import * as api from './library'; export default api[index];",
        ] {
            fs::write(&bridge, source)?;
            assert_eq!(
                ParsedModule::read(&bridge)?.exports,
                [ForwardedExport::Local {
                    exported: "default".into()
                }]
            );
        }
        for source in [
            "import { foo as local } from './library'; export default local;",
            "import * as api from './library'; export default api.foo;",
            "module.exports = require('./library').foo;",
        ] {
            fs::write(&bridge, source)?;
            assert_eq!(
                ParsedModule::read(&bridge)?.exports,
                [ForwardedExport::Named {
                    exported: "default".into(),
                    imported: "foo".into(),
                    module: "./library".into()
                }]
            );
        }
        Ok(())
    }

    #[test]
    fn incomplete_alias_and_source_never_select_a_local_import() -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let bridge = fixture.root.join("bridge.ts");
        for statement in ["export { entry as };", "export { entry } from ;"] {
            fs::write(
                &bridge,
                format!(
                    "import {{ entry }} from './library'; {statement} export {{ entry as valid }};"
                ),
            )?;
            let module = ParsedModule::read(&bridge)?;
            assert_eq!(
                module.exports,
                [ForwardedExport::Named {
                    exported: "valid".into(),
                    imported: "entry".into(),
                    module: "./library".into(),
                }],
                "{}",
                module.tree.root_node().to_sexp()
            );
        }
        Ok(())
    }

    #[test]
    fn wildcard_does_not_forward_a_default_but_common_js_replaces_the_whole_module()
    -> anyhow::Result<()> {
        let fixture = SourceFixture::create()?;
        let wildcard = fixture.root.join("star.ts");
        let replaced = fixture.root.join("replaced.cjs");
        let bridge = fixture.root.join("bridge.ts");
        fs::write(&bridge, "export { entry as default } from '$app-wasm';")?;
        fs::write(&wildcard, "export * from './bridge';")?;
        fs::write(&replaced, "module.exports = require('./bridge');")?;
        let inputs = fixture.inputs(&[wildcard, replaced, bridge])?;
        let consumer = fixture.consumer();
        let source = inputs.source(&consumer);
        let callable = HashSet::from(["entry".into()]);
        assert!(matches!(
            (SymbolQuery {
                module: &"./star".into(),
                exported_name: &"default".into(),
                source_path: &source
            })
            .callable_name(&callable),
            Err(ExportResolutionFailure::NoMatchingExport)
        ));
        assert_eq!(
            (SymbolQuery {
                module: &"./replaced.cjs".into(),
                exported_name: &"default".into(),
                source_path: &source
            })
            .callable_name(&callable)?,
            JavaScriptName::from("entry")
        );
        inputs.finish()?;
        Ok(())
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
        assert!(matches!(
            (SymbolQuery {
                module: &"./bridge".into(),
                exported_name: &"unlisted".into(),
                source_path: &source
            })
            .callable_name(&HashSet::new()),
            Err(ExportResolutionFailure::RepeatedExport)
        ));
        assert_eq!(
            SymbolQuery {
                module: &"./bridge".into(),
                exported_name: &"generate_secret_id".into(),
                source_path: &source
            }
            .resolve()?,
            JavaScriptName::from("generate_secret_id")
        );
        assert!(matches!(
            SymbolQuery {
                module: &"./bridge".into(),
                exported_name: &"connect".into(),
                source_path: &source
            }
            .resolve(),
            Err(ExportResolutionFailure::Module(
                ModuleResolutionFailure::Resolve(_)
            ))
        ));
        assert_eq!(
            SymbolQuery {
                module: &"./cycle".into(),
                exported_name: &"generate_secret_id".into(),
                source_path: &source
            }
            .resolve()?,
            JavaScriptName::from("generate_secret_id")
        );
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
        assert_eq!(
            SymbolQuery {
                module: &"$bridge".into(),
                exported_name: &"generate_secret_id".into(),
                source_path: &source
            }
            .resolve()?,
            JavaScriptName::from("generate_secret_id")
        );
        fs::write(&bridge, "export { generate_secret_id } from 'unrelated';")?;
        fixture.configuration("./missing.ts")?;
        let second = fixture.inputs(&files)?;
        let updated = ModuleSource {
            path: &consumer,
            inputs: &second,
        };
        assert!(matches!(
            SymbolQuery {
                module: &"./bridge".into(),
                exported_name: &"generate_secret_id".into(),
                source_path: &updated
            }
            .resolve(),
            Err(ExportResolutionFailure::Module(
                ModuleResolutionFailure::Resolve(_)
            ))
        ));
        assert!(matches!(
            ModuleSpecifier::from("$bridge").resolve(&updated),
            Err(ModuleResolutionFailure::Resolve(_))
        ));
        assert_eq!(
            SymbolQuery {
                module: &"$bridge".into(),
                exported_name: &"generate_secret_id".into(),
                source_path: &source
            }
            .resolve()?,
            JavaScriptName::from("generate_secret_id")
        );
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
            "export * from 'third-party'; export * from './broken'; export * from './other';",
        )?;
        fs::write(&broken, [0xff])?;
        fs::write(&unrelated, "export const unrelated = 0;")?;
        let inputs = fixture.inputs(&[bridge, broken, unrelated])?;
        let consumer = fixture.consumer();
        let source = inputs.source(&consumer);
        let Err(error) = (SymbolQuery {
            module: &"./bridge".into(),
            exported_name: &"generate_secret_id".into(),
            source_path: &source,
        })
        .callable_name(&HashSet::new()) else {
            anyhow::bail!("an unreadable dependency must fail the query");
        };
        assert!(
            error
                .source()
                .and_then(Error::source)
                .and_then(<dyn Error>::downcast_ref::<io::Error>)
                .is_some_and(|cause| cause.kind() == io::ErrorKind::InvalidData)
        );
        assert!(matches!(inputs.finish(), Err(error)
            if matches!(error.as_ref(), ModuleReadFailure::SourceRead { source, .. }
                if source.kind() == io::ErrorKind::InvalidData)));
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
        assert_eq!(
            SymbolQuery {
                module: &"../external".into(),
                exported_name: &"generate_secret_id".into(),
                source_path: &source
            }
            .resolve()?,
            JavaScriptName::from("generate_secret_id")
        );
        fs::remove_file(&external)?;
        assert!(matches!(
            SymbolQuery {
                module: &"../external".into(),
                exported_name: &"generate_secret_id".into(),
                source_path: &source
            }
            .resolve(),
            Err(ExportResolutionFailure::Read(_))
        ));
        Ok(())
    }
}
