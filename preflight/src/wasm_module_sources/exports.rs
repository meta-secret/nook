use super::bindings::{
    BindingOrigin, Declarator, DeclaratorTarget, ImportOrigin, Initializer, MemberOrigin,
    ModuleBindings, ModuleSyntax,
};
use super::{ForwardedExport, ModuleSpecifier};
use crate::javascript_references::{ExportOrigin, JavaScriptName, ReferenceName, Specifier};
use tree_sitter::Node;

pub(super) struct ExportCollector<'scan, 'tree> {
    pub(super) bindings: &'scan ModuleBindings<'tree>,
    pub(super) exports: Vec<ForwardedExport>,
}

#[derive(Clone, Copy)]
pub(super) enum ExportForm<'tree> {
    Default(Node<'tree>),
    Declaration(Node<'tree>),
    Assignment(Node<'tree>),
    Clause(Node<'tree>),
    Namespace(Node<'tree>),
    Wildcard,
    Other,
    Incomplete,
}

impl<'tree> From<Node<'tree>> for ExportForm<'tree> {
    fn from(node: Node<'tree>) -> Self {
        let mut cursor = node.walk();
        for token in node.children(&mut cursor) {
            match token.kind() {
                "default" => return Self::default_value(node),
                "=" => return Self::assignment(node),
                "export_clause" => return Self::Clause(token),
                "namespace_export" => return Self::Namespace(token),
                "*" => return Self::Wildcard,
                _ => {}
            }
        }
        match node.child_by_field_name("declaration") {
            Some(declaration) => Self::Declaration(declaration),
            None if node.has_error() => Self::Incomplete,
            None => Self::Other,
        }
    }
}

impl<'tree> ExportForm<'tree> {
    fn default_value(node: Node<'tree>) -> Self {
        match node
            .child_by_field_name("value")
            .or_else(|| node.child_by_field_name("declaration"))
        {
            Some(value) if !value.is_missing() => Self::Default(value),
            Some(_) | None => Self::Incomplete,
        }
    }

    fn assignment(node: Node<'tree>) -> Self {
        let mut cursor = node.walk();
        match node
            .named_children(&mut cursor)
            .find(|child| !child.is_extra())
        {
            Some(value) if !value.is_missing() => Self::Assignment(value),
            Some(_) | None => Self::Incomplete,
        }
    }
}

enum DeclarationExport<'tree> {
    NamedFunction(JavaScriptName),
    NamedClass(JavaScriptName),
    AnonymousDefault,
    Variables(Node<'tree>),
    Other,
    Incomplete,
}

impl<'tree> From<ModuleSyntax<'tree>> for DeclarationExport<'tree> {
    fn from(syntax: ModuleSyntax<'tree>) -> Self {
        let ModuleSyntax { node, source } = syntax;
        let kind = match node.kind() {
            "function_declaration" | "generator_function_declaration" => Self::NamedFunction,
            "class_declaration" => Self::NamedClass,
            "lexical_declaration" | "variable_declaration" => return Self::Variables(node),
            "function_expression" | "generator_function" | "class" => {
                return Self::AnonymousDefault;
            }
            _ => return Self::Other,
        };
        match node.child_by_field_name("name") {
            Some(name) => match source.name(name) {
                ReferenceName::Static(name) => kind(name),
                ReferenceName::Incomplete | ReferenceName::Unsupported | ReferenceName::Dynamic => {
                    Self::Incomplete
                }
            },
            None => Self::Incomplete,
        }
    }
}

enum DefaultTarget {
    Identifier(JavaScriptName),
    Member(MemberOrigin),
    Other,
    Incomplete,
}

enum VariableExport {
    Forwarded(ForwardedExport),
    Local(JavaScriptName),
    Pattern(Vec<JavaScriptName>),
    Incomplete,
}

impl From<&Declarator> for VariableExport {
    fn from(declarator: &Declarator) -> Self {
        let local = match &declarator.target {
            DeclaratorTarget::Identifier { local, .. } => local,
            DeclaratorTarget::Pattern { names, .. } => return Self::Pattern(names.clone()),
            DeclaratorTarget::Incomplete => return Self::Incomplete,
        };
        match &declarator.initializer {
            Initializer::NamespaceMember(MemberOrigin::Imported(member)) => {
                Self::Forwarded(ImportOrigin::Named(member.clone()).forward_as(local.clone()))
            }
            Initializer::Incomplete | Initializer::NamespaceMember(MemberOrigin::Incomplete) => {
                Self::Incomplete
            }
            Initializer::Local
            | Initializer::Missing
            | Initializer::Require(_)
            | Initializer::ShadowedRequire
            | Initializer::DynamicLoad
            | Initializer::NamespaceMember(
                MemberOrigin::Required(_)
                | MemberOrigin::Shadowed
                | MemberOrigin::NotNamespace
                | MemberOrigin::Unbound
                | MemberOrigin::Dynamic
                | MemberOrigin::Other,
            ) => Self::Local(local.clone()),
        }
    }
}

enum ClauseOrigin {
    Local,
    ReExport(ModuleSpecifier),
}

struct NamespaceExport<'tree> {
    node: Node<'tree>,
    module: ModuleSpecifier,
}

struct LocalExport {
    name: JavaScriptName,
    exported: JavaScriptName,
}

struct ExportClause<'tree> {
    node: Node<'tree>,
    origin: ClauseOrigin,
}

impl<'tree> ExportCollector<'_, 'tree> {
    #[must_use]
    pub(super) fn collect(mut self, node: Node<'tree>) -> Self {
        match node.kind() {
            "export_statement"
                if node
                    .parent()
                    .is_some_and(|parent| parent.kind() == "program") =>
            {
                return self.statement(node);
            }
            "assignment_expression" => return self.common_js(node),
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self = self.collect(child);
        }
        self
    }

    #[must_use]
    fn statement(mut self, node: Node<'tree>) -> Self {
        let origin = self.bindings.source.export_origin(node);
        match origin {
            ExportOrigin::Incomplete => self,
            ExportOrigin::Local => self.local(ExportForm::from(node)),
            ExportOrigin::ReExport(module) => {
                match ExportForm::from(node) {
                    ExportForm::Clause(node) => {
                        return self.clause(ExportClause {
                            node,
                            origin: ClauseOrigin::ReExport(module),
                        });
                    }
                    ExportForm::Namespace(node) => {
                        return self.namespace(NamespaceExport { node, module });
                    }
                    ExportForm::Wildcard => self.exports.push(ForwardedExport::All { module }),
                    ExportForm::Assignment(_)
                    | ExportForm::Declaration(_)
                    | ExportForm::Default(_)
                    | ExportForm::Incomplete
                    | ExportForm::Other => {}
                }
                self
            }
        }
    }

    #[must_use]
    fn namespace(mut self, namespace: NamespaceExport<'tree>) -> Self {
        let NamespaceExport { node, module } = namespace;
        let mut cursor = node.walk();
        let Some(alias) = node
            .named_children(&mut cursor)
            .find(|child| matches!(child.kind(), "identifier" | "string"))
        else {
            return self;
        };
        if let ReferenceName::Static(exported) = self.bindings.source.name(alias) {
            self.exports
                .push(ForwardedExport::Namespace { exported, module });
        }
        self
    }

    #[must_use]
    fn local(mut self, form: ExportForm<'tree>) -> Self {
        let source = self.bindings.source;
        match form {
            ExportForm::Clause(node) => {
                return self.clause(ExportClause {
                    node,
                    origin: ClauseOrigin::Local,
                });
            }
            ExportForm::Assignment(value) => {
                if let BindingOrigin::Imported(ImportOrigin::Namespace(module)) =
                    self.bindings.binding_origin(value)
                {
                    self.exports.push(ForwardedExport::CommonJs { module });
                }
            }
            ExportForm::Declaration(node) => {
                match DeclarationExport::from(ModuleSyntax { node, source }) {
                    DeclarationExport::NamedClass(exported)
                    | DeclarationExport::NamedFunction(exported) => {
                        self.exports.push(ForwardedExport::Local { exported });
                    }
                    DeclarationExport::Variables(variables) => return self.variables(variables),
                    DeclarationExport::AnonymousDefault
                    | DeclarationExport::Other
                    | DeclarationExport::Incomplete => {}
                }
            }
            ExportForm::Default(value) => return self.default_export(value),
            ExportForm::Other
            | ExportForm::Incomplete
            | ExportForm::Namespace(_)
            | ExportForm::Wildcard => {}
        }
        self
    }

    #[must_use]
    fn clause(mut self, clause: ExportClause<'tree>) -> Self {
        let mut cursor = clause.node.walk();
        for node in clause.node.named_children(&mut cursor) {
            let "export_specifier" = node.kind() else {
                continue;
            };
            let Specifier::Named(specifier) = self.bindings.source.specifier(node) else {
                continue;
            };
            let exported = specifier.local().clone();
            let name = specifier.imported;
            let entry = match &clause.origin {
                ClauseOrigin::ReExport(module) => ForwardedExport::Named {
                    exported,
                    imported: name,
                    module: module.clone(),
                },
                ClauseOrigin::Local => self.bindings.forward_local(LocalExport { name, exported }),
            };
            self.exports.push(entry);
        }
        self
    }

    #[must_use]
    fn variables(mut self, variables: Node<'tree>) -> Self {
        let mut cursor = variables.walk();
        for node in variables.named_children(&mut cursor) {
            let Some(declarator) = self.bindings.declarations.get(&node) else {
                continue;
            };
            match VariableExport::from(declarator) {
                VariableExport::Forwarded(export) => self.exports.push(export),
                VariableExport::Local(exported) => {
                    self.exports.push(ForwardedExport::Local { exported })
                }
                VariableExport::Pattern(names) => self.exports.extend(
                    names
                        .into_iter()
                        .map(|exported| ForwardedExport::Local { exported }),
                ),
                VariableExport::Incomplete => {}
            }
        }
        self
    }

    #[must_use]
    fn default_export(mut self, value: Node<'tree>) -> Self {
        let exported = JavaScriptName::from("default");
        let entry = match self.bindings.default_target(value) {
            DefaultTarget::Identifier(name) => {
                self.bindings.forward_local(LocalExport { name, exported })
            }
            DefaultTarget::Member(MemberOrigin::Imported(member)) => {
                ImportOrigin::Named(member).forward_as(exported)
            }
            DefaultTarget::Incomplete | DefaultTarget::Member(MemberOrigin::Incomplete) => {
                return self;
            }
            DefaultTarget::Member(
                MemberOrigin::Shadowed
                | MemberOrigin::Unbound
                | MemberOrigin::Required(_)
                | MemberOrigin::NotNamespace
                | MemberOrigin::Dynamic
                | MemberOrigin::Other,
            )
            | DefaultTarget::Other => ForwardedExport::Local { exported },
        };
        self.exports.push(entry);
        self
    }
}

impl ModuleBindings<'_> {
    fn forward_local(&self, local: LocalExport) -> ForwardedExport {
        let LocalExport { name, exported } = local;
        match self.imports.get(&name) {
            Some(origin) => origin.clone().forward_as(exported),
            None => ForwardedExport::LocalBinding {
                exported,
                local: name,
            },
        }
    }

    fn default_target(&self, node: Node<'_>) -> DefaultTarget {
        match node.kind() {
            "identifier" => match self.source.name(node) {
                ReferenceName::Static(name) => DefaultTarget::Identifier(name),
                ReferenceName::Incomplete => DefaultTarget::Incomplete,
                ReferenceName::Dynamic | ReferenceName::Unsupported => DefaultTarget::Other,
            },
            "member_expression" | "subscript_expression" => {
                DefaultTarget::Member(self.member_origin(node))
            }
            _ => match DeclarationExport::from(ModuleSyntax {
                node,
                source: self.source,
            }) {
                DeclarationExport::Incomplete => DefaultTarget::Incomplete,
                DeclarationExport::NamedFunction(_)
                | DeclarationExport::NamedClass(_)
                | DeclarationExport::AnonymousDefault
                | DeclarationExport::Variables(_)
                | DeclarationExport::Other => DefaultTarget::Other,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::javascript_references::JavaScriptName;
    use crate::wasm_module_sources::inputs::ModuleInputs;
    use crate::wasm_module_sources::local_resolution::ModuleResolutionFailure;
    use crate::wasm_module_sources::{ExportResolutionFailure, SymbolQuery};
    use std::fs;

    #[test]
    fn nested_member_declarations_cannot_replace_root_imports_or_exports() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path().canonicalize()?;
        fs::write(
            root.join("bridge.ts"),
            r#"
            function inspect() {
                const connect = wasm.connect;
                const generate_secret_id = socket.generate_secret_id;
                const top = socket.top;
            }
            import * as wasm from "$app-wasm";
            import * as socket from "socket-lib";
            import { connect } from "socket-lib";
            import { generate_secret_id } from "$app-wasm";
            export const top = wasm.top;
            export { connect, generate_secret_id, top as alias };
        "#,
        )?;
        let inputs = ModuleInputs::for_directory(&root)?;
        let consumer = root.join("consumer.ts");
        let source = inputs.source(&consumer);
        assert!(matches!(
            SymbolQuery {
                module: &"./bridge".into(),
                exported_name: &"connect".into(),
                source_path: &source
            }
            .resolve(),
            Err(ExportResolutionFailure::Module(
                ModuleResolutionFailure::Resolve(_)
            ))
        ));
        for exported in ["generate_secret_id", "top", "alias"] {
            assert_eq!(
                SymbolQuery {
                    module: &"./bridge".into(),
                    exported_name: &exported.into(),
                    source_path: &source
                }
                .resolve()?,
                JavaScriptName::from(exported)
            );
        }
        inputs.finish()?;
        Ok(())
    }

    #[test]
    fn declared_names_in_patterns_and_uninitialized_locals_block_wildcards() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path().canonicalize()?;
        fs::write(
            root.join("bridge.ts"),
            r#"
            export * from "$app-wasm";
            namespace Helpers { export const generate_secret_id = 0; }
            export let noValue;
            export const { connect, nested: { source: alias = fallback }, ...rest } = socket;
            export const [first, , second = other, ...remaining] = values;
        "#,
        )?;
        let inputs = ModuleInputs::for_directory(&root)?;
        let consumer = root.join("consumer.ts");
        let source = inputs.source(&consumer);
        for exported in [
            "noValue",
            "connect",
            "alias",
            "rest",
            "first",
            "second",
            "remaining",
        ] {
            assert!(
                matches!(
                    SymbolQuery {
                        module: &"./bridge".into(),
                        exported_name: &exported.into(),
                        source_path: &source
                    }
                    .resolve(),
                    Err(ExportResolutionFailure::NoMatchingExport)
                ),
                "{exported} is local"
            );
        }
        for exported in [
            "nested",
            "source",
            "fallback",
            "other",
            "generate_secret_id",
        ] {
            assert_eq!(
                SymbolQuery {
                    module: &"./bridge".into(),
                    exported_name: &exported.into(),
                    source_path: &source
                }
                .resolve()?,
                JavaScriptName::from(exported),
                "{exported} is not a binding"
            );
        }
        inputs.finish()?;
        Ok(())
    }
}
