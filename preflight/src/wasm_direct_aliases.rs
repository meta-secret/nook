use crate::javascript_references::{
    CheckedSource, ExportOrigin, ImportStatement, JavaScriptName, ModuleLoad, ModuleSpecifier,
    ReferenceName,
};
use crate::typescript_runtime::TypeScriptRuntimeNode;
pub struct DirectWasmAliases<'scan> {
    pub node: tree_sitter::Node<'scan>,
    pub source: &'scan CheckedSource,
    pub source_path: &'scan ModuleSource<'scan>,
    pub first_line: usize,
    pub callable_names: &'scan HashSet<JavaScriptName>,
    pub wasm_type_names: &'scan HashSet<JavaScriptName>,
    pub wasm_namespace_bindings: HashMap<JavaScriptName, ModuleSpecifier>,
    pub wasm_class_bindings: HashMap<JavaScriptName, JavaScriptName>,
    pub imported_callable_bindings: HashSet<JavaScriptName>,
    pub lines: Vec<usize>,
}
use crate::wasm_module_sources::inputs::ModuleSource;
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

use crate::wasm_dynamic_aliases::DynamicWasmAliases;
use crate::wasm_module_sources::WasmModuleSources;

#[allow(clippy::too_many_arguments)]
impl DirectWasmAliases<'_> {
    #[expect(
        clippy::too_many_lines,
        reason = "one syntax-tree traversal owns direct alias classification"
    )]
    pub fn collect_direct_wasm_aliases_and_bindings(self) -> DirectAliasInventory {
        let Self {
            node,
            source,
            source_path,
            first_line,
            callable_names,
            wasm_type_names,
            mut wasm_namespace_bindings,
            mut wasm_class_bindings,
            mut imported_callable_bindings,
            mut lines,
        } = self;
        if (node.kind() == "import_statement"
            || (node.kind() == "call_expression" && node.has_error()))
            && let Ok(ImportEqualsBinding { binding, module }) =
                DirectWasmAliases::import_equals_binding(node, source)
            && (WasmModuleSources {
                module: &module,
                source_path,
            })
            .is_wasm_callable_source()
        {
            wasm_namespace_bindings.insert(binding, module);
            return DirectAliasInventory {
                wasm_namespace_bindings,
                wasm_class_bindings,
                imported_callable_bindings,
                lines,
            };
        }
        if matches!(node.kind(), "import_statement" | "export_statement") {
            if let Ok(module) = DirectWasmAliases::module_specifier(node, source) {
                if node.kind() == "import_statement"
                    && (WasmModuleSources {
                        module: &module,
                        source_path,
                    })
                    .is_wasm_callable_source()
                {
                    wasm_namespace_bindings = (DynamicWasmAliases {
                        node,
                        source,
                        source_path,
                        module: &module,
                        wasm_namespace_bindings,
                    })
                    .collect_namespace_import_bindings();
                    (imported_callable_bindings, lines) =
                        DirectWasmAliases::collect_default_callable_import(
                            node,
                            source,
                            source_path,
                            &module,
                            first_line,
                            callable_names,
                            imported_callable_bindings,
                            lines,
                        );
                    wasm_class_bindings = DynamicWasmAliases::collect_wasm_type_import_bindings(
                        node,
                        source,
                        source_path,
                        &module,
                        wasm_type_names,
                        wasm_class_bindings,
                    );
                }
                (imported_callable_bindings, lines) =
                    DirectWasmAliases::collect_callable_alias_specifiers(
                        node,
                        source,
                        source_path,
                        &module,
                        first_line,
                        callable_names,
                        imported_callable_bindings,
                        lines,
                    );
            }
            return DirectAliasInventory {
                wasm_namespace_bindings,
                wasm_class_bindings,
                imported_callable_bindings,
                lines,
            };
        }

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            DirectAliasInventory {
                wasm_namespace_bindings,
                wasm_class_bindings,
                imported_callable_bindings,
                lines,
            } = (DirectWasmAliases {
                node: child,
                source,
                source_path,
                first_line,
                callable_names,
                wasm_type_names,
                wasm_namespace_bindings,
                wasm_class_bindings,
                imported_callable_bindings,
                lines,
            })
            .collect_direct_wasm_aliases_and_bindings();
        }
        DirectAliasInventory {
            wasm_namespace_bindings,
            wasm_class_bindings,
            imported_callable_bindings,
            lines,
        }
    }
}

impl DirectWasmAliases<'_> {
    fn import_equals_binding(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
    ) -> Result<ImportEqualsBinding, ImportSyntaxFailure> {
        if node.kind() == "call_expression" {
            return Self::recovered_type_import(node, source);
        }
        let mut cursor = node.walk();
        // The modifier is a token on the statement, outside the require clause.
        let clause = node
            .children(&mut cursor)
            .take_while(|child| !matches!(child.kind(), "type" | "typeof"))
            .find(|child| child.kind() == "import_require_clause")
            .ok_or(ImportSyntaxFailure::NotRequire)?;
        let ReferenceName::Static(binding) = source.identifier_child(clause) else {
            return Err(ImportSyntaxFailure::MissingAssignment);
        };
        let module = Self::module_specifier(clause, source)?;
        Ok(ImportEqualsBinding { binding, module })
    }

    // The TypeScript grammar represents `import type = require("...")`
    // as a call with the three assignment tokens inside one ERROR node.
    fn recovered_type_import(
        node: Node<'_>,
        source: &CheckedSource,
    ) -> Result<ImportEqualsBinding, ImportSyntaxFailure> {
        let statement = node
            .parent()
            .filter(|parent| parent.kind() == "expression_statement");
        if statement
            .and_then(|parent| parent.parent())
            .is_none_or(|scope| scope.kind() != "program")
            || node
                .child_by_field_name("function")
                .is_none_or(|function| function.kind() != "import")
        {
            return Err(ImportSyntaxFailure::NotRequire);
        }
        let assignment = node
            .named_child(1)
            .filter(Node::is_error)
            .ok_or(ImportSyntaxFailure::MissingAssignment)?;
        let mut cursor = assignment.walk();
        if !assignment
            .children(&mut cursor)
            .map(|token| token.kind())
            .eq(["type", "=", "require"])
        {
            return Err(ImportSyntaxFailure::NotRequire);
        }
        node.child_by_field_name("arguments")
            .filter(|arguments| arguments.named_child_count() == 1)
            .and_then(|arguments| arguments.named_child(0))
            .filter(|argument| argument.kind() == "string")
            .ok_or(ImportSyntaxFailure::MissingModule)?;
        let ModuleLoad::StaticImport(module) = source.module_load(node) else {
            return Err(ImportSyntaxFailure::MissingModule);
        };
        Ok(ImportEqualsBinding {
            binding: "type".into(),
            module,
        })
    }
}

#[allow(clippy::too_many_arguments)]
impl DirectWasmAliases<'_> {
    fn collect_default_callable_import(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        module: &ModuleSpecifier,
        first_line: usize,
        callable_names: &HashSet<JavaScriptName>,
        mut bindings: HashSet<JavaScriptName>,
        mut lines: Vec<usize>,
    ) -> (HashSet<JavaScriptName>, Vec<usize>) {
        let Ok(authored_name) = WasmModuleSources::wasm_callable_export_name(
            module,
            &"default".into(),
            source_path,
            callable_names,
        ) else {
            return (bindings, lines);
        };
        let ReferenceName::Static(binding) = source.default_import(node) else {
            return (bindings, lines);
        };
        if node.is_type_only_import() {
            return (bindings, lines);
        }
        bindings.insert(binding.to_owned());
        if binding != authored_name {
            lines.push(first_line + node.start_position().row);
        }
        (bindings, lines)
    }
}

impl DirectWasmAliases<'_> {
    fn module_specifier(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
    ) -> Result<ModuleSpecifier, ImportSyntaxFailure> {
        match node.kind() {
            "export_statement" => match source.export_origin(node) {
                ExportOrigin::ReExport(module) => Ok(module),
                ExportOrigin::Local | ExportOrigin::Incomplete => {
                    Err(ImportSyntaxFailure::MissingModule)
                }
            },
            _ => match source.import_statement(node) {
                ImportStatement::Static(import) => Ok(import.into()),
                ImportStatement::RequireClause | ImportStatement::Incomplete => {
                    Err(ImportSyntaxFailure::MissingModule)
                }
            },
        }
    }
}

#[allow(clippy::too_many_arguments)]
impl DirectWasmAliases<'_> {
    fn collect_callable_alias_specifiers(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        module: &ModuleSpecifier,
        first_line: usize,
        callable_names: &HashSet<JavaScriptName>,
        mut imported_callable_bindings: HashSet<JavaScriptName>,
        mut lines: Vec<usize>,
    ) -> (HashSet<JavaScriptName>, Vec<usize>) {
        if matches!(node.kind(), "import_specifier" | "export_specifier")
            && let Some(authored_name_node) = node.child_by_field_name("name")
            && let ReferenceName::Static(authored_name) = source.name(authored_name_node)
            && callable_names.contains(&authored_name)
            && WasmModuleSources::is_wasm_callable_export(module, &authored_name, source_path)
        {
            let local = match node.child_by_field_name("alias") {
                None => authored_name.clone(),
                Some(alias) => match source.name(alias) {
                    ReferenceName::Static(local) => local,
                    ReferenceName::Incomplete
                    | ReferenceName::Unsupported
                    | ReferenceName::Dynamic => return (imported_callable_bindings, lines),
                },
            };
            if local != authored_name {
                lines.push(first_line + authored_name_node.start_position().row);
            }
            if node.kind() == "import_specifier" {
                imported_callable_bindings.insert(local);
            }
            return (imported_callable_bindings, lines);
        }

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            (imported_callable_bindings, lines) =
                DirectWasmAliases::collect_callable_alias_specifiers(
                    child,
                    source,
                    source_path,
                    module,
                    first_line,
                    callable_names,
                    imported_callable_bindings,
                    lines,
                );
        }
        (imported_callable_bindings, lines)
    }
}

#[derive(Default)]
pub(super) struct DirectAliasInventory {
    pub(super) wasm_namespace_bindings: HashMap<JavaScriptName, ModuleSpecifier>,
    pub(super) wasm_class_bindings: HashMap<JavaScriptName, JavaScriptName>,
    pub(super) imported_callable_bindings: HashSet<JavaScriptName>,
    pub(super) lines: Vec<usize>,
}

struct ImportEqualsBinding {
    binding: JavaScriptName,
    module: ModuleSpecifier,
}
#[derive(Debug, thiserror::Error)]
enum ImportSyntaxFailure {
    #[error("missing import assignment")]
    MissingAssignment,
    #[error("not a require call")]
    NotRequire,
    #[error("missing module")]
    MissingModule,
}
