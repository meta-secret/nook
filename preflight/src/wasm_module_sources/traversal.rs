use super::factory::LocalFactory;
use super::inputs::ModuleSource;
use super::{ExportResolutionFailure, ForwardedExport, HashSet, PathBuf, WasmModuleSources};
use crate::javascript_references::{JavaScriptName, ModuleSpecifier};
use crate::scan_error::SyntaxSearch;

/// Each recursive branch returns its visited set before the next sibling starts.
#[derive(Default)]
pub(super) struct ModuleTraversal {
    modules: HashSet<PathBuf>,
}

#[derive(Default)]
pub(super) struct SymbolTraversal {
    symbols: HashSet<(PathBuf, JavaScriptName)>,
}

#[derive(Clone, Copy)]
pub(crate) struct SymbolQuery<'a> {
    pub(crate) module: &'a ModuleSpecifier,
    pub(crate) exported_name: &'a JavaScriptName,
    pub(crate) source_path: &'a ModuleSource<'a>,
}

#[derive(Clone, Copy)]
pub(super) struct CallableQuery<'a> {
    pub(super) symbol: SymbolQuery<'a>,
    pub(super) callable_names: &'a HashSet<JavaScriptName>,
}

#[derive(Clone, Copy)]
pub(super) struct FactoryQuery<'a> {
    pub(super) symbol: SymbolQuery<'a>,
    pub(super) wasm_type_names: &'a HashSet<JavaScriptName>,
}

enum ExportPrecedence {
    Explicit,
    Wildcard,
}

struct ExportSelection<'query> {
    name: &'query JavaScriptName,
    precedence: ExportPrecedence,
}

enum SymbolOrigin<'export> {
    Member {
        module: &'export ModuleSpecifier,
        imported: &'export JavaScriptName,
    },
    Namespace(&'export ModuleSpecifier),
    Local(&'export JavaScriptName),
    Unrelated,
}

impl<'query> SymbolQuery<'query> {
    fn select(&self, exports: &[ForwardedExport]) -> ExportSelection<'query> {
        let name = self.exported_name;
        let precedence = match exports.iter().any(|export| {
            matches!(export, ForwardedExport::Local { exported }
                | ForwardedExport::LocalBinding { exported, .. }
                | ForwardedExport::Named { exported, .. }
                | ForwardedExport::Namespace { exported, .. } if exported == name)
        }) {
            true => ExportPrecedence::Explicit,
            false => ExportPrecedence::Wildcard,
        };
        ExportSelection { name, precedence }
    }
}

impl ExportSelection<'_> {
    fn origin<'export>(&'export self, export: &'export ForwardedExport) -> SymbolOrigin<'export> {
        match export {
            ForwardedExport::Named {
                exported,
                imported,
                module,
            } if exported == self.name => SymbolOrigin::Member { module, imported },
            ForwardedExport::Namespace { exported, module } if exported == self.name => {
                SymbolOrigin::Namespace(module)
            }
            ForwardedExport::Local { exported } if exported == self.name => {
                SymbolOrigin::Local(exported)
            }
            ForwardedExport::LocalBinding { exported, local } if exported == self.name => {
                SymbolOrigin::Local(local)
            }
            // An ES star export never includes the default binding. CommonJS
            // replaces the whole object and can forward its callable default.
            ForwardedExport::All { module }
                if self.name != &"default"
                    && matches!(self.precedence, ExportPrecedence::Wildcard) =>
            {
                SymbolOrigin::Member {
                    module,
                    imported: self.name,
                }
            }
            ForwardedExport::CommonJs { module }
                if matches!(self.precedence, ExportPrecedence::Wildcard) =>
            {
                SymbolOrigin::Member {
                    module,
                    imported: self.name,
                }
            }
            ForwardedExport::All { .. }
            | ForwardedExport::CommonJs { .. }
            | ForwardedExport::Local { .. }
            | ForwardedExport::LocalBinding { .. }
            | ForwardedExport::Named { .. }
            | ForwardedExport::Namespace { .. } => SymbolOrigin::Unrelated,
        }
    }
}

impl ModuleTraversal {
    /// Return the resolved namespace of this import, even when the WASM
    /// export was reached through another module lower in the graph.
    pub(super) fn any(
        mut self,
        target: &WasmModuleSources<'_>,
    ) -> (Self, Result<PathBuf, ExportResolutionFailure>) {
        let resolved = match target.module.resolve(target.source_path) {
            Ok(path) => path,
            Err(failure) => return (self, Err(ExportResolutionFailure::Module(failure))),
        };
        if WasmModuleSources::is_known_wasm_path(&WasmModuleSources::strip_module_extension(
            resolved.clone(),
        )) {
            return (self, Ok(resolved));
        }
        if !self.modules.insert(resolved.clone()) {
            return (self, Err(ExportResolutionFailure::RepeatedExport));
        }
        let next = target.source_path.inputs.source(&resolved);
        let exports = match WasmModuleSources::local_forwarded_exports(&next) {
            Ok(exports) => exports,
            Err(error) => return (self, Err(error)),
        };
        let mut failure = ExportResolutionFailure::NoMatchingExport;
        for export in exports {
            let module = match export {
                ForwardedExport::Local { .. } | ForwardedExport::LocalBinding { .. } => continue,
                ForwardedExport::All { module }
                | ForwardedExport::CommonJs { module }
                | ForwardedExport::Named { module, .. }
                | ForwardedExport::Namespace { module, .. } => module,
            };
            let found;
            (self, found) = self.any(&WasmModuleSources {
                module: &module,
                source_path: &next,
            });
            match found {
                Ok(_) => return (self, Ok(resolved)),
                Err(error) => failure = failure.retain_cause(error),
            }
        }
        (self, Err(failure))
    }
}

impl SymbolTraversal {
    pub(super) fn symbol<'query>(
        mut self,
        query: SymbolQuery<'query>,
    ) -> (
        Self,
        Result<&'query JavaScriptName, ExportResolutionFailure>,
    ) {
        let SymbolQuery {
            module,
            exported_name,
            source_path,
        } = query;
        let resolved = match module.resolve(source_path) {
            Ok(path) => path,
            Err(failure) => return (self, Err(ExportResolutionFailure::Module(failure))),
        };
        if WasmModuleSources::is_known_wasm_path(&WasmModuleSources::strip_module_extension(
            resolved.clone(),
        )) {
            let found = match exported_name {
                name if name == &"default" => Err(ExportResolutionFailure::NoMatchingExport),
                _ => Ok(exported_name),
            };
            return (self, found);
        }
        if !self
            .symbols
            .insert((resolved.clone(), exported_name.to_owned()))
        {
            return (self, Err(ExportResolutionFailure::RepeatedExport));
        }
        let next = source_path.inputs.source(&resolved);
        let exports = match WasmModuleSources::local_forwarded_exports(&next) {
            Ok(exports) => exports,
            Err(error) => return (self, Err(error)),
        };
        let selection = query.select(&exports);
        let mut failure = ExportResolutionFailure::NoMatchingExport;
        for export in &exports {
            let SymbolOrigin::Member { module, imported } = selection.origin(export) else {
                continue;
            };
            let found;
            (self, found) = self.symbol(SymbolQuery {
                module,
                exported_name: imported,
                source_path: &next,
            });
            match found {
                // Expose this module's spelling, including renamed re-exports.
                Ok(_) => return (self, Ok(exported_name)),
                Err(error) => failure = failure.retain_cause(error),
            }
        }
        (self, Err(failure))
    }

    pub(super) fn callable(
        mut self,
        query: CallableQuery<'_>,
    ) -> (Self, Result<JavaScriptName, ExportResolutionFailure>) {
        let CallableQuery {
            symbol:
                SymbolQuery {
                    module,
                    exported_name,
                    source_path,
                },
            callable_names,
        } = query;
        let resolved = match module.resolve(source_path) {
            Ok(path) => path,
            Err(failure) => return (self, Err(ExportResolutionFailure::Module(failure))),
        };
        if WasmModuleSources::is_known_wasm_path(&WasmModuleSources::strip_module_extension(
            resolved.clone(),
        )) {
            let result = callable_names
                .get(exported_name)
                .cloned()
                .ok_or(ExportResolutionFailure::NoMatchingExport);
            return (self, result);
        }
        if !self
            .symbols
            .insert((resolved.clone(), exported_name.to_owned()))
        {
            return (self, Err(ExportResolutionFailure::RepeatedExport));
        }
        let next = source_path.inputs.source(&resolved);
        let exports = match WasmModuleSources::local_forwarded_exports(&next) {
            Ok(exports) => exports,
            Err(failure) => return (self, Err(failure)),
        };
        let selection = query.symbol.select(&exports);
        let mut failure = ExportResolutionFailure::NoMatchingExport;
        for export in &exports {
            let SymbolOrigin::Member { module, imported } = selection.origin(export) else {
                continue;
            };
            let found;
            (self, found) = self.callable(CallableQuery {
                symbol: SymbolQuery {
                    module,
                    exported_name: imported,
                    source_path: &next,
                },
                callable_names,
            });
            match found {
                Ok(found) => return (self, Ok(found)),
                Err(error) => failure = failure.retain_cause(error),
            }
        }
        (self, Err(failure))
    }

    pub(super) fn namespace(
        mut self,
        query: SymbolQuery<'_>,
    ) -> (Self, Result<PathBuf, ExportResolutionFailure>) {
        let SymbolQuery {
            module,
            exported_name,
            source_path,
        } = query;
        let resolved = match module.resolve(source_path) {
            Ok(path) => path,
            Err(failure) => return (self, Err(ExportResolutionFailure::Module(failure))),
        };
        if !self
            .symbols
            .insert((resolved.clone(), exported_name.to_owned()))
        {
            return (self, Err(ExportResolutionFailure::RepeatedExport));
        }
        let next = source_path.inputs.source(&resolved);
        let exports = match WasmModuleSources::local_forwarded_exports(&next) {
            Ok(exports) => exports,
            Err(failure) => return (self, Err(failure)),
        };
        let mut failure = ExportResolutionFailure::NoMatchingExport;
        let selection = query.select(&exports);
        for export in &exports {
            let found;
            match selection.origin(export) {
                SymbolOrigin::Namespace(module) => {
                    (_, found) = ModuleTraversal::default().any(&WasmModuleSources {
                        module,
                        source_path: &next,
                    });
                }
                SymbolOrigin::Member { module, imported } => {
                    (self, found) = self.namespace(SymbolQuery {
                        module,
                        exported_name: imported,
                        source_path: &next,
                    });
                }
                SymbolOrigin::Local(_) | SymbolOrigin::Unrelated => continue,
            }
            match found {
                Ok(found) => return (self, Ok(found)),
                Err(error) => failure = failure.retain_cause(error),
            }
        }
        (self, Err(failure))
    }

    pub(super) fn factory(
        mut self,
        query: FactoryQuery<'_>,
    ) -> (Self, Result<JavaScriptName, ExportResolutionFailure>) {
        let FactoryQuery {
            symbol:
                SymbolQuery {
                    module,
                    exported_name,
                    source_path,
                },
            wasm_type_names,
        } = query;
        let resolved = match module.resolve(source_path) {
            Ok(path) => path,
            Err(failure) => return (self, Err(ExportResolutionFailure::Module(failure))),
        };
        if !self
            .symbols
            .insert((resolved.clone(), exported_name.to_owned()))
        {
            return (self, Err(ExportResolutionFailure::RepeatedExport));
        }
        let next = source_path.inputs.source(&resolved);
        let module = match source_path.inputs.module(&resolved) {
            Ok(module) => module,
            Err(failure) => return (self, Err(failure)),
        };
        let mut failure = ExportResolutionFailure::NoMatchingExport;
        let selection = query.symbol.select(&module.exports);
        for export in &module.exports {
            let found;
            match selection.origin(export) {
                SymbolOrigin::Local(name) => {
                    found = query.local(LocalFactory {
                        module: &module,
                        source_path: &next,
                        name,
                    });
                }
                SymbolOrigin::Member { module, imported } => {
                    (self, found) = self.factory(FactoryQuery {
                        symbol: SymbolQuery {
                            module,
                            exported_name: imported,
                            source_path: &next,
                        },
                        wasm_type_names,
                    });
                }
                SymbolOrigin::Namespace(_) | SymbolOrigin::Unrelated => continue,
            }
            match found {
                Ok(found) => return (self, Ok(found)),
                Err(error) => failure = failure.retain_cause(error),
            }
        }
        (self, Err(failure))
    }
}
