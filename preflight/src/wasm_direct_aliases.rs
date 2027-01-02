use crate::javascript_references::{
    CheckedSource, ExportOrigin, ImportStatement, JavaScriptName, ModuleLoad, ModuleSpecifier,
    ReferenceName,
};
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_dynamic_aliases::DynamicWasmAliases;
use crate::wasm_inventory::WasmInventory;
use crate::wasm_module_sources::inputs::ModuleSource;
use crate::wasm_module_sources::{ExportResolutionFailure, SymbolQuery, WasmModuleSources};
use std::collections::{HashMap, HashSet};
use std::iter;
use tree_sitter::Node;

#[derive(Clone, Copy)]
pub(super) struct DirectWasmAliases<'scan> {
    pub(super) node: Node<'scan>,
    pub(super) source: &'scan CheckedSource,
    pub(super) source_path: &'scan ModuleSource<'scan>,
    pub(super) inventory: &'scan WasmInventory,
}

#[derive(Default)]
pub(super) struct DirectAliasInventory {
    pub(super) wasm_namespace_bindings: HashMap<JavaScriptName, ModuleSpecifier>,
    pub(super) wasm_class_bindings: HashMap<JavaScriptName, JavaScriptName>,
    pub(super) imported_callable_bindings: HashSet<JavaScriptName>,
    pub(super) lines: Vec<usize>,
}

enum Directive {
    Specifiers {
        module: ModuleSpecifier,
        origin: ImportOrigin,
    },
    ImportEquals {
        binding: JavaScriptName,
        module: ModuleSpecifier,
    },
    LocalExport,
    UnresolvedImport(ExportResolutionFailure),
    TypeOnlyAssignment,
    Incomplete,
    Unrelated,
}

impl From<DirectWasmAliases<'_>> for Directive {
    fn from(site: DirectWasmAliases<'_>) -> Self {
        let DirectWasmAliases { node, source, .. } = site;
        match node.kind() {
            "import_statement" => site.import(),
            "export_statement" => match source.export_origin(node) {
                ExportOrigin::ReExport(module) => Self::Specifiers {
                    module,
                    origin: ImportOrigin::ReExport,
                },
                ExportOrigin::Local => Self::LocalExport,
                ExportOrigin::Incomplete => Self::Incomplete,
            },
            "call_expression" if node.has_error() => site.recovered_type_import(),
            _ => Self::Unrelated,
        }
    }
}

impl DirectWasmAliases<'_> {
    fn import(self) -> Directive {
        let module = match self.source.import_statement(self.node) {
            ImportStatement::Static(import) => ModuleSpecifier::from(import),
            ImportStatement::RequireClause => return self.import_equals(),
            ImportStatement::Incomplete => return Directive::Incomplete,
        };
        let source = WasmModuleSources {
            module: &module,
            source_path: self.source_path,
        };
        match source.resolve() {
            Ok(module) => Directive::Specifiers {
                module,
                origin: ImportOrigin::Wasm,
            },
            Err(reason) => Directive::UnresolvedImport(reason),
        }
    }

    fn import_equals(self) -> Directive {
        let mut cursor = self.node.walk();
        // The modifier belongs to the statement, outside the require clause.
        let clause = match self
            .node
            .children(&mut cursor)
            .find(|child| matches!(child.kind(), "type" | "typeof" | "import_require_clause"))
        {
            Some(child) if child.kind() == "import_require_clause" => child,
            Some(_) => return Directive::TypeOnlyAssignment,
            None => return Directive::Incomplete,
        };
        let ReferenceName::Static(binding) = self.source.identifier_child(clause) else {
            return Directive::Incomplete;
        };
        match self.source.import_statement(clause) {
            ImportStatement::Static(import) => Directive::ImportEquals {
                binding,
                module: import.into(),
            },
            ImportStatement::Incomplete | ImportStatement::RequireClause => Directive::Incomplete,
        }
    }

    // The grammar represents "import type = require(...)" as a top-level
    // import call with the assignment tokens inside a single ERROR node.
    fn recovered_type_import(self) -> Directive {
        let node = self.node;
        let Some(statement) = node
            .parent()
            .filter(|node| node.kind() == "expression_statement")
        else {
            return Directive::Unrelated;
        };
        let Some("program") = statement.parent().map(|scope| scope.kind()) else {
            return Directive::Unrelated;
        };
        let Some("import") = node
            .child_by_field_name("function")
            .map(|callee| callee.kind())
        else {
            return Directive::Unrelated;
        };
        let Some(assignment) = node.named_child(1).filter(Node::is_error) else {
            return Directive::Unrelated;
        };
        let mut cursor = assignment.walk();
        let Some(arguments) = node.child_by_field_name("arguments") else {
            return Directive::Incomplete;
        };
        let Some("string") = arguments.named_child(0).map(|argument| argument.kind()) else {
            return Directive::Incomplete;
        };
        match self.source.module_load(node) {
            ModuleLoad::StaticImport(module)
                if arguments.named_child_count() == 1
                    && assignment
                        .children(&mut cursor)
                        .map(|token| token.kind())
                        .eq(["type", "=", "require"]) =>
            {
                Directive::ImportEquals {
                    binding: "type".into(),
                    module,
                }
            }
            ModuleLoad::StaticImport(_) | ModuleLoad::Incomplete | ModuleLoad::Dynamic => {
                Directive::Incomplete
            }
            ModuleLoad::StaticRequire(_) | ModuleLoad::ShadowedRequire | ModuleLoad::OtherCall => {
                Directive::Unrelated
            }
        }
    }
}

impl DirectAliasInventory {
    #[must_use]
    pub(super) fn collect(mut self, site: DirectWasmAliases<'_>) -> Self {
        match Directive::from(site) {
            Directive::Specifiers { module, origin } => {
                let aliases = DynamicWasmAliases {
                    site,
                    module: &module,
                    origin,
                };
                self.collect_default_import(aliases)
                    .collect_specifiers(aliases)
            }
            Directive::ImportEquals { binding, module } => {
                let origin = WasmModuleSources {
                    module: &module,
                    source_path: site.source_path,
                };
                match origin.resolve() {
                    Ok(module) => {
                        self.wasm_namespace_bindings.insert(binding, module);
                    }
                    // The owner of the module input rejects unreadable sources at finish().
                    Err(ExportResolutionFailure::Read(_) | ExportResolutionFailure::Module(_)) => {
                        return self;
                    }
                    Err(
                        ExportResolutionFailure::NoMatchingExport
                        | ExportResolutionFailure::NoMatchingFactory
                        | ExportResolutionFailure::RepeatedExport,
                    ) => {}
                }
                self
            }
            // Only resolved WASM imports can bind specifiers. ModuleInputs
            // retains read and resolver failures for finish().
            Directive::UnresolvedImport(
                ExportResolutionFailure::NoMatchingExport
                | ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::RepeatedExport
                | ExportResolutionFailure::Read(_)
                | ExportResolutionFailure::Module(_),
            )
            | Directive::LocalExport
            | Directive::TypeOnlyAssignment
            | Directive::Incomplete => self,
            Directive::Unrelated => {
                let mut cursor = site.node.walk();
                for node in site.node.named_children(&mut cursor) {
                    self = self.collect(DirectWasmAliases { node, ..site });
                }
                self
            }
        }
    }

    #[must_use]
    fn collect_default_import(mut self, aliases: DynamicWasmAliases<'_>) -> Self {
        let DynamicWasmAliases {
            site,
            module,
            origin,
        } = aliases;
        let ImportOrigin::Wasm = origin else {
            return self;
        };
        let binding = match site.source.default_import(site.node) {
            ReferenceName::Static(binding) if !site.node.is_type_only_import() => binding,
            ReferenceName::Static(_)
            | ReferenceName::Unsupported
            | ReferenceName::Dynamic
            | ReferenceName::Incomplete => return self,
        };
        match (SymbolQuery {
            module,
            exported_name: &"default".into(),
            source_path: site.source_path,
        })
        .callable_name(&site.inventory.callable_names)
        {
            Ok(authored) => {
                match SpecifierName::from(ExplicitSpecifier {
                    imported: &authored,
                    local: binding,
                }) {
                    SpecifierName::Renamed(local) => {
                        self.lines.push(1 + site.node.start_position().row);
                        self.imported_callable_bindings.insert(local);
                    }
                    SpecifierName::Repeated | SpecifierName::Original => {
                        self.imported_callable_bindings.insert(authored);
                    }
                }
            }
            // The module owner retains read/resolution failures for finish().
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

#[derive(Clone, Copy)]
pub(super) enum ImportOrigin {
    Wasm,
    ReExport,
}

pub(super) enum SpecifierName {
    Original,
    Repeated,
    Renamed(JavaScriptName),
}

struct ExplicitSpecifier<'a> {
    imported: &'a JavaScriptName,
    local: JavaScriptName,
}

impl From<ExplicitSpecifier<'_>> for SpecifierName {
    fn from(ExplicitSpecifier { imported, local }: ExplicitSpecifier<'_>) -> Self {
        match imported == &local {
            true => Self::Repeated,
            false => Self::Renamed(local),
        }
    }
}

pub(super) struct NamedSpecifier<'tree> {
    pub(super) imported: JavaScriptName,
    pub(super) spelling: SpecifierName,
    pub(super) name: Node<'tree>,
}

impl NamedSpecifier<'_> {
    pub(super) fn local(&self) -> &JavaScriptName {
        match &self.spelling {
            SpecifierName::Original | SpecifierName::Repeated => &self.imported,
            SpecifierName::Renamed(local) => local,
        }
    }
}

pub(super) enum Specifier<'tree> {
    Named(NamedSpecifier<'tree>),
    Dynamic,
    Incomplete,
    Unsupported,
}

impl CheckedSource {
    pub(super) fn specifier<'tree>(&self, node: Node<'tree>) -> Specifier<'tree> {
        let Some(name) = node.child_by_field_name("name") else {
            return Specifier::Incomplete;
        };
        let imported = match self.name(name) {
            ReferenceName::Static(imported) => imported,
            ReferenceName::Incomplete => return Specifier::Incomplete,
            ReferenceName::Dynamic => return Specifier::Dynamic,
            ReferenceName::Unsupported => return Specifier::Unsupported,
        };
        let spelling = match node.child_by_field_name("alias") {
            // In an unfinished "name as", the grammar may place ERROR
            // beside the specifier after intervening comments. A comma
            // terminates this specifier and protects its valid siblings.
            None if node.has_error() => return Specifier::Incomplete,
            None => match iter::successors(node.next_sibling(), Node::next_sibling)
                .find(|sibling| sibling.kind() != "comment")
            {
                Some(sibling) if sibling.is_error() => return Specifier::Incomplete,
                Some(_) | None => SpecifierName::Original,
            },
            Some(alias) => match self.name(alias) {
                ReferenceName::Static(local) => SpecifierName::from(ExplicitSpecifier {
                    imported: &imported,
                    local,
                }),
                ReferenceName::Incomplete => return Specifier::Incomplete,
                ReferenceName::Dynamic => return Specifier::Dynamic,
                ReferenceName::Unsupported => return Specifier::Unsupported,
            },
        };
        Specifier::Named(NamedSpecifier {
            name,
            imported,
            spelling,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{CheckedSource, NamedSpecifier, Specifier, SpecifierName};
    use crate::javascript_literals::JavaScriptLiteral;
    use anyhow::Context;
    use tree_sitter::Parser;

    #[test]
    fn a_recovered_alias_keeps_its_own_spelling_separate_from_the_previous_specifiers()
    -> anyhow::Result<()> {
        let source = r"export { first, second as s\u0065cond, third /* name */ as };";
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())?;
        let tree = parser.parse(source, None).context("TypeScript fixture")?;
        let node = tree.root_node();
        let checked = CheckedSource::try_from(JavaScriptLiteral { node, source })?;
        let clause = node
            .named_child(0)
            .context("export")?
            .named_child(0)
            .context("clause")?;
        let mut cursor = clause.walk();
        let mut specifiers = clause
            .named_children(&mut cursor)
            .filter(|node| node.kind() == "export_specifier")
            .map(|node| checked.specifier(node));
        assert!(matches!(
            specifiers.next(),
            Some(Specifier::Named(NamedSpecifier {
                spelling: SpecifierName::Original,
                ..
            }))
        ));
        assert!(matches!(
            specifiers.next(),
            Some(Specifier::Named(NamedSpecifier {
                spelling: SpecifierName::Repeated,
                ..
            }))
        ));
        assert!(matches!(specifiers.next(), Some(Specifier::Incomplete)));
        Ok(())
    }
}
