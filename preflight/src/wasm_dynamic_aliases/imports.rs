use super::{DynamicWasmAliases, HashMap, HashSet, WasmModuleSources};
use crate::javascript_references::{
    CheckedSource, JavaScriptName, ModuleSpecifier, NamespaceImport, ReferenceName,
};
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_module_sources::inputs::ModuleSource;

impl DynamicWasmAliases<'_> {
    pub fn collect_namespace_import_bindings(self) -> HashMap<JavaScriptName, ModuleSpecifier> {
        let Self {
            node,
            source,
            source_path,
            module,
            mut wasm_namespace_bindings,
        } = self;
        if node.kind() == "namespace_import" && !node.is_type_only_import() {
            if let NamespaceImport::Bound(binding) = source.namespace_import(node) {
                wasm_namespace_bindings.insert(binding.to_owned(), module.to_owned());
            }
            return wasm_namespace_bindings;
        }
        if node.kind() == "import_specifier"
            && !node.is_type_only_import()
            && let Some(imported) = node.child_by_field_name("name")
            && let ReferenceName::Static(imported_name) = source.name(imported)
            && let Ok(namespace_source) =
                WasmModuleSources::wasm_namespace_export_source(module, &imported_name, source_path)
        {
            let binding = node.child_by_field_name("alias").unwrap_or(imported);
            if let ReferenceName::Static(binding_name) = source.name(binding) {
                wasm_namespace_bindings.insert(binding_name.to_owned(), namespace_source);
            }
            return wasm_namespace_bindings;
        }

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            wasm_namespace_bindings = (DynamicWasmAliases {
                node: child,
                source,
                source_path,
                module,
                wasm_namespace_bindings,
            })
            .collect_namespace_import_bindings();
        }
        wasm_namespace_bindings
    }
}

impl DynamicWasmAliases<'_> {
    pub(crate) fn collect_wasm_type_import_bindings(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        module: &ModuleSpecifier,
        wasm_type_names: &HashSet<JavaScriptName>,
        mut wasm_class_bindings: HashMap<JavaScriptName, JavaScriptName>,
    ) -> HashMap<JavaScriptName, JavaScriptName> {
        if node.kind() == "namespace_import" {
            if let NamespaceImport::Bound(namespace) = source.namespace_import(node) {
                for wasm_type in wasm_type_names {
                    if WasmModuleSources::is_wasm_export(module, wasm_type, source_path) {
                        wasm_class_bindings.insert(namespace.qualify(wasm_type), wasm_type.clone());
                    }
                }
            }
            return wasm_class_bindings;
        }
        if node.kind() == "import_specifier"
            && let Some(imported) = node.child_by_field_name("name")
            && let ReferenceName::Static(imported_name) = source.name(imported)
            && wasm_type_names.contains(&imported_name)
            && WasmModuleSources::is_wasm_export(module, &imported_name, source_path)
        {
            let binding = node.child_by_field_name("alias").unwrap_or(imported);
            if let ReferenceName::Static(binding_name) = source.name(binding) {
                wasm_class_bindings.insert(binding_name.to_owned(), imported_name);
            }
            return wasm_class_bindings;
        }

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            wasm_class_bindings = DynamicWasmAliases::collect_wasm_type_import_bindings(
                child,
                source,
                source_path,
                module,
                wasm_type_names,
                wasm_class_bindings,
            );
        }
        wasm_class_bindings
    }
}
