use crate::scan_error::SyntaxSearch;
use std::str::Utf8Error;
pub(crate) mod inputs;
pub(crate) mod projects;
use crate::javascript_literals::JavaScriptLiteralFailure;
use inputs::ModuleSource;
mod traversal;
use traversal::{CallableQuery, FactoryQuery, ModuleTraversal, SymbolQuery, SymbolTraversal};
pub struct WasmModuleSources<'scan> {
    pub module: &'scan str,
    pub source_path: &'scan ModuleSource<'scan>,
}
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use crate::javascript_literals::JavaScriptLiteral;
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
    All {
        module: String,
    },
    Named {
        exported: String,
        imported: String,
        module: String,
    },
    Namespace {
        exported: String,
        module: String,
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
        module: &str,
        exported_name: &str,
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
        module: &str,
        exported_name: &str,
        source_path: &ModuleSource<'_>,
        callable_names: &HashSet<String>,
    ) -> Result<String, ExportResolutionFailure> {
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
        module: &str,
        exported_name: &str,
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
        module: &str,
        exported_name: &str,
        source_path: &ModuleSource<'_>,
    ) -> Result<String, ExportResolutionFailure> {
        let (_, namespace) = SymbolTraversal::default().namespace(SymbolQuery {
            module,
            exported_name,
            source_path,
        });
        namespace.map(|path| path.to_string_lossy().into_owned())
    }
}

impl WasmModuleSources<'_> {
    pub(super) fn wasm_factory_return_type(
        module: &str,
        exported_name: &str,
        source_path: &ModuleSource<'_>,
        wasm_type_names: &HashSet<String>,
    ) -> Result<String, ExportResolutionFailure> {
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
        exported_name: &str,
        wasm_type_names: &HashSet<String>,
    ) -> Result<String, ExportResolutionFailure> {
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
fn find_factory_return_type(node: tree_sitter::Node<'_>, source: &str, source_path: &ModuleSource<'_>, exported_name: &str, wasm_type_names: &HashSet<String>, imported_bindings: &HashMap<String, (String, String)>) -> Result<String, ExportResolutionFailure> {
    if exported_name == "default"
        && node.kind() == "export_statement"
        && node
            .utf8_text(source.as_bytes())
            .is_ok_and(|text| text.trim_start().starts_with("export default "))
        && let Some(child) = node.named_child(0).filter(|child| child.kind() == "identifier")
    {
        let local = (JavaScriptLiteral { node: child, source }).semantic_javascript_name()?;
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
    ) && (WasmModuleSources::callable_name(node, source).is_ok_and(|name| name == exported_name)
        || (exported_name == "default"
            && node.parent().is_some_and(|parent| {
                parent.kind() == "export_statement"
                    && parent
                        .utf8_text(source.as_bytes())
                        .is_ok_and(|text| text.trim_start().starts_with("export default "))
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
fn inferred_factory_wasm_type(request: FactoryReturnTraversal<'_>) -> Result<String, ExportResolutionFailure> {
let FactoryReturnTraversal { node, value_context, source, source_path, wasm_type_names, imports } = request;

    if matches!(value_context, FactoryValueContext::Returned)
        && node.kind() == "new_expression"
        && let Some(constructor) = node.child_by_field_name("constructor")
    {
        let local = (JavaScriptLiteral { node: constructor, source }).semantic_javascript_name()?;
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
        source: &str,
    ) -> Result<String, ExportResolutionFailure> {
        let named = node.child_by_field_name("name");
        let assigned = node
            .parent()
            .filter(|declarator| declarator.kind() == "variable_declarator")
            .and_then(|declarator| declarator.child_by_field_name("name"));
        ExportResolutionFailure::MissingCallableName.first_match(
            named.into_iter().chain(assigned).map(|node| {
                JavaScriptLiteral { node, source }
                    .semantic_javascript_name()
                    .map_err(ExportResolutionFailure::from)
            }),
        )
    }
}

impl WasmModuleSources<'_> {
    fn referenced_wasm_type(
        node: tree_sitter::Node<'_>,
        source: &str,
        source_path: &ModuleSource<'_>,
        wasm_type_names: &HashSet<String>,
        imported_bindings: &HashMap<String, (String, String)>,
    ) -> Result<String, ExportResolutionFailure> {
        let annotation = node.utf8_text(source.as_bytes())?.trim();
        let actual = annotation.strip_prefix(':').unwrap_or(annotation).trim();
        let local_name = actual
            .strip_prefix("Promise<")
            .and_then(|inner| inner.strip_suffix('>'))
            .unwrap_or(actual)
            .trim();
        if let Some((module, imported_name)) = imported_bindings.get(local_name) {
            return (wasm_type_names.contains(imported_name)
                && WasmModuleSources::is_wasm_export(module, imported_name, source_path))
            .then(|| imported_name.clone())
            .ok_or(ExportResolutionFailure::UnrecognizedType);
        }
        wasm_type_names
            .contains(local_name)
            .then(|| local_name.to_owned())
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
fn collect_imported_bindings(node: tree_sitter::Node<'_>, source: &str, mut bindings: HashMap<String, (String, String)>) -> HashMap<String, (String, String)> {
    if node.kind() == "import_statement" {
        let Some(module) = node.child_by_field_name("source").and_then(|source_node| (JavaScriptLiteral { node: source_node, source }).decode_static_literal().ok())
        else {
            return bindings;
        };
        bindings = WasmModuleSources::collect_import_specifiers(node, source, &module, bindings);
        return bindings;
    }
    if node.kind() == "variable_declarator"
        && let Some(local) = node.child_by_field_name("name").and_then(|binding| (JavaScriptLiteral { node: binding, source }).semantic_javascript_name().ok())
        && node.child_by_field_name("name").is_some_and(ScopedBinding::declaration_is_in_program_scope)
        && let Some(module) = node.child_by_field_name("value").and_then(|value| WasmModuleSources::required_module(value, source).ok())
    {
        bindings.insert(local, (module, "*".to_owned()));
        return bindings;
    }
    if node.kind() == "variable_declarator"
        && let (Some(local), Some(value)) = (node.child_by_field_name("name").and_then(|binding| (JavaScriptLiteral { node: binding, source }).semantic_javascript_name().ok()), node.child_by_field_name("value"))
        && let Some(ForwardedExport::Named { imported, module, .. }) = WasmModuleSources::forwarded_namespace_member(local.clone(), value, source, &bindings).ok()
    {
        bindings.insert(local, (module, imported));
        return bindings;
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
        source: &str,
        module: &str,
        mut bindings: HashMap<String, (String, String)>,
    ) -> HashMap<String, (String, String)> {
        if node.kind() == "namespace_import" {
            let mut cursor = node.walk();
            if let Some(local) = node.named_children(&mut cursor).find_map(|child| {
                (JavaScriptLiteral {
                    node: child,
                    source,
                })
                .semantic_javascript_name()
                .ok()
            }) {
                bindings.insert(local, (module.to_owned(), "*".to_owned()));
            }
            return bindings;
        }
        if node.kind() == "import_specifier"
            && let Some(imported_node) = node.child_by_field_name("name")
            && let Ok(imported) = (JavaScriptLiteral {
                node: imported_node,
                source,
            })
            .semantic_javascript_name()
        {
            let local_node = node.child_by_field_name("alias").unwrap_or(imported_node);
            if let Ok(local) = (JavaScriptLiteral {
                node: local_node,
                source,
            })
            .semantic_javascript_name()
            {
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
        source: &str,
        imported_bindings: &HashMap<String, (String, String)>,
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
fn collect_export_statement(node: tree_sitter::Node<'_>, source: &str, imported_bindings: &HashMap<String, (String, String)>, mut exports: Vec<ForwardedExport>) -> Vec<ForwardedExport> {
    let direct_module = node.child_by_field_name("source").and_then(|source_node| (JavaScriptLiteral { node: source_node, source }).decode_static_literal().ok());
    let mut saw_specifier = false;
    if node.utf8_text(source.as_bytes()).is_ok_and(|text| text.trim_start().starts_with("export = "))
        && let Some(value) = node.named_child(0)
        && let Ok(module) = WasmModuleSources::forwarded_namespace_identifier(value, source, imported_bindings)
    {
        exports.push(ForwardedExport::All { module });
        return exports;
    }
    if let Some(module) = &direct_module
        && let Ok(exported) = WasmModuleSources::namespace_export_name(node, source)
    {
        exports.push(ForwardedExport::Namespace { exported, module: module.clone() });
        return exports;
    }
    if direct_module.is_none() {
        if let Some(exported) = node.named_child(0).filter(|declaration| matches!(declaration.kind(), "function_declaration" | "generator_function_declaration" | "class_declaration")).and_then(|declaration| declaration.child_by_field_name("name")).and_then(|name| (JavaScriptLiteral { node: name, source }).semantic_javascript_name().ok())
        {
            exports.push(ForwardedExport::Named { exported: exported.clone(), imported: exported, module: String::new() });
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
            let Ok(local) = (JavaScriptLiteral { node: local_node, source }).semantic_javascript_name() else {
                continue;
            };
            let exported = specifier.child_by_field_name("alias").and_then(|alias| (JavaScriptLiteral { node: alias, source }).semantic_javascript_name().ok()).unwrap_or_else(|| local.clone());
            if let Some(module) = &direct_module {
                exports.push(ForwardedExport::Named { exported, imported: local, module: module.clone() });
            } else if let Some((module, imported)) = imported_bindings.get(&local) {
                exports.push(ForwardedExport::Named { exported, imported: imported.clone(), module: module.clone() });
            }
        }
    }
    if !saw_specifier && let Some(module) = direct_module {
        exports.push(ForwardedExport::All { module });
    }
exports
}
}

impl WasmModuleSources<'_> {
    fn exported_callable_declaration(
        node: tree_sitter::Node<'_>,
        source: &str,
        imports: &HashMap<String, (String, String)>,
    ) -> Vec<ForwardedExport> {
        if node
            .utf8_text(source.as_bytes())
            .is_ok_and(|text| text.trim_start().starts_with("export default "))
        {
            let mut cursor = node.walk();
            let children = node.named_children(&mut cursor).collect::<Vec<_>>();
            if let Some(local) = children
                .iter()
                .find(|child| child.kind() == "identifier")
                .and_then(|child| {
                    (JavaScriptLiteral {
                        node: *child,
                        source,
                    })
                    .semantic_javascript_name()
                    .ok()
                })
                && let Some((module, imported)) = imports.get(&local)
            {
                return vec![ForwardedExport::Named {
                    exported: "default".to_owned(),
                    imported: imported.clone(),
                    module: module.clone(),
                }];
            }
            return children
                .into_iter()
                .find(|child| matches!(child.kind(), "member_expression" | "subscript_expression"))
                .and_then(|value| {
                    WasmModuleSources::forwarded_namespace_member(
                        "default".to_owned(),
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
                WasmModuleSources::forwarded_namespace_member(
                    (JavaScriptLiteral {
                        node: declarator.child_by_field_name("name")?,
                        source,
                    })
                    .semantic_javascript_name()
                    .ok()?,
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
        exported: String,
        value: tree_sitter::Node<'_>,
        source: &str,
        imports: &HashMap<String, (String, String)>,
    ) -> Result<ForwardedExport, ExportResolutionFailure> {
        let namespace = value
            .child_by_field_name("object")
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let namespace_name = (JavaScriptLiteral {
            node: namespace,
            source,
        })
        .semantic_javascript_name()?;
        if !ScopedBinding::root_binding_is_visible(namespace, &namespace_name, source) {
            return Err(ExportResolutionFailure::UnrecognizedNamespace);
        }
        let (module, imported_namespace) = imports
            .get(&namespace_name)
            .ok_or(ExportResolutionFailure::UnboundImport)?;
        if imported_namespace != "*" {
            return Err(ExportResolutionFailure::UnrecognizedNamespace);
        }
        let property = value
            .child_by_field_name("property")
            .or_else(|| value.child_by_field_name("index"))
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let imported = JavaScriptLiteral {
            node: property,
            source,
        }
        .semantic_javascript_name()?;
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
        source: &str,
    ) -> Result<String, ExportResolutionFailure> {
        let text = node.utf8_text(source.as_bytes())?.trim_start();
        let remainder = text
            .strip_prefix("export * as ")
            .ok_or(ExportResolutionFailure::UnrecognizedNamespace)?;
        let exported = remainder
            .split_whitespace()
            .next()
            .ok_or(ExportResolutionFailure::MissingExportName)?;
        if exported.is_empty() {
            return Err(ExportResolutionFailure::MissingExportName);
        }
        Ok(exported.to_owned())
    }
}

#[rustfmt::skip]
impl WasmModuleSources<'_> {
fn collect_commonjs_export(node: tree_sitter::Node<'_>, source: &str, imported_bindings: &HashMap<String, (String, String)>, mut exports: Vec<ForwardedExport>) -> Vec<ForwardedExport> {
    let Some(left) = node.child_by_field_name("left") else {
        return exports;
    };
    if left
        .utf8_text(source.as_bytes())
        .is_ok_and(|text| text.trim() == "module.exports")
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
            exports.push(ForwardedExport::Named { exported: "default".to_owned(), imported, module });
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
fn forwarded_namespace_identifier(node: tree_sitter::Node<'_>, source: &str, imports: &HashMap<String, (String, String)>) -> Result<String, ExportResolutionFailure> {
    let name = (JavaScriptLiteral { node, source }).semantic_javascript_name()?;
    let (module, imported) = imports.get(&name).ok_or(ExportResolutionFailure::UnboundImport)?;
    if imported != "*" || !ScopedBinding::root_binding_is_visible(node, &name, source) { return Err(ExportResolutionFailure::UnrecognizedNamespace); }
    Ok(module.clone())
}
}

impl WasmModuleSources<'_> {
    fn forwarded_commonjs_object_property(
        property: tree_sitter::Node<'_>,
        source: &str,
        imports: &HashMap<String, (String, String)>,
    ) -> Result<ForwardedExport, ExportResolutionFailure> {
        if matches!(
            property.kind(),
            "shorthand_property_identifier" | "shorthand_property_identifier_pattern"
        ) {
            let exported = (JavaScriptLiteral {
                node: property,
                source,
            })
            .semantic_javascript_name()?;
            let (module, imported) = imports
                .get(&exported)
                .ok_or(ExportResolutionFailure::UnboundImport)?;
            return Ok(ForwardedExport::Named {
                exported,
                imported: imported.clone(),
                module: module.clone(),
            });
        }
        WasmModuleSources::forwarded_namespace_member(
            (JavaScriptLiteral {
                node: property
                    .child_by_field_name("key")
                    .ok_or(ExportResolutionFailure::MissingMember)?,
                source,
            })
            .semantic_javascript_name()?,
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
        source: &str,
        imported_bindings: &HashMap<String, (String, String)>,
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
        let name = (JavaScriptLiteral {
            node: object,
            source,
        })
        .semantic_javascript_name()?;
        if !ScopedBinding::root_binding_is_visible(object, &name, source) {
            return Err(ExportResolutionFailure::UnrecognizedNamespace);
        }
        let (module, namespace) = imported_bindings
            .get(&name)
            .ok_or(ExportResolutionFailure::UnboundImport)?;
        if namespace != "*" {
            return Err(ExportResolutionFailure::UnrecognizedNamespace);
        }
        let property = node
            .child_by_field_name("property")
            .or_else(|| node.child_by_field_name("index"))
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let imported = (JavaScriptLiteral {
            node: property,
            source,
        })
        .semantic_javascript_name()?;
        Ok(ForwardedMember {
            module: module.clone(),
            imported,
        })
    }
}

impl WasmModuleSources<'_> {
    fn commonjs_named_export(
        node: tree_sitter::Node<'_>,
        source: &str,
    ) -> Result<String, ExportResolutionFailure> {
        if !matches!(node.kind(), "member_expression" | "subscript_expression") {
            return Err(ExportResolutionFailure::MissingMember);
        }
        let object = node
            .child_by_field_name("object")
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let object_text = object.utf8_text(source.as_bytes())?.trim();
        if !matches!(object_text, "exports" | "module.exports") {
            return Err(ExportResolutionFailure::UnrecognizedNamespace);
        }
        let property = node
            .child_by_field_name("property")
            .or_else(|| node.child_by_field_name("index"))
            .ok_or(ExportResolutionFailure::MissingMember)?;
        (JavaScriptLiteral {
            node: property,
            source,
        })
        .semantic_javascript_name()
        .map_err(ExportResolutionFailure::from)
    }
}

impl WasmModuleSources<'_> {
    fn required_member(
        node: tree_sitter::Node<'_>,
        source: &str,
    ) -> Result<ForwardedMember, ExportResolutionFailure> {
        if !matches!(node.kind(), "member_expression" | "subscript_expression") {
            return Err(ExportResolutionFailure::MissingMember);
        }
        let object = node
            .child_by_field_name("object")
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let module = Self::required_module(object, source)?;
        let property = node
            .child_by_field_name("property")
            .or_else(|| node.child_by_field_name("index"))
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let imported = (JavaScriptLiteral {
            node: property,
            source,
        })
        .semantic_javascript_name()?;
        Ok(ForwardedMember { module, imported })
    }
}

impl WasmModuleSources<'_> {
    fn required_module(
        node: tree_sitter::Node<'_>,
        source: &str,
    ) -> Result<String, ExportResolutionFailure> {
        let function = node
            .child_by_field_name("function")
            .ok_or(ExportResolutionFailure::NotRequireCall)?;
        if node.kind() != "call_expression"
            || function.utf8_text(source.as_bytes())? != "require"
            || !ScopedBinding::root_binding_is_visible(function, "require", source)
        {
            return Err(ExportResolutionFailure::NotRequireCall);
        }
        let arguments = node
            .child_by_field_name("arguments")
            .ok_or(ExportResolutionFailure::MissingMember)?;
        let mut cursor = arguments.walk();
        ExportResolutionFailure::MissingModuleSpecifier.first_match(
            arguments
                .named_children(&mut cursor)
                .filter(|argument| matches!(argument.kind(), "string" | "template_string"))
                .map(|node| {
                    JavaScriptLiteral { node, source }
                        .decode_static_literal()
                        .map_err(ExportResolutionFailure::from)
                }),
        )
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
    source: &'a str,
    source_path: &'a ModuleSource<'a>,
    wasm_type_names: &'a HashSet<String>,
    imports: &'a HashMap<String, (String, String)>,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ExportResolutionFailure {
    #[error("{0}")]
    Read(#[from] Arc<inputs::ModuleReadFailure>),
    #[error("invalid UTF-8 source span")]
    InvalidSource(#[from] Utf8Error),
    #[error("{0}")]
    Literal(#[from] JavaScriptLiteralFailure),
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
    module: String,
    imported: String,
}
