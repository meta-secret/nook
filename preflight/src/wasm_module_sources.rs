use crate::javascript_references::JavaScriptName;
use crate::scan_error::SyntaxSearch;
pub(crate) use bindings::DeclarationScope;
use inputs::ModuleSource;
pub(crate) use local_resolution::{ModuleResolutionFailure, ModuleSpecifier};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
pub(crate) use traversal::SymbolQuery;
use traversal::{CallableQuery, FactoryQuery, ModuleTraversal, SymbolTraversal};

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
    pub(crate) fn resolve(self) -> Result<ModuleSpecifier, ExportResolutionFailure> {
        let (_, path) = ModuleTraversal::default().any(&self);
        // A successful load binds the requested namespace in the caller's
        // project, including when its exports came through a local facade.
        path.map(|_| self.module.clone())
    }
}

impl SymbolQuery<'_> {
    pub(crate) fn resolve(self) -> Result<JavaScriptName, ExportResolutionFailure> {
        let (_, name) = SymbolTraversal::default().symbol(self);
        name.cloned()
    }

    pub(crate) fn callable_name(
        self,
        callable_names: &HashSet<JavaScriptName>,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        let (_, name) = SymbolTraversal::default().callable(CallableQuery {
            symbol: self,
            callable_names,
        });
        name
    }

    pub(crate) fn namespace(self) -> Result<ModuleSpecifier, ExportResolutionFailure> {
        let (_, namespace) = SymbolTraversal::default().namespace(self);
        namespace.map(|path| path.to_string_lossy().into_owned().into())
    }

    pub(crate) fn factory_return_type(
        self,
        wasm_type_names: &HashSet<JavaScriptName>,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        let (_, return_type) = SymbolTraversal::default().factory(FactoryQuery {
            symbol: self,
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

impl SyntaxSearch for ExportResolutionFailure {
    // Keep the first unreadable input reported by finish(), even when a
    // package miss came first. A cycle still outranks a plain shape mismatch.
    fn retain_cause(self, next: Self) -> Self {
        match self {
            Self::Read(_) | Self::Module(ModuleResolutionFailure::Unreadable(_)) => self,
            Self::Module(_) => match next {
                Self::Read(_) | Self::Module(ModuleResolutionFailure::Unreadable(_)) => next,
                Self::Module(_)
                | Self::NoMatchingFactory
                | Self::NoMatchingExport
                | Self::RepeatedExport => self,
            },
            Self::NoMatchingFactory | Self::NoMatchingExport | Self::RepeatedExport => match next {
                Self::Read(_) | Self::Module(_) | Self::RepeatedExport => next,
                Self::NoMatchingFactory | Self::NoMatchingExport => self,
            },
        }
    }
}
