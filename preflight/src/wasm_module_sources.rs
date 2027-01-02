use crate::javascript_references::JavaScriptName;
use crate::scan_error::SyntaxSearch;
use inputs::ModuleSource;
pub(crate) use local_resolution::ModuleSpecifier;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use traversal::{CallableQuery, FactoryQuery, ModuleTraversal, SymbolQuery, SymbolTraversal};

mod bindings;
mod commonjs;
mod exports;
mod factory;
pub(crate) mod inputs;
mod local_resolution;
pub(crate) mod projects;
mod traversal;

pub struct WasmModuleSources<'scan> {
    pub module: &'scan ModuleSpecifier,
    pub source_path: &'scan ModuleSource<'scan>,
}

const VAULT_WASM_PATH: &str = "nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm";

const GENERATED_WASM_PATHS: &[&str] = &[
    VAULT_WASM_PATH,
    "nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm",
];

const WASM_FACADE_PATHS: &[&str] = &[
    "nook-web-shared/src/vault-app/lib/nook",
    "nook-web-shared/src/vault-app/lib/auth/oauth-origin",
    "nook-web-shared/src/vault-app/lib/auth/providers",
    "nook-web-shared/src/vault-app/lib/vault/architecture-model",
    "nook-web-extension/src/lib/nook-wasm",
];

const MODULE_EXTENSIONS: &[&str] = &["ts", "tsx", "js", "jsx", "mts", "mjs", "cts", "cjs"];

#[derive(Clone, Debug, Eq, PartialEq)]
enum ForwardedExport {
    Local {
        exported: JavaScriptName,
    },
    LocalBinding {
        exported: JavaScriptName,
        local: JavaScriptName,
    },
    All {
        module: ModuleSpecifier,
    },
    CommonJs {
        module: ModuleSpecifier,
    },
    Named {
        exported: JavaScriptName,
        imported: JavaScriptName,
        module: ModuleSpecifier,
    },
    Namespace {
        exported: JavaScriptName,
        module: ModuleSpecifier,
    },
}

impl WasmModuleSources<'_> {
    pub fn is_wasm_callable_source(&self) -> bool {
        let (_, found) = ModuleTraversal::default().any(self);
        // Read and resolver failures are also recorded by ModuleInputs for finish().
        match found {
            Ok(_) => true,
            Err(
                ExportResolutionFailure::Read(_)
                | ExportResolutionFailure::Module(_)
                | ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::RepeatedExport
                | ExportResolutionFailure::NoMatchingExport,
            ) => false,
        }
    }
}

impl WasmModuleSources<'_> {
    pub(super) fn is_wasm_callable_export(
        module: &ModuleSpecifier,
        exported_name: &JavaScriptName,
        source_path: &ModuleSource<'_>,
    ) -> bool {
        Self::is_wasm_export(module, exported_name, source_path)
    }
}

impl WasmModuleSources<'_> {
    pub(super) fn wasm_callable_export_name(
        module: &ModuleSpecifier,
        exported_name: &JavaScriptName,
        source_path: &ModuleSource<'_>,
        callable_names: &HashSet<JavaScriptName>,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        let (_, name) = SymbolTraversal::default().callable(CallableQuery {
            symbol: SymbolQuery {
                module,
                exported_name,
                source_path,
            },
            callable_names,
        });
        name
    }
}

impl WasmModuleSources<'_> {
    pub(super) fn is_wasm_export(
        module: &ModuleSpecifier,
        exported_name: &JavaScriptName,
        source_path: &ModuleSource<'_>,
    ) -> bool {
        let (_, found) = SymbolTraversal::default().symbol(SymbolQuery {
            module,
            exported_name,
            source_path,
        });
        // Only a resolved binding is usable. ModuleInputs retains fatal
        // read and resolution errors for the enclosing scan to report.
        match found {
            Ok(()) => true,
            Err(
                ExportResolutionFailure::Read(_)
                | ExportResolutionFailure::Module(_)
                | ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::RepeatedExport
                | ExportResolutionFailure::NoMatchingExport,
            ) => false,
        }
    }
}

impl WasmModuleSources<'_> {
    pub(super) fn wasm_namespace_export_source(
        module: &ModuleSpecifier,
        exported_name: &JavaScriptName,
        source_path: &ModuleSource<'_>,
    ) -> Result<ModuleSpecifier, ExportResolutionFailure> {
        let (_, namespace) = SymbolTraversal::default().namespace(SymbolQuery {
            module,
            exported_name,
            source_path,
        });
        namespace.map(|path| path.to_string_lossy().into_owned().into())
    }
}

impl WasmModuleSources<'_> {
    pub(super) fn wasm_factory_return_type(
        module: &ModuleSpecifier,
        exported_name: &JavaScriptName,
        source_path: &ModuleSource<'_>,
        wasm_type_names: &HashSet<JavaScriptName>,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        let (_, return_type) = SymbolTraversal::default().factory(FactoryQuery {
            symbol: SymbolQuery {
                module,
                exported_name,
                source_path,
            },
            wasm_type_names,
        });
        return_type
    }
}

impl WasmModuleSources<'_> {
    fn local_forwarded_exports(
        path: &ModuleSource<'_>,
    ) -> Result<Vec<ForwardedExport>, ExportResolutionFailure> {
        Ok(path.inputs.module(path.path)?.exports.clone())
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ExportResolutionFailure {
    #[error("{0}")]
    Read(#[from] Arc<inputs::ModuleReadFailure>),
    #[error("no matching factory")]
    NoMatchingFactory,
    #[error("no matching export")]
    NoMatchingExport,
    #[error("repeated export")]
    RepeatedExport,
    #[error("{0}")]
    Module(#[from] local_resolution::ModuleResolutionFailure),
}

impl SyntaxSearch for ExportResolutionFailure {}
