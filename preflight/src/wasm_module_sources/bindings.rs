use super::{ForwardedExport, ModuleSpecifier};
use crate::javascript_references::{
    CheckedSource, ImportStatement, JavaScriptName, ModuleLoad, NamespaceImport, ReferenceName,
};
use crate::javascript_scopes::{BindingQuery, BindingVisibility};
use std::collections::HashMap;
use std::iter;
use tree_sitter::Node;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ForwardedMember {
    pub(super) module: ModuleSpecifier,
    pub(super) imported: JavaScriptName,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ImportOrigin {
    Namespace(ModuleSpecifier),
    Named(ForwardedMember),
}

impl ImportOrigin {
    pub(super) fn forward_as(self, exported: JavaScriptName) -> ForwardedExport {
        match self {
            Self::Namespace(module) => ForwardedExport::Namespace { exported, module },
            Self::Named(ForwardedMember { module, imported }) => ForwardedExport::Named {
                exported,
                imported,
                module,
            },
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ModuleSyntax<'tree> {
    pub(super) node: Node<'tree>,
    pub(super) source: &'tree CheckedSource,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum SpecifierSpelling {
    Original,
    Explicit(JavaScriptName),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Specifier {
    Complete {
        name: JavaScriptName,
        spelling: SpecifierSpelling,
    },
    Incomplete,
}

impl From<ModuleSyntax<'_>> for Specifier {
    fn from(syntax: ModuleSyntax<'_>) -> Self {
        let ModuleSyntax { node, source } = syntax;
        let Some(identifier) = node.child_by_field_name("name") else {
            return Self::Incomplete;
        };
        let ReferenceName::Static(name) = source.name(identifier) else {
            return Self::Incomplete;
        };
        let spelling = match node.child_by_field_name("alias") {
            Some(alias) => match source.name(alias) {
                ReferenceName::Static(alias) => SpecifierSpelling::Explicit(alias),
                ReferenceName::Dynamic | ReferenceName::Incomplete | ReferenceName::Unsupported => {
                    return Self::Incomplete;
                }
            },
            None if node.has_error() => return Self::Incomplete,
            // The grammar can place a dangling `as` in an ERROR sibling.
            // Stop at the comma so an unrelated broken specifier cannot
            // invalidate a complete earlier one.
            None => match iter::successors(node.next_sibling(), Node::next_sibling)
                .find(|sibling| sibling.kind() != "comment")
            {
                Some(sibling) if sibling.is_error() => return Self::Incomplete,
                Some(_) | None => SpecifierSpelling::Original,
            },
        };
        Self::Complete { name, spelling }
    }
}

impl SpecifierSpelling {
    pub(super) fn apply(self, original: &JavaScriptName) -> JavaScriptName {
        match self {
            Self::Original => original.clone(),
            Self::Explicit(name) => name,
        }
    }
}

#[derive(Default)]
struct BindingSyntax<'tree> {
    imports: HashMap<JavaScriptName, ImportOrigin>,
    declarators: Vec<Node<'tree>>,
}

impl<'tree> BindingSyntax<'tree> {
    #[must_use]
    fn collect(mut self, syntax: ModuleSyntax<'tree>) -> Self {
        let ModuleSyntax { node, source } = syntax;
        match node.kind() {
            "import_statement" => return self.import(syntax),
            "variable_declarator" => self.declarators.push(node),
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self = self.collect(ModuleSyntax {
                node: child,
                source,
            });
        }
        self
    }

    #[must_use]
    fn import(mut self, syntax: ModuleSyntax<'tree>) -> Self {
        let module = match syntax.source.import_statement(syntax.node) {
            ImportStatement::Static(import) => ModuleSpecifier::from(import),
            // TypeScript's import-equals binding is handled by the direct alias collector.
            ImportStatement::RequireClause | ImportStatement::Incomplete => return self,
        };
        if let ReferenceName::Static(local) = syntax.source.default_import(syntax.node) {
            self.imports.insert(
                local,
                ImportOrigin::Named(ForwardedMember {
                    module: module.clone(),
                    imported: "default".into(),
                }),
            );
        }
        self.specifiers(ImportClause {
            syntax,
            module: &module,
        })
    }

    #[must_use]
    fn specifiers(mut self, clause: ImportClause<'_>) -> Self {
        let ImportClause { syntax, module } = clause;
        let ModuleSyntax { node, source } = syntax;
        match node.kind() {
            "namespace_import" => {
                if let NamespaceImport::Bound(local) = source.namespace_import(node) {
                    self.imports
                        .insert(local, ImportOrigin::Namespace(module.clone()));
                }
            }
            "import_specifier" => {
                if let Specifier::Complete { name, spelling } = Specifier::from(syntax) {
                    let member = ForwardedMember {
                        module: module.clone(),
                        imported: name,
                    };
                    self.imports.insert(
                        spelling.apply(&member.imported),
                        ImportOrigin::Named(member),
                    );
                }
            }
            _ => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    self = self.specifiers(ImportClause {
                        syntax: ModuleSyntax {
                            node: child,
                            source,
                        },
                        module,
                    });
                }
            }
        }
        self
    }
}

struct ImportClause<'tree> {
    syntax: ModuleSyntax<'tree>,
    module: &'tree ModuleSpecifier,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DeclarationScope {
    Program,
    Exported,
    Nested,
}

impl From<Node<'_>> for DeclarationScope {
    fn from(node: Node<'_>) -> Self {
        let Some(declaration) = node.parent() else {
            return Self::Nested;
        };
        let Some(container) = declaration.parent() else {
            return Self::Nested;
        };
        match container.kind() {
            "program" => Self::Program,
            "export_statement"
                if container
                    .parent()
                    .is_some_and(|parent| parent.kind() == "program") =>
            {
                Self::Exported
            }
            _ => Self::Nested,
        }
    }
}

impl ModuleSyntax<'_> {
    // Traverse binding positions only. Property keys and default expressions
    // are references, never declarations of the enclosing export.
    fn pattern_names(self) -> Vec<JavaScriptName> {
        let Self { node, source } = self;
        match node.kind() {
            "identifier" | "shorthand_property_identifier_pattern" => match source.name(node) {
                ReferenceName::Static(name) => vec![name],
                ReferenceName::Unsupported | ReferenceName::Dynamic | ReferenceName::Incomplete => {
                    Vec::new()
                }
            },
            "assignment_pattern" | "object_assignment_pattern" => {
                let Some(node) = node.child_by_field_name("left") else {
                    return Vec::new();
                };
                Self { node, source }.pattern_names()
            }
            "pair_pattern" => {
                let Some(node) = node.child_by_field_name("value") else {
                    return Vec::new();
                };
                Self { node, source }.pattern_names()
            }
            "object_pattern" | "array_pattern" | "rest_pattern" => {
                let mut cursor = node.walk();
                node.named_children(&mut cursor)
                    .flat_map(|node| Self { node, source }.pattern_names())
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum DeclaratorTarget {
    Identifier {
        local: JavaScriptName,
        scope: DeclarationScope,
    },
    Pattern {
        names: Vec<JavaScriptName>,
        scope: DeclarationScope,
    },
    Incomplete,
}

impl From<ModuleSyntax<'_>> for DeclaratorTarget {
    fn from(syntax: ModuleSyntax<'_>) -> Self {
        let Some(binding) = syntax.node.child_by_field_name("name") else {
            return Self::Incomplete;
        };
        let scope = DeclarationScope::from(syntax.node);
        match binding.kind() {
            "object_pattern" | "array_pattern" => {
                return Self::Pattern {
                    names: ModuleSyntax {
                        node: binding,
                        source: syntax.source,
                    }
                    .pattern_names(),
                    scope,
                };
            }
            "identifier" => {}
            _ => return Self::Incomplete,
        }
        let ReferenceName::Static(local) = syntax.source.name(binding) else {
            return Self::Incomplete;
        };
        Self::Identifier { local, scope }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Initializer {
    Require(ModuleSpecifier),
    ShadowedRequire,
    DynamicLoad,
    NamespaceMember(MemberOrigin),
    Local,
    Missing,
    Incomplete,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Declarator {
    pub(super) target: DeclaratorTarget,
    pub(super) initializer: Initializer,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum MemberOrigin {
    Imported(ForwardedMember),
    Required(ForwardedMember),
    Shadowed,
    Unbound,
    NotNamespace,
    Dynamic,
    Incomplete,
    Other,
}

pub(super) enum BindingOrigin {
    Imported(ImportOrigin),
    Shadowed,
    Unbound,
    Incomplete,
    Other,
}

/// Only checked roles enter the module's binding and forwarding tables.
/// Declarators use the complete set of static imports, including hoisted ones.
pub(super) struct ModuleBindings<'tree> {
    pub(super) program: Node<'tree>,
    pub(super) source: &'tree CheckedSource,
    pub(super) imports: HashMap<JavaScriptName, ImportOrigin>,
    pub(super) declarations: HashMap<Node<'tree>, Declarator>,
}

impl<'tree> From<ModuleSyntax<'tree>> for ModuleBindings<'tree> {
    fn from(syntax: ModuleSyntax<'tree>) -> Self {
        let BindingSyntax {
            imports,
            declarators,
        } = BindingSyntax::default().collect(syntax);
        let mut bindings = Self {
            program: syntax.node,
            source: syntax.source,
            imports,
            declarations: HashMap::new(),
        };
        for node in declarators {
            let declarator = Declarator {
                target: DeclaratorTarget::from(ModuleSyntax {
                    node,
                    source: syntax.source,
                }),
                initializer: bindings.initializer(node),
            };
            bindings = bindings.bind(&declarator);
            bindings.declarations.insert(node, declarator);
        }
        bindings
    }
}

impl ModuleBindings<'_> {
    #[must_use]
    fn bind(mut self, declarator: &Declarator) -> Self {
        let DeclaratorTarget::Identifier { local, scope } = &declarator.target else {
            return self;
        };
        let origin = match &declarator.initializer {
            Initializer::Require(module) if *scope == DeclarationScope::Program => {
                ImportOrigin::Namespace(module.clone())
            }
            Initializer::NamespaceMember(MemberOrigin::Imported(member))
                if *scope != DeclarationScope::Nested =>
            {
                ImportOrigin::Named(member.clone())
            }
            Initializer::Require(_)
            | Initializer::NamespaceMember(_)
            | Initializer::ShadowedRequire
            | Initializer::DynamicLoad
            | Initializer::Local
            | Initializer::Missing
            | Initializer::Incomplete => return self,
        };
        self.imports.insert(local.clone(), origin);
        self
    }

    fn initializer(&self, node: Node<'_>) -> Initializer {
        let value = match node.child_by_field_name("value") {
            Some(value) => value,
            None if node.has_error() => return Initializer::Incomplete,
            None => return Initializer::Missing,
        };
        match value.kind() {
            _ if value.is_missing() || value.is_error() => Initializer::Incomplete,
            "member_expression" | "subscript_expression" => {
                Initializer::NamespaceMember(self.member_origin(value))
            }
            _ => match self.source.module_load(value) {
                ModuleLoad::StaticRequire(module) => Initializer::Require(module),
                ModuleLoad::ShadowedRequire => Initializer::ShadowedRequire,
                ModuleLoad::StaticImport(_) | ModuleLoad::Dynamic => Initializer::DynamicLoad,
                ModuleLoad::OtherCall => Initializer::Local,
                ModuleLoad::Incomplete => Initializer::Incomplete,
            },
        }
    }

    pub(super) fn binding_origin(&self, node: Node<'_>) -> BindingOrigin {
        let name = match self.source.name(node) {
            ReferenceName::Static(name) => name,
            ReferenceName::Dynamic | ReferenceName::Unsupported => return BindingOrigin::Other,
            ReferenceName::Incomplete => return BindingOrigin::Incomplete,
        };
        let Some(origin) = self.imports.get(&name) else {
            return BindingOrigin::Unbound;
        };
        let query = BindingQuery {
            name: &name,
            source: self.source,
        };
        match query.root_visibility(node) {
            BindingVisibility::Visible => BindingOrigin::Imported(origin.clone()),
            BindingVisibility::Shadowed | BindingVisibility::OutsideScope => {
                BindingOrigin::Shadowed
            }
        }
    }

    pub(super) fn member_origin(&self, value: Node<'_>) -> MemberOrigin {
        match value.kind() {
            _ if value.is_missing() || value.is_error() => return MemberOrigin::Incomplete,
            "member_expression" | "subscript_expression" => {}
            _ => return MemberOrigin::Other,
        }
        let Some(object) = value.child_by_field_name("object") else {
            return MemberOrigin::Incomplete;
        };
        let imported = match self.source.member_name(value) {
            ReferenceName::Static(name) => name,
            ReferenceName::Dynamic => return MemberOrigin::Dynamic,
            ReferenceName::Incomplete => return MemberOrigin::Incomplete,
            ReferenceName::Unsupported => return MemberOrigin::Other,
        };
        match self.source.module_load(object) {
            ModuleLoad::StaticRequire(module) => {
                return MemberOrigin::Required(ForwardedMember { module, imported });
            }
            ModuleLoad::ShadowedRequire => return MemberOrigin::Shadowed,
            ModuleLoad::Dynamic | ModuleLoad::StaticImport(_) => return MemberOrigin::Dynamic,
            ModuleLoad::Incomplete => return MemberOrigin::Incomplete,
            ModuleLoad::OtherCall => {}
        }
        match self.binding_origin(object) {
            BindingOrigin::Imported(ImportOrigin::Namespace(module)) => {
                MemberOrigin::Imported(ForwardedMember { module, imported })
            }
            BindingOrigin::Imported(ImportOrigin::Named(_)) => MemberOrigin::NotNamespace,
            BindingOrigin::Shadowed => MemberOrigin::Shadowed,
            BindingOrigin::Unbound => MemberOrigin::Unbound,
            BindingOrigin::Incomplete => MemberOrigin::Incomplete,
            BindingOrigin::Other => MemberOrigin::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CheckedSource, ModuleSyntax, Specifier, SpecifierSpelling};
    use crate::javascript_literals::JavaScriptLiteral;
    use anyhow::Context;

    #[test]
    fn explicit_alias_spelling_survives_even_when_both_names_decode_identically()
    -> anyhow::Result<()> {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())?;
        let source = r"export { original, value as v\u0061lue, item as renamed };";
        let tree = parser.parse(source, None).context("export clause")?;
        let node = tree.root_node();
        let source = CheckedSource::try_from(JavaScriptLiteral { node, source })?;
        let statement = node.named_child(0).context("export statement")?;
        let clause = statement.named_child(0).context("named exports")?;
        let mut cursor = clause.walk();
        let specifiers = clause
            .named_children(&mut cursor)
            .map(|node| {
                Specifier::from(ModuleSyntax {
                    node,
                    source: &source,
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(
            specifiers,
            [
                Specifier::Complete {
                    name: "original".into(),
                    spelling: SpecifierSpelling::Original
                },
                Specifier::Complete {
                    name: "value".into(),
                    spelling: SpecifierSpelling::Explicit("value".into())
                },
                Specifier::Complete {
                    name: "item".into(),
                    spelling: SpecifierSpelling::Explicit("renamed".into())
                },
            ]
        );
        Ok(())
    }
}
