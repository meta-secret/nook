use super::DynamicWasmAliases;
use crate::javascript_references::{JavaScriptName, NamespaceImport};
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_direct_aliases::{
    DirectAliasInventory, DirectWasmAliases, ImportOrigin, NamedSpecifier, Specifier, SpecifierName,
};
use crate::wasm_module_sources::{ExportResolutionFailure, ModuleResolutionFailure, SymbolQuery};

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
            let query = SymbolQuery {
                module,
                exported_name: wasm_type,
                source_path: site.source_path,
            };
            let class = match query.resolve() {
                Ok(class) => class,
                // Keep checking independent names. ModuleInputs retains fatal errors.
                Err(
                    ExportResolutionFailure::Read(_)
                    | ExportResolutionFailure::Module(_)
                    | ExportResolutionFailure::RepeatedExport
                    | ExportResolutionFailure::NoMatchingFactory
                    | ExportResolutionFailure::NoMatchingExport,
                ) => continue,
            };
            self.wasm_class_bindings
                .insert(namespace.qualify(&class), class);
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
        let Some(exported_name) = site.inventory.callable_names.get(imported) else {
            return self;
        };
        let query = SymbolQuery {
            module,
            exported_name,
            source_path: site.source_path,
        };
        match query.resolve() {
            Ok(_) => {}
            // Neither an unresolved source nor an unrelated export supplies a callable.
            Err(
                ExportResolutionFailure::Read(_)
                | ExportResolutionFailure::Module(_)
                | ExportResolutionFailure::RepeatedExport
                | ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::NoMatchingExport,
            ) => return self,
        }
        if let SpecifierName::Renamed(_) = specifier.spelling {
            self.lines.push(1 + specifier.name.start_position().row);
        }
        match origin {
            ImportOrigin::Wasm => {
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
        let query = SymbolQuery {
            module,
            exported_name: imported,
            source_path: site.source_path,
        };
        if let Some(exported_name) = site.inventory.type_names.get(imported) {
            match (SymbolQuery {
                exported_name,
                ..query
            })
            .resolve()
            {
                Ok(class) => {
                    self.wasm_class_bindings
                        .insert(specifier.local().clone(), class);
                }
                Err(
                    ExportResolutionFailure::Read(_)
                    | ExportResolutionFailure::Module(
                        ModuleResolutionFailure::Unreadable(_)
                        | ModuleResolutionFailure::ParentlessSource,
                    ),
                ) => return self,
                // A wildcard that supplies no class can still have a sibling
                // exporting a namespace under that name.
                Err(
                    ExportResolutionFailure::Module(
                        ModuleResolutionFailure::Resolve(_)
                        | ModuleResolutionFailure::OutsideRepository,
                    )
                    | ExportResolutionFailure::RepeatedExport
                    | ExportResolutionFailure::NoMatchingFactory
                    | ExportResolutionFailure::NoMatchingExport,
                ) => {}
            }
        }
        if let ImportUse::TypeOnly = ImportUse::from(site.node) {
            return self;
        }
        match query.namespace() {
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
