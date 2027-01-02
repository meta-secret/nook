use super::ExportResolutionFailure;
use super::bindings::ImportOrigin;
use super::exports::ExportForm;
use super::inputs::{ModuleSource, ParsedModule};
use super::local_resolution::ModuleResolutionFailure;
use super::traversal::{FactoryQuery, SymbolQuery};
use crate::javascript_references::{JavaScriptName, ReferenceName, TypeAnnotation};
use crate::javascript_scopes::{BindingQuery, BindingVisibility};
use crate::scan_error::SyntaxSearch;
use crate::wasm_factories::values::{FactoryResult, FactorySite};
use std::collections::HashSet;
use tree_sitter::Node;

#[derive(Clone, Copy)]
struct FactorySearch<'scan> {
    module: &'scan ParsedModule,
    source_path: &'scan ModuleSource<'scan>,
    target: FactoryTarget<'scan>,
    wasm_type_names: &'scan HashSet<JavaScriptName>,
}

#[derive(Clone, Copy)]
enum FactoryTarget<'scan> {
    Default,
    Named(&'scan JavaScriptName),
}

impl<'scan> From<&'scan JavaScriptName> for FactoryTarget<'scan> {
    fn from(name: &'scan JavaScriptName) -> Self {
        match name {
            name if name == &"default" => Self::Default,
            name => Self::Named(name),
        }
    }
}

enum FactoryCandidate {
    Definition,
    DefaultIdentifier(JavaScriptName),
    Unrelated,
    Incomplete,
}

pub(super) struct LocalFactory<'scan> {
    pub(super) module: &'scan ParsedModule,
    pub(super) source_path: &'scan ModuleSource<'scan>,
    pub(super) name: &'scan JavaScriptName,
}

impl FactoryQuery<'_> {
    pub(super) fn local(
        &self,
        definition: LocalFactory<'_>,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        let LocalFactory {
            module,
            source_path,
            name,
        } = definition;
        FactorySearch {
            module,
            source_path,
            target: name.into(),
            wasm_type_names: self.wasm_type_names,
        }
        .find(module.tree.root_node())
    }
}

impl FactorySearch<'_> {
    fn find(&self, node: Node<'_>) -> Result<JavaScriptName, ExportResolutionFailure> {
        let mut failure = ExportResolutionFailure::NoMatchingFactory;
        match self.candidate(node) {
            FactoryCandidate::DefaultIdentifier(local) => {
                return FactorySearch {
                    target: FactoryTarget::Named(&local),
                    ..*self
                }
                .find(self.module.tree.root_node());
            }
            FactoryCandidate::Definition => match self.return_type(node) {
                Ok(name) => return Ok(name),
                Err(error) => failure = failure.retain_cause(error),
            },
            FactoryCandidate::Unrelated | FactoryCandidate::Incomplete => {}
        }
        // Local exports select module bindings, never same-named functions
        // nested inside an unrelated function or class.
        match node.kind() {
            "program"
            | "export_statement"
            | "lexical_declaration"
            | "variable_declaration"
            | "variable_declarator" => {}
            _ => return Err(failure),
        }
        let mut cursor = node.walk();
        failure.first_match(
            node.named_children(&mut cursor)
                .map(|child| self.find(child)),
        )
    }

    fn candidate(&self, node: Node<'_>) -> FactoryCandidate {
        match node.kind() {
            "export_statement" if matches!(self.target, FactoryTarget::Default) => {
                let ExportForm::Default(value) = ExportForm::from(node) else {
                    return FactoryCandidate::Unrelated;
                };
                return self.default_identifier(value);
            }
            "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "arrow_function" => {}
            _ => return FactoryCandidate::Unrelated,
        }
        match self.target {
            FactoryTarget::Default => match node.parent() {
                Some(parent)
                    if parent.kind() == "export_statement"
                        && matches!(ExportForm::from(parent), ExportForm::Default(_)) =>
                {
                    FactoryCandidate::Definition
                }
                Some(_) | None => FactoryCandidate::Unrelated,
            },
            FactoryTarget::Named(target) => match self.callable_name(node) {
                ReferenceName::Static(name) if &name == target => FactoryCandidate::Definition,
                ReferenceName::Incomplete => FactoryCandidate::Incomplete,
                ReferenceName::Static(_) | ReferenceName::Dynamic | ReferenceName::Unsupported => {
                    FactoryCandidate::Unrelated
                }
            },
        }
    }

    fn default_identifier(&self, value: Node<'_>) -> FactoryCandidate {
        let "identifier" = value.kind() else {
            return FactoryCandidate::Unrelated;
        };
        match self.module.source.name(value) {
            ReferenceName::Static(name) => FactoryCandidate::DefaultIdentifier(name),
            ReferenceName::Incomplete => FactoryCandidate::Incomplete,
            ReferenceName::Dynamic | ReferenceName::Unsupported => FactoryCandidate::Unrelated,
        }
    }

    fn callable_name(&self, node: Node<'_>) -> ReferenceName {
        // A named expression binds its own name inside the function only.
        // Its containing declarator supplies the module binding.
        let binding = match node.kind() {
            "function_declaration" | "generator_function_declaration" => node,
            "function_expression" | "generator_function" | "arrow_function" => {
                match node.parent() {
                    Some(parent) if parent.kind() == "variable_declarator" => parent,
                    Some(_) | None => return ReferenceName::Unsupported,
                }
            }
            _ => return ReferenceName::Unsupported,
        };
        match binding.child_by_field_name("name") {
            Some(name) => self.module.source.name(name),
            None => ReferenceName::Incomplete,
        }
    }

    fn return_type(&self, node: Node<'_>) -> Result<JavaScriptName, ExportResolutionFailure> {
        if let Some(annotation) = node.child_by_field_name("return_type") {
            match self.annotation(annotation) {
                Ok(name) => return Ok(name),
                Err(ExportResolutionFailure::NoMatchingFactory) => {}
                Err(error) => return Err(error),
            }
        }
        let Some(body) = node.child_by_field_name("body") else {
            return Err(ExportResolutionFailure::NoMatchingFactory);
        };
        self.infer(FactorySite::Body(body))
    }

    fn annotation(&self, annotation: Node<'_>) -> Result<JavaScriptName, ExportResolutionFailure> {
        let local = match self.module.source.annotation(annotation) {
            TypeAnnotation::Plain(name) | TypeAnnotation::Promise(name) => name,
            TypeAnnotation::Other | TypeAnnotation::Incomplete => {
                return Err(ExportResolutionFailure::NoMatchingFactory);
            }
        };
        match self.module.imports.get(&local) {
            Some(origin) => self.imported_type(origin),
            None => self
                .wasm_type_names
                .get(&local)
                .cloned()
                .ok_or(ExportResolutionFailure::NoMatchingFactory),
        }
    }

    fn imported_type(
        &self,
        origin: &ImportOrigin,
    ) -> Result<JavaScriptName, ExportResolutionFailure> {
        let ImportOrigin::Named(member) = origin else {
            return Err(ExportResolutionFailure::NoMatchingFactory);
        };
        let Some(name) = self.wasm_type_names.get(&member.imported) else {
            return Err(ExportResolutionFailure::NoMatchingFactory);
        };
        let query = SymbolQuery {
            module: &member.module,
            exported_name: name,
            source_path: self.source_path,
        };
        match query.resolve() {
            Ok(class) => Ok(class),
            Err(
                ExportResolutionFailure::NoMatchingExport
                | ExportResolutionFailure::RepeatedExport
                | ExportResolutionFailure::Module(ModuleResolutionFailure::Resolve(_)),
            ) => Err(ExportResolutionFailure::NoMatchingFactory),
            Err(error) => Err(error),
        }
    }

    fn infer(&self, site: FactorySite<'_>) -> Result<JavaScriptName, ExportResolutionFailure> {
        let miss = ExportResolutionFailure::NoMatchingFactory;
        match FactoryResult::from(site) {
            FactoryResult::Constructor(node) => self.constructor(node),
            FactoryResult::NoConstructor | FactoryResult::Incomplete => Err(miss),
            FactoryResult::Choice(arms) => miss.first_match(
                arms.into_iter()
                    .map(|arm| self.infer(FactorySite::Expression(arm))),
            ),
            FactoryResult::Statements(node) => {
                let mut cursor = node.walk();
                miss.first_match(
                    node.named_children(&mut cursor)
                        .map(|child| self.infer(FactorySite::Statement(child))),
                )
            }
        }
    }

    fn constructor(&self, node: Node<'_>) -> Result<JavaScriptName, ExportResolutionFailure> {
        let Some(constructor) = node.child_by_field_name("constructor") else {
            return Err(ExportResolutionFailure::NoMatchingFactory);
        };
        let ReferenceName::Static(name) = self.module.source.name(constructor) else {
            return Err(ExportResolutionFailure::NoMatchingFactory);
        };
        let Some(origin) = self.module.imports.get(&name) else {
            return Err(ExportResolutionFailure::NoMatchingFactory);
        };
        let query = BindingQuery {
            name: &name,
            source: &self.module.source,
        };
        match query.root_visibility(constructor) {
            BindingVisibility::Visible => self.imported_type(origin),
            BindingVisibility::Shadowed | BindingVisibility::OutsideScope => {
                Err(ExportResolutionFailure::NoMatchingFactory)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ExportResolutionFailure, HashSet, JavaScriptName};
    use crate::wasm_module_sources::SymbolQuery;
    use crate::wasm_module_sources::inputs::{ModuleInputs, ModuleReadFailure};
    use std::fs;

    #[test]
    fn imported_factory_uses_its_exported_binding_and_follows_local_aliases() -> anyhow::Result<()>
    {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path().canonicalize()?;
        fs::write(
            root.join("factories.ts"),
            r#"
            import { NookVaultManager as Vault } from "$app-wasm";
            function get() { return new Vault(); }
            export { get } from "socket-lib";
            function build() { return new Vault(); }
            function local(Vault) { return new Vault(); }
            export { build as make, build as default, local as shadowed };
        "#,
        )?;
        fs::write(
            root.join("relay.ts"),
            "import factory from './factories'; export default factory;",
        )?;
        let inputs = ModuleInputs::for_directory(&root)?;
        let consumer = root.join("consumer.ts");
        let source = inputs.source(&consumer);
        let classes = HashSet::from([JavaScriptName::from("NookVaultManager")]);
        assert!(matches!(
            (SymbolQuery {
                module: &"./factories".into(),
                exported_name: &"get".into(),
                source_path: &source
            })
            .factory_return_type(&classes),
            Err(ExportResolutionFailure::Module(_))
        ));
        assert!(matches!(
            (SymbolQuery {
                module: &"./factories".into(),
                exported_name: &"shadowed".into(),
                source_path: &source
            })
            .factory_return_type(&classes),
            Err(ExportResolutionFailure::NoMatchingExport)
        ));
        for name in ["make", "default"] {
            assert_eq!(
                (SymbolQuery {
                    module: &"./factories".into(),
                    exported_name: &name.into(),
                    source_path: &source
                })
                .factory_return_type(&classes)?,
                JavaScriptName::from("NookVaultManager")
            );
        }
        assert_eq!(
            (SymbolQuery {
                module: &"./relay".into(),
                exported_name: &"default".into(),
                source_path: &source
            })
            .factory_return_type(&classes)?,
            JavaScriptName::from("NookVaultManager")
        );
        inputs.finish()?;
        Ok(())
    }

    #[test]
    fn expression_names_are_private_to_their_functions() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path().canonicalize()?;
        fs::write(
            root.join("factories.ts"),
            r#"
            import { NookVaultManager as Vault } from "$app-wasm";
            const helper = function get() { return new Vault(); };
            const generator = function* load() { return new Vault(); };
            export function get() { return socket; }
            export function* load() { return socket; }
            export const build = function internal() { return new Vault(); };
            export const iterate = function* privateName() { return new Vault(); };
        "#,
        )?;
        let inputs = ModuleInputs::for_directory(&root)?;
        let consumer = root.join("consumer.ts");
        let source = inputs.source(&consumer);
        let classes = HashSet::from([JavaScriptName::from("NookVaultManager")]);
        for name in ["get", "load"] {
            assert!(matches!(
                (SymbolQuery {
                    module: &"./factories".into(),
                    exported_name: &name.into(),
                    source_path: &source
                })
                .factory_return_type(&classes),
                Err(ExportResolutionFailure::NoMatchingExport)
            ));
        }
        for name in ["build", "iterate"] {
            assert_eq!(
                (SymbolQuery {
                    module: &"./factories".into(),
                    exported_name: &name.into(),
                    source_path: &source
                })
                .factory_return_type(&classes)?,
                JavaScriptName::from("NookVaultManager")
            );
        }
        inputs.finish()?;
        Ok(())
    }

    #[test]
    fn external_annotation_miss_allows_inference_but_an_unreadable_module_fails()
    -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path().canonicalize()?;
        fs::write(
            root.join("factories.ts"),
            r#"
            import type { NookVaultManager } from "third-party";
            import { NookVaultManager as Vault } from "$app-wasm";
            import type { NookVaultManager as Broken } from "./broken";
            export function external(): NookVaultManager { return new Vault(); }
            export function broken(): Broken { return new Vault(); }
        "#,
        )?;
        fs::write(root.join("broken.ts"), [0xff])?;
        let inputs = ModuleInputs::for_directory(&root)?;
        let consumer = root.join("consumer.ts");
        let source = inputs.source(&consumer);
        let classes = HashSet::from([JavaScriptName::from("NookVaultManager")]);
        assert_eq!(
            (SymbolQuery {
                module: &"./factories".into(),
                exported_name: &"external".into(),
                source_path: &source
            })
            .factory_return_type(&classes)?,
            JavaScriptName::from("NookVaultManager")
        );
        assert!(matches!(
            (SymbolQuery {
                module: &"./factories".into(),
                exported_name: &"broken".into(),
                source_path: &source
            })
            .factory_return_type(&classes),
            Err(ExportResolutionFailure::Read(_))
        ));
        assert!(
            matches!(inputs.finish(), Err(error) if matches!(error.as_ref(), ModuleReadFailure::SourceRead { .. }))
        );
        Ok(())
    }

    #[test]
    fn imported_factories_require_a_returned_constructor_not_a_nested_one() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path().canonicalize()?;
        fs::write(
            root.join("factories.ts"),
            r#"import { NookVaultManager as Vault } from "$app-wasm";
               export function object() { return { create() { return new Vault(); } }; }
               export function wrapped() { return new Other(new Vault()); }
               export function direct(flag) {
                   if (flag) return new Other(new Vault());
                   return new Vault();
               }"#,
        )?;
        let inputs = ModuleInputs::for_directory(&root)?;
        let consumer = root.join("consumer.ts");
        let source = inputs.source(&consumer);
        let classes = HashSet::from([JavaScriptName::from("NookVaultManager")]);
        for name in ["object", "wrapped"] {
            assert!(
                matches!(
                    (SymbolQuery {
                        module: &"./factories".into(),
                        exported_name: &name.into(),
                        source_path: &source
                    })
                    .factory_return_type(&classes),
                    Err(ExportResolutionFailure::NoMatchingExport)
                ),
                "{name} does not return a Vault"
            );
        }
        assert_eq!(
            (SymbolQuery {
                module: &"./factories".into(),
                exported_name: &"direct".into(),
                source_path: &source
            })
            .factory_return_type(&classes)?,
            JavaScriptName::from("NookVaultManager")
        );
        inputs.finish()?;
        Ok(())
    }
}
