use super::inputs::ModuleSource;
use super::{ExportResolutionFailure, ForwardedExport, HashSet, PathBuf, WasmModuleSources};

/// Each recursive branch returns its visited set before the next sibling starts.
#[derive(Default)]
pub(super) struct ModuleTraversal {
    modules: HashSet<PathBuf>,
}

#[derive(Default)]
pub(super) struct SymbolTraversal {
    symbols: HashSet<(PathBuf, String)>,
}

impl ModuleTraversal {
    pub(super) fn any(mut self, module: &str, source_path: &ModuleSource<'_>) -> (Self, bool) {
        let Ok(resolved) = source_path.resolve(module) else {
            return (self, false);
        };
        if WasmModuleSources::is_known_wasm_path(&WasmModuleSources::strip_module_extension(
            resolved.clone(),
        )) {
            return (self, true);
        }
        if !self.modules.insert(resolved.clone()) {
            return (self, false);
        }
        let next = source_path.inputs.source(&resolved);
        let Ok(exports) = WasmModuleSources::local_forwarded_exports(&next) else {
            return (self, false);
        };
        for export in exports {
            let module = match export {
                ForwardedExport::All { module }
                | ForwardedExport::Named { module, .. }
                | ForwardedExport::Namespace { module, .. } => module,
            };
            let found;
            (self, found) = self.any(&module, &next);
            if found {
                return (self, true);
            }
        }
        (self, false)
    }
}

impl SymbolTraversal {
    pub(super) fn symbol(
        mut self,
        module: &str,
        exported_name: &str,
        source_path: &ModuleSource<'_>,
    ) -> (Self, bool) {
        let Ok(resolved) = source_path.resolve(module) else {
            return (self, false);
        };
        if WasmModuleSources::is_known_wasm_path(&WasmModuleSources::strip_module_extension(
            resolved.clone(),
        )) {
            return (self, exported_name != "default");
        }
        if !self
            .symbols
            .insert((resolved.clone(), exported_name.to_owned()))
        {
            return (self, false);
        }
        let next = source_path.inputs.source(&resolved);
        let Ok(exports) = WasmModuleSources::local_forwarded_exports(&next) else {
            return (self, false);
        };
        let explicit = exports.iter().any(|export| matches!(export, ForwardedExport::Named { exported, .. } if exported == exported_name));
        for export in exports {
            let found;
            match export {
                ForwardedExport::Named {
                    exported,
                    imported,
                    module,
                } if exported == exported_name => {
                    (self, found) = self.symbol(&module, &imported, &next);
                }
                ForwardedExport::All { module } if !explicit => {
                    (self, found) = self.symbol(&module, exported_name, &next);
                }
                _ => continue,
            }
            if found {
                return (self, true);
            }
        }
        (self, false)
    }
    pub(super) fn callable(
        mut self,
        module: &str,
        exported_name: &str,
        source_path: &ModuleSource<'_>,
        callable_names: &HashSet<String>,
    ) -> (Self, Result<String, ExportResolutionFailure>) {
        let resolved = match source_path.resolve(module) {
            Ok(path) => path,
            Err(failure) => return (self, Err(ExportResolutionFailure::Module(failure))),
        };
        if WasmModuleSources::is_known_wasm_path(&WasmModuleSources::strip_module_extension(
            resolved.clone(),
        )) {
            return (
                self,
                if callable_names.contains(exported_name) {
                    Ok(exported_name.to_owned())
                } else {
                    Err(ExportResolutionFailure::NoMatchingExport)
                },
            );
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
        let explicit = exports.iter().any(|export| matches!(export, ForwardedExport::Named { exported, .. } if exported == exported_name));
        for export in exports {
            let found;
            match export {
                ForwardedExport::Named {
                    exported,
                    imported,
                    module,
                } if exported == exported_name => {
                    (self, found) = self.callable(&module, &imported, &next, callable_names);
                }
                ForwardedExport::All { module } if !explicit => {
                    (self, found) = self.callable(&module, exported_name, &next, callable_names);
                }
                _ => continue,
            }
            if found.is_ok() {
                return (self, found);
            }
        }
        (self, Err(ExportResolutionFailure::NoMatchingExport))
    }
    pub(super) fn namespace(
        mut self,
        module: &str,
        exported_name: &str,
        source_path: &ModuleSource<'_>,
    ) -> (Self, Result<String, ExportResolutionFailure>) {
        let resolved = match source_path.resolve(module) {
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
        for export in exports {
            let found;
            match export {
                ForwardedExport::Namespace { exported, module } if exported == exported_name => {
                    found = if ModuleTraversal::default().any(&module, &next).1 {
                        Ok({
                            next.resolve(&module)
                                .map_or(module, |path| path.to_string_lossy().into_owned())
                        })
                    } else {
                        Err(ExportResolutionFailure::NoMatchingExport)
                    };
                }
                ForwardedExport::Named {
                    exported,
                    imported,
                    module,
                } if exported == exported_name => {
                    (self, found) = self.namespace(&module, &imported, &next);
                }
                ForwardedExport::All { module } => {
                    (self, found) = self.namespace(&module, exported_name, &next);
                }
                _ => continue,
            }
            if found.is_ok() {
                return (self, found);
            }
        }
        (self, Err(ExportResolutionFailure::NoMatchingExport))
    }
    pub(super) fn factory(
        mut self,
        module: &str,
        exported_name: &str,
        source_path: &ModuleSource<'_>,
        wasm_type_names: &HashSet<String>,
    ) -> (Self, Result<String, ExportResolutionFailure>) {
        let resolved = match source_path.resolve(module) {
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
        if let Ok(found) =
            WasmModuleSources::local_factory_return_type(&next, exported_name, wasm_type_names)
        {
            return (self, Ok(found));
        }
        let exports = match WasmModuleSources::local_forwarded_exports(&next) {
            Ok(exports) => exports,
            Err(failure) => return (self, Err(failure)),
        };
        for export in exports {
            match export {
                ForwardedExport::All { module } => {
                    let found;
                    (self, found) = self.factory(&module, exported_name, &next, wasm_type_names);
                    if found.is_ok() {
                        return (self, found);
                    }
                }
                ForwardedExport::Named {
                    exported,
                    imported,
                    module,
                } if exported == exported_name => {
                    return self.factory(&module, &imported, &next, wasm_type_names);
                }
                _ => {}
            }
        }
        (self, Err(ExportResolutionFailure::NoMatchingExport))
    }
}
