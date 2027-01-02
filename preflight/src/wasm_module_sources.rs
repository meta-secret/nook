use crate::javascript_references::{
    CheckedSource, ExportOrigin, ImportStatement, JavaScriptName, ModuleLoad, NamespaceImport,
    ReferenceName, TypeAnnotation,
};
use crate::scan_error::SyntaxSearch;
pub(crate) use local_resolution::ModuleSpecifier;
pub(crate) mod inputs;
pub(crate) mod projects;
use inputs::ModuleSource;
mod traversal;
use traversal::{CallableQuery, FactoryQuery, ModuleTraversal, SymbolQuery, SymbolTraversal};
pub struct WasmModuleSources<'scan> {
    pub module: &'scan ModuleSpecifier,
    pub source_path: &'scan ModuleSource<'scan>,
}
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use crate::javascript_scopes::ScopedBinding;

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

#[derive(Clone)]
enum ForwardedExport {
    Local {
        exported: JavaScriptName,
    },
    All {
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
        found.is_ok()
    }
}

impl WasmModuleSources<'_> {
    pub(super) fn is_wasm_callable_export(
        module: &ModuleSpecifier,
        exported_name: &JavaScriptName,
        source_path: &ModuleSource<'_>,
    ) -> bool {
        let (_, found) = SymbolTraversal::default().symbol(SymbolQuery {
            module,
            exported_name,
            source_path,
        });
        found.is_ok()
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
        found.is_ok()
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
    fn local_factory_return_type(
        path: &ModuleSource<'_>,
        exported_name: &JavaScriptName,
        wasm_type_names: &HashSet<JavaScriptName>,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        let module = path.inputs.module(path.path)?;
        WasmModuleSources::find_factory_return_type(
            module.tree.root_node(),
            &module.source,
            path,
            exported_name,
            wasm_type_names,
            &module.imports,
        )
    }
}

#[rustfmt::skip]
impl WasmModuleSources<'_> {
fn find_factory_return_type(node: tree_sitter::Node<'_>, source: &CheckedSource, source_path: &ModuleSource<'_>, exported_name: &JavaScriptName, wasm_type_names: &HashSet<JavaScriptName>, imported_bindings: &HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>) -> Result<JavaScriptName, ExportResolutionFailure> {
    if exported_name == &"default"
        && node.kind() == "export_statement"
        && node.children(&mut node.walk()).any(|token| token.kind()=="default")
        && let Some(child) = node.named_child(0).filter(|child| child.kind() == "identifier")
    {
        let ReferenceName::Static(local)=source.name(child) else {return Err(ExportResolutionFailure::NoMatchingFactory);};
        let mut root = node;
        while let Some(parent) = root.parent() {
            root = parent;
        }
        return WasmModuleSources::find_factory_return_type(root, source, source_path, &local, wasm_type_names, imported_bindings);
    }
    let mut failure = ExportResolutionFailure::NoMatchingFactory;
    if matches!(
        node.kind(),
        "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "arrow_function"
    ) && (WasmModuleSources::callable_name(node, source).is_ok_and(|name| &name == exported_name)
        || (exported_name == &"default"
            && node.parent().is_some_and(|parent| {
                parent.kind() == "export_statement"
                    && parent.children(&mut parent.walk()).any(|token| token.kind()=="default")
            })))
    {
        if let Some(return_type) = node.child_by_field_name("return_type") {
            match Self::referenced_wasm_type(return_type, source, source_path, wasm_type_names, imported_bindings) {
                Ok(found) => return Ok(found),
                Err(error) => failure = failure.retain_cause(error),
            }
        }
        if let Some(body) = node.child_by_field_name("body") {
            let value_context = if body.kind() == "statement_block" { FactoryValueContext::Expression } else { FactoryValueContext::Returned };
            match Self::inferred_factory_wasm_type(FactoryReturnTraversal { node: body, value_context, source, source_path, wasm_type_names, imports: imported_bindings }) {
                Ok(found) => return Ok(found),
                Err(error) => failure = failure.retain_cause(error),
            }
        }
    }
    let mut cursor = node.walk();
    failure.first_match(node.named_children(&mut cursor).map(|child| WasmModuleSources::find_factory_return_type(child, source, source_path, exported_name, wasm_type_names, imported_bindings)))
}
}

#[rustfmt::skip]
impl WasmModuleSources<'_> {
fn inferred_factory_wasm_type(request: FactoryReturnTraversal<'_>) -> Result<JavaScriptName, ExportResolutionFailure> {
let FactoryReturnTraversal { node, value_context, source, source_path, wasm_type_names, imports } = request;

    if matches!(value_context, FactoryValueContext::Returned)
        && node.kind() == "new_expression"
        && let Some(constructor) = node.child_by_field_name("constructor")
    {
        let ReferenceName::Static(local)=source.name(constructor) else {return Err(ExportResolutionFailure::NoMatchingFactory);};
        if let Some((module, imported)) = imports.get(&local)
            && wasm_type_names.contains(imported)
            && WasmModuleSources::is_wasm_export(module, imported, source_path)
        {
            return Ok(imported.clone());
        }
    }
    if matches!(
        node.kind(),
        "function_declaration"
            | "function_expression"
            | "generator_function_declaration"
            | "generator_function"
            | "arrow_function"
    ) {
        return Err(ExportResolutionFailure::NoMatchingFactory);
    }
    let mut cursor = node.walk();
    ExportResolutionFailure::NoMatchingFactory.first_match(node.named_children(&mut cursor).map(|child| WasmModuleSources::inferred_factory_wasm_type(FactoryReturnTraversal { node: child, value_context: if matches!(value_context, FactoryValueContext::Returned) || node.kind() == "return_statement" { FactoryValueContext::Returned } else { FactoryValueContext::Expression }, source, source_path, wasm_type_names, imports })))
}
}

impl WasmModuleSources<'_> {
    fn callable_name(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        let named = node.child_by_field_name("name");
        let assigned = node
            .parent()
            .filter(|declarator| declarator.kind() == "variable_declarator")
            .and_then(|declarator| declarator.child_by_field_name("name"));
        ExportResolutionFailure::MissingCallableName.first_match(
            named
                .into_iter()
                .chain(assigned)
                .map(|node| match source.name(node) {
                    ReferenceName::Static(name) => Ok(name),
                    _ => Err(ExportResolutionFailure::MissingCallableName),
                }),
        )
    }
}

impl WasmModuleSources<'_> {
    fn referenced_wasm_type(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        wasm_type_names: &HashSet<JavaScriptName>,
        imported_bindings: &HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        let local_name = match source.annotation(node) {
            TypeAnnotation::Plain(name) | TypeAnnotation::Promise(name) => name,
            TypeAnnotation::Other | TypeAnnotation::Incomplete => {
                return Err(ExportResolutionFailure::UnrecognizedType);
            }
        };
        if let Some((module, imported_name)) = imported_bindings.get(&local_name) {
            return (wasm_type_names.contains(imported_name)
                && WasmModuleSources::is_wasm_export(module, imported_name, source_path))
            .then(|| imported_name.clone())
            .ok_or(ExportResolutionFailure::UnrecognizedType);
        }
        wasm_type_names
            .contains(&local_name)
            .then_some(local_name)
            .ok_or(ExportResolutionFailure::UnrecognizedType)
    }
}

impl WasmModuleSources<'_> {
    fn local_forwarded_exports(
        path: &ModuleSource<'_>,
    ) -> Result<Vec<ForwardedExport>, ExportResolutionFailure> {
        Ok(path.inputs.module(path.path)?.exports.clone())
    }
}

#[rustfmt::skip]
impl WasmModuleSources<'_> {
fn collect_imported_bindings(node: tree_sitter::Node<'_>, source: &CheckedSource, mut bindings: HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>) -> HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)> {
    if node.kind() == "import_statement" {
        let ImportStatement::Static(import)=source.import_statement(node) else {return bindings;};
        return WasmModuleSources::collect_import_specifiers(node,source,&import.into(),bindings);
    }
    if node.kind()=="variable_declarator"
        && let Some(binding)=node.child_by_field_name("name")
        && let ReferenceName::Static(local)=source.name(binding)
        && let Some(value)=node.child_by_field_name("value") {
        if let ModuleLoad::StaticRequire(module) = source.module_load(value)
             && ScopedBinding::declaration_is_in_program_scope(binding) {
            bindings.insert(local,(module,"*".into()));
            return bindings;
        }
        if let Ok(ForwardedExport::Named {imported,module,..})=WasmModuleSources::forwarded_namespace_member(local.clone(),value,source,&bindings) {
            bindings.insert(local,(module,imported));
            return bindings;
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        bindings = WasmModuleSources::collect_imported_bindings(child, source, bindings);
    }
bindings
}
}

impl WasmModuleSources<'_> {
    fn collect_import_specifiers(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        module: &ModuleSpecifier,
        mut bindings: HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>,
    ) -> HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)> {
        if node.kind() == "namespace_import" {
            if let NamespaceImport::Bound(local) = source.namespace_import(node) {
                bindings.insert(local, (module.to_owned(), "*".into()));
            }
            return bindings;
        }
        if node.kind() == "import_specifier"
            && let Some(imported_node) = node.child_by_field_name("name")
            && let ReferenceName::Static(imported) = source.name(imported_node)
        {
            let local_node = node.child_by_field_name("alias").unwrap_or(imported_node);
            if let ReferenceName::Static(local) = source.name(local_node) {
                bindings.insert(local, (module.to_owned(), imported));
            }
            return bindings;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            bindings =
                WasmModuleSources::collect_import_specifiers(child, source, module, bindings);
        }
        bindings
    }
}

impl WasmModuleSources<'_> {
    fn collect_forwarded_exports(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        imported_bindings: &HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>,
        mut exports: Vec<ForwardedExport>,
    ) -> Vec<ForwardedExport> {
        if node.kind() == "export_statement" {
            exports = WasmModuleSources::collect_export_statement(
                node,
                source,
                imported_bindings,
                exports,
            );
            return exports;
        }
        if node.kind() == "assignment_expression" {
            exports = WasmModuleSources::collect_commonjs_export(
                node,
                source,
                imported_bindings,
                exports,
            );
            return exports;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            exports = WasmModuleSources::collect_forwarded_exports(
                child,
                source,
                imported_bindings,
                exports,
            );
        }
        exports
    }
}

#[rustfmt::skip]
impl WasmModuleSources<'_> {
fn collect_export_statement(node: tree_sitter::Node<'_>, source: &CheckedSource, imported_bindings: &HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>, mut exports: Vec<ForwardedExport>) -> Vec<ForwardedExport> {
    let direct_module = source.export_origin(node);
    if let ExportOrigin::Incomplete=direct_module {return exports;}
    let mut saw_specifier = false;
    if node.children(&mut node.walk()).any(|token|token.kind()=="=")
        && let Some(value) = node.named_child(0)
        && let Ok(module) = WasmModuleSources::forwarded_namespace_identifier(value, source, imported_bindings)
    {
        exports.push(ForwardedExport::All { module });
        return exports;
    }
    if let ExportOrigin::ReExport(module) = &direct_module
        && let Ok(exported) = WasmModuleSources::namespace_export_name(node, source)
    {
        exports.push(ForwardedExport::Namespace { exported, module: module.clone() });
        return exports;
    }
    if let ExportOrigin::Local = direct_module {
        if let Some(name) = node.named_child(0).filter(|declaration| matches!(declaration.kind(), "function_declaration" | "generator_function_declaration" | "class_declaration")).and_then(|declaration| declaration.child_by_field_name("name")) && let ReferenceName::Static(exported)=source.name(name)
        {
            exports.push(ForwardedExport::Local {exported});
            return exports;
        }
        exports.extend(WasmModuleSources::exported_callable_declaration(node, source, imported_bindings));
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() != "export_clause" {
            continue;
        }
        let mut clause_cursor = child.walk();
        for specifier in child.named_children(&mut clause_cursor) {
            if specifier.kind() != "export_specifier" {
                continue;
            }
            saw_specifier = true;
            let Some(local_node) = specifier.child_by_field_name("name") else {
                continue;
            };
            let ReferenceName::Static(local) = source.name(local_node) else {
                continue;
            };
            let exported=match specifier.child_by_field_name("alias") {None=>local.clone(),Some(alias)=>match source.name(alias) {ReferenceName::Static(alias)=>alias,_=>continue}};
            if let ExportOrigin::ReExport(module) = &direct_module {
                exports.push(ForwardedExport::Named { exported, imported: local, module: module.clone() });
            } else if let Some((module, imported)) = imported_bindings.get(&local) {
                exports.push(ForwardedExport::Named { exported, imported: imported.clone(), module: module.clone() });
            }
        }
    }
    if !saw_specifier && let ExportOrigin::ReExport(module) = direct_module {
        exports.push(ForwardedExport::All { module });
    }
exports
}
}

impl WasmModuleSources<'_> {
    fn exported_callable_declaration(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        imports: &HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>,
    ) -> Vec<ForwardedExport> {
        if node
            .children(&mut node.walk())
            .any(|token| token.kind() == "default")
        {
            let mut cursor = node.walk();
            let children = node.named_children(&mut cursor).collect::<Vec<_>>();
            if let ReferenceName::Static(local) = source.identifier_child(node)
                && let Some((module, imported)) = imports.get(&local)
            {
                return vec![ForwardedExport::Named {
                    exported: "default".into(),
                    imported: imported.clone(),
                    module: module.clone(),
                }];
            }
            return children
                .into_iter()
                .find(|child| matches!(child.kind(), "member_expression" | "subscript_expression"))
                .and_then(|value| {
                    WasmModuleSources::forwarded_namespace_member(
                        "default".into(),
                        value,
                        source,
                        imports,
                    )
                    .ok()
                })
                .into_iter()
                .collect();
        }
        let mut cursor = node.walk();
        let Some(declaration) = node
            .named_children(&mut cursor)
            .find(|child| matches!(child.kind(), "lexical_declaration" | "variable_declaration"))
        else {
            return Vec::new();
        };
        let mut cursor = declaration.walk();
        declaration
            .named_children(&mut cursor)
            .filter(|child| child.kind() == "variable_declarator")
            .filter_map(|declarator| {
                let ReferenceName::Static(name) =
                    source.name(declarator.child_by_field_name("name")?)
                else {
                    return None;
                };
                WasmModuleSources::forwarded_namespace_member(
                    name,
                    declarator.child_by_field_name("value")?,
                    source,
                    imports,
                )
                .ok()
            })
            .collect()
    }
}

impl WasmModuleSources<'_> {
    fn forwarded_namespace_member(
        exported: JavaScriptName,
        value: tree_sitter::Node<'_>,
        source: &CheckedSource,
        imports: &HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>,
    ) -> Result<ForwardedExport, ExportResolutionFailure> {
        let namespace = value
            .child_by_field_name("object")
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let ReferenceName::Static(namespace_name) = source.name(namespace) else {
            return Err(ExportResolutionFailure::MissingMember);
        };
        if !ScopedBinding::root_binding_is_visible(namespace, &namespace_name, source) {
            return Err(ExportResolutionFailure::UnrecognizedNamespace);
        }
        let (module, imported_namespace) = imports
            .get(&namespace_name)
            .ok_or(ExportResolutionFailure::UnboundImport)?;
        if imported_namespace != &"*" {
            return Err(ExportResolutionFailure::UnrecognizedNamespace);
        }
        let ReferenceName::Static(imported) = source.member_name(value) else {
            return Err(ExportResolutionFailure::MissingMember);
        };
        Ok(ForwardedExport::Named {
            exported,
            imported,
            module: module.clone(),
        })
    }
}

impl WasmModuleSources<'_> {
    fn namespace_export_name(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        let mut cursor = node.walk();
        let namespace = node
            .named_children(&mut cursor)
            .find(|child| child.kind() == "namespace_export")
            .ok_or(ExportResolutionFailure::UnrecognizedNamespace)?;
        let mut cursor = namespace.walk();
        let alias = namespace
            .named_children(&mut cursor)
            .find(|child| matches!(child.kind(), "identifier" | "string"))
            .ok_or(ExportResolutionFailure::MissingExportName)?;
        match source.name(alias) {
            ReferenceName::Static(name) => Ok(name),
            _ => Err(ExportResolutionFailure::MissingExportName),
        }
    }
}

#[rustfmt::skip]
impl WasmModuleSources<'_> {
fn collect_commonjs_export(node: tree_sitter::Node<'_>, source: &CheckedSource, imported_bindings: &HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>, mut exports: Vec<ForwardedExport>) -> Vec<ForwardedExport> {
    let Some(left) = node.child_by_field_name("left") else {
        return exports;
    };
    if matches!(source.name(left), ReferenceName::Static(target) if target==JavaScriptName::from("module").qualify(&"exports".into()))
    {
        let Some(right) = node.child_by_field_name("right") else {
            return exports;
        };
        if right.kind() == "object" {
            let mut cursor = right.walk();
            exports.extend(right.named_children(&mut cursor).filter_map(|property| {
                WasmModuleSources::forwarded_commonjs_object_property(property, source, imported_bindings).ok()
            }));
        } else if let Ok(ForwardedMember { module, imported }) = WasmModuleSources::forwarded_member(right, source, imported_bindings) {
            exports.push(ForwardedExport::Named { exported: "default".into(), imported, module });
        } else if let Ok(module) = WasmModuleSources::required_module(right, source) {
            exports.push(ForwardedExport::All { module });
        } else if let Ok(module) = WasmModuleSources::forwarded_namespace_identifier(right, source, imported_bindings) {
            exports.push(ForwardedExport::All { module });
        }
        return exports;
    }
    let Ok(exported) = WasmModuleSources::commonjs_named_export(left, source) else {
        return exports;
    };
    let Some(ForwardedMember { module, imported }) = node.child_by_field_name("right").and_then(|right| WasmModuleSources::forwarded_member(right, source, imported_bindings).ok())
    else {
        return exports;
    };
    exports.push(ForwardedExport::Named { exported, imported, module });
exports
}
}

#[rustfmt::skip]
impl WasmModuleSources<'_> {
fn forwarded_namespace_identifier(node: tree_sitter::Node<'_>, source: &CheckedSource, imports: &HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>) -> Result<ModuleSpecifier, ExportResolutionFailure> {
    let ReferenceName::Static(name)=source.name(node) else {return Err(ExportResolutionFailure::MissingMember);};
    let (module, imported) = imports.get(&name).ok_or(ExportResolutionFailure::UnboundImport)?;
    if imported != &"*" || !ScopedBinding::root_binding_is_visible(node, &name, source) { return Err(ExportResolutionFailure::UnrecognizedNamespace); }
    Ok(module.clone())
}
}

impl WasmModuleSources<'_> {
    fn forwarded_commonjs_object_property(
        property: tree_sitter::Node<'_>,
        source: &CheckedSource,
        imports: &HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>,
    ) -> Result<ForwardedExport, ExportResolutionFailure> {
        if matches!(
            property.kind(),
            "shorthand_property_identifier" | "shorthand_property_identifier_pattern"
        ) {
            let ReferenceName::Static(exported) = source.name(property) else {
                return Err(ExportResolutionFailure::MissingMember);
            };
            let (module, imported) = imports
                .get(&exported)
                .ok_or(ExportResolutionFailure::UnboundImport)?;
            return Ok(ForwardedExport::Named {
                exported,
                imported: imported.clone(),
                module: module.clone(),
            });
        }
        let key = property
            .child_by_field_name("key")
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let ReferenceName::Static(exported) = source.name(key) else {
            return Err(ExportResolutionFailure::MissingMember);
        };
        WasmModuleSources::forwarded_namespace_member(
            exported,
            property
                .child_by_field_name("value")
                .ok_or(ExportResolutionFailure::MissingMember)?,
            source,
            imports,
        )
    }
}

impl WasmModuleSources<'_> {
    fn forwarded_member(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        imported_bindings: &HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>,
    ) -> Result<ForwardedMember, ExportResolutionFailure> {
        match Self::required_member(node, source) {
            Ok(member) => return Ok(member),
            Err(
                ExportResolutionFailure::NotRequireCall | ExportResolutionFailure::MissingMember,
            ) => {}
            Err(error) => return Err(error),
        }
        let object = node
            .child_by_field_name("object")
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let ReferenceName::Static(name) = source.name(object) else {
            return Err(ExportResolutionFailure::MissingMember);
        };
        if !ScopedBinding::root_binding_is_visible(object, &name, source) {
            return Err(ExportResolutionFailure::UnrecognizedNamespace);
        }
        let (module, namespace) = imported_bindings
            .get(&name)
            .ok_or(ExportResolutionFailure::UnboundImport)?;
        if namespace != &"*" {
            return Err(ExportResolutionFailure::UnrecognizedNamespace);
        }
        let ReferenceName::Static(imported) = source.member_name(node) else {
            return Err(ExportResolutionFailure::MissingMember);
        };
        Ok(ForwardedMember {
            module: module.clone(),
            imported,
        })
    }
}

impl WasmModuleSources<'_> {
    fn commonjs_named_export(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        if !matches!(node.kind(), "member_expression" | "subscript_expression") {
            return Err(ExportResolutionFailure::MissingMember);
        }
        let object = node
            .child_by_field_name("object")
            .ok_or(ExportResolutionFailure::MissingMember)?;
        if !matches!(source.name(object), ReferenceName::Static(target) if target=="exports" || target==JavaScriptName::from("module").qualify(&"exports".into()))
        {
            return Err(ExportResolutionFailure::UnrecognizedNamespace);
        }
        match source.member_name(node) {
            ReferenceName::Static(name) => Ok(name),
            _ => Err(ExportResolutionFailure::MissingMember),
        }
    }
}

impl WasmModuleSources<'_> {
    fn required_member(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
    ) -> Result<ForwardedMember, ExportResolutionFailure> {
        if !matches!(node.kind(), "member_expression" | "subscript_expression") {
            return Err(ExportResolutionFailure::MissingMember);
        }
        let object = node
            .child_by_field_name("object")
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let module = Self::required_module(object, source)?;
        let ReferenceName::Static(imported) = source.member_name(node) else {
            return Err(ExportResolutionFailure::MissingMember);
        };
        Ok(ForwardedMember { module, imported })
    }
}

impl WasmModuleSources<'_> {
    fn required_module(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
    ) -> Result<ModuleSpecifier, ExportResolutionFailure> {
        match source.module_load(node) {
            ModuleLoad::StaticRequire(module) => Ok(module),
            ModuleLoad::StaticImport(_) | ModuleLoad::OtherCall | ModuleLoad::ShadowedRequire => {
                Err(ExportResolutionFailure::NotRequireCall)
            }
            ModuleLoad::Dynamic | ModuleLoad::Incomplete => {
                Err(ExportResolutionFailure::MissingModuleSpecifier)
            }
        }
    }
}

mod local_resolution;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FactoryValueContext {
    Expression,
    Returned,
}

#[derive(Clone, Copy)]
struct FactoryReturnTraversal<'a> {
    node: tree_sitter::Node<'a>,
    value_context: FactoryValueContext,
    source: &'a CheckedSource,
    source_path: &'a ModuleSource<'a>,
    wasm_type_names: &'a HashSet<JavaScriptName>,
    imports: &'a HashMap<JavaScriptName, (ModuleSpecifier, JavaScriptName)>,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ExportResolutionFailure {
    #[error("{0}")]
    Read(#[from] Arc<inputs::ModuleReadFailure>),
    #[error("no matching factory")]
    NoMatchingFactory,
    #[error("missing callable name")]
    MissingCallableName,
    #[error("unrecognized type")]
    UnrecognizedType,
    #[error("missing member")]
    MissingMember,
    #[error("unrecognized namespace")]
    UnrecognizedNamespace,
    #[error("unbound import")]
    UnboundImport,
    #[error("missing export name")]
    MissingExportName,
    #[error("not a require call")]
    NotRequireCall,
    #[error("missing module specifier")]
    MissingModuleSpecifier,
    #[error("no matching export")]
    NoMatchingExport,
    #[error("repeated export")]
    RepeatedExport,
    #[error("{0}")]
    Module(#[from] local_resolution::ModuleResolutionFailure),
}

impl SyntaxSearch for ExportResolutionFailure {}

struct ForwardedMember {
    module: ModuleSpecifier,
    imported: JavaScriptName,
}
