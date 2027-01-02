use super::DynamicWasmAliases;
use crate::javascript_references::{JavaScriptName, NamespaceImport};
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_direct_aliases::{
    DirectAliasInventory, DirectWasmAliases, ImportOrigin, NamedSpecifier, Specifier, SpecifierName,
};
use crate::wasm_module_sources::{ExportResolutionFailure, WasmModuleSources};

impl DirectAliasInventory {
    #[must_use]
    pub(crate) fn collect_specifiers(mut self, aliases: DynamicWasmAliases<'_>) -> Self {
        let DynamicWasmAliases { site, origin, .. } = aliases;
        match site.node.kind() {
            "namespace_import" => {
                return match site.source.namespace_import(site.node) {
                    NamespaceImport::Bound(namespace) if matches!(origin, ImportOrigin::Wasm) => {
                        self.bind_namespace(NamespaceBinding { namespace, aliases })
                    }
                    NamespaceImport::Bound(_) | NamespaceImport::Incomplete => self,
                };
            }
            "import_specifier" | "export_specifier" => {
                return match site.source.specifier(site.node) {
                    Specifier::Named(specifier) => {
                        self.bind_specifier(&ImportBinding { specifier, aliases })
                    }
                    Specifier::Incomplete | Specifier::Dynamic | Specifier::Unsupported => self,
                };
            }
            _ => {}
        }
        let mut cursor = site.node.walk();
        for node in site.node.named_children(&mut cursor) {
            self = self.collect_specifiers(DynamicWasmAliases {
                site: DirectWasmAliases { node, ..site },
                ..aliases
            });
        }
        self
    }

    #[must_use]
    fn bind_namespace(mut self, binding: NamespaceBinding<'_>) -> Self {
        let NamespaceBinding { aliases, namespace } = binding;
        let DynamicWasmAliases { site, module, .. } = aliases;
        for wasm_type in &site.inventory.type_names {
            if let ExportedSymbol::Present = ExportedSymbol::from(
                WasmModuleSources::is_wasm_export(module, wasm_type, site.source_path),
            ) {
                self.wasm_class_bindings
                    .insert(namespace.qualify(wasm_type), wasm_type.clone());
            }
        }
        if let ImportUse::Runtime = ImportUse::from(site.node) {
            self.wasm_namespace_bindings
                .insert(namespace, module.clone());
        }
        self
    }

    #[must_use]
    fn bind_specifier(mut self, binding: &ImportBinding<'_>) -> Self {
        let ImportBinding { aliases, specifier } = binding;
        let DynamicWasmAliases {
            site,
            module,
            origin,
        } = *aliases;
        let imported = &specifier.imported;
        let local = specifier.local();
        if let ImportOrigin::Wasm = origin {
            self = self.bind_import_roles(binding);
        }
        match site.inventory.callable_names.get(imported) {
            Some(name)
                if WasmModuleSources::is_wasm_callable_export(module, name, site.source_path) => {}
            Some(_) | None => return self,
        }
        if let SpecifierName::Renamed(_) = specifier.spelling {
            self.lines.push(1 + specifier.name.start_position().row);
        }
        match origin {
            ImportOrigin::Wasm | ImportOrigin::Other => {
                self.imported_callable_bindings.insert(local.clone());
            }
            ImportOrigin::ReExport => {}
        }
        self
    }

    #[must_use]
    fn bind_import_roles(mut self, binding: &ImportBinding<'_>) -> Self {
        let ImportBinding { aliases, specifier } = binding;
        let DynamicWasmAliases { site, module, .. } = *aliases;
        let imported = &specifier.imported;
        match site.inventory.type_names.get(imported) {
            Some(name) if WasmModuleSources::is_wasm_export(module, name, site.source_path) => {
                self.wasm_class_bindings
                    .insert(specifier.local().clone(), name.clone());
            }
            Some(_) | None => {}
        }
        if let ImportUse::TypeOnly = ImportUse::from(site.node) {
            return self;
        }
        match WasmModuleSources::wasm_namespace_export_source(module, imported, site.source_path) {
            Ok(namespace) => {
                self.wasm_namespace_bindings
                    .insert(specifier.local().clone(), namespace);
            }
            // The query owner retains read and resolution errors for ModuleInputs::finish.
            Err(ExportResolutionFailure::Read(_) | ExportResolutionFailure::Module(_)) => {
                return self;
            }
            Err(
                ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::NoMatchingExport
                | ExportResolutionFailure::RepeatedExport,
            ) => {}
        }
        self
    }
}

struct ImportBinding<'scan> {
    aliases: DynamicWasmAliases<'scan>,
    specifier: NamedSpecifier<'scan>,
}

struct NamespaceBinding<'scan> {
    aliases: DynamicWasmAliases<'scan>,
    namespace: JavaScriptName,
}

enum ImportUse {
    TypeOnly,
    Runtime,
}

impl From<tree_sitter::Node<'_>> for ImportUse {
    fn from(node: tree_sitter::Node<'_>) -> Self {
        match node.is_type_only_import() {
            true => Self::TypeOnly,
            false => Self::Runtime,
        }
    }
}

pub(super) enum ExportedSymbol {
    Present,
    Missing,
}

impl From<bool> for ExportedSymbol {
    fn from(exported: bool) -> Self {
        match exported {
            true => Self::Present,
            false => Self::Missing,
        }
    }
}
