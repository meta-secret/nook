use super::classes::{ClassScope, NamedReference, RootClass};
use super::factory_members::{FactoryOwner, RuntimeReceiver};
use super::{
    AliasResolutionFailure, BindingAliasObservation, DynamicScopeInventory, DynamicWasmAliases,
    HashMap, ScopedBinding,
};
use crate::javascript_references::{
    CheckedSource, JavaScriptName, ModuleLoad, ModuleSpecifier, ReferenceName,
};
use crate::javascript_scopes::{
    Assignment, BindingProvenance, BindingQuery, BindingVisibility, Invocation,
    ScopeAdmissionFailure, VisibleBinding,
};
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_module_sources::inputs::ModuleSource;
use crate::wasm_module_sources::{
    ExportResolutionFailure, ModuleResolutionFailure, SymbolQuery, WasmModuleSources,
};
use tree_sitter::Node;

pub(super) enum DefaultCallable {
    Bound(ScopedBinding),
    OtherCall,
    Dynamic,
    ShadowedRequire,
    UnresolvedExport(ExportResolutionFailure),
    Incomplete,
    OtherPattern,
}

impl BindingAliasObservation<'_> {
    pub(super) fn default_callable(&self) -> DefaultCallable {
        let "identifier" = self.binding.kind() else {
            return DefaultCallable::OtherPattern;
        };
        let module = match self.source.module_load(self.value) {
            ModuleLoad::StaticImport(module) | ModuleLoad::StaticRequire(module) => module,
            ModuleLoad::Dynamic => return DefaultCallable::Dynamic,
            ModuleLoad::ShadowedRequire => return DefaultCallable::ShadowedRequire,
            ModuleLoad::Incomplete => return DefaultCallable::Incomplete,
            ModuleLoad::OtherCall => return DefaultCallable::OtherCall,
        };
        let query = SymbolQuery {
            module: &module,
            exported_name: &"default".into(),
            source_path: self.source_path,
        };
        if let Err(reason) = query.resolve() {
            return DefaultCallable::UnresolvedExport(reason);
        }
        match ScopedBinding::from_declaration(
            self.binding,
            self.source,
            BindingProvenance::Callable,
        ) {
            Ok(scoped) => DefaultCallable::Bound(scoped),
            Err(ScopeAdmissionFailure::UnsupportedBinding) => DefaultCallable::OtherPattern,
            Err(
                ScopeAdmissionFailure::MissingFunctionBody
                | ScopeAdmissionFailure::NoEnclosingScope
                | ScopeAdmissionFailure::MissingDeclaration,
            ) => DefaultCallable::Incomplete,
        }
    }
}

pub(super) struct ValueAssignment<'tree> {
    pub(super) target: Assignment<'tree>,
    pub(super) provenance: BindingProvenance,
}

struct DeclarationSearch<'tree> {
    assignment: ValueAssignment<'tree>,
    name: JavaScriptName,
    assignment_end: usize,
}

enum DeclarationMatch {
    Visible(ScopedBinding),
    OutsideScope,
    Uninvoked,
    Unrelated,
}

impl TryFrom<ValueAssignment<'_>> for ScopedBinding {
    type Error = ScopeAdmissionFailure;

    fn try_from(assignment: ValueAssignment<'_>) -> Result<Self, Self::Error> {
        let Assignment { reference, source } = assignment.target;
        let parent = reference
            .parent()
            .ok_or(ScopeAdmissionFailure::MissingDeclaration)?;
        match (reference.kind(), parent.kind()) {
            ("identifier", "assignment_expression" | "augmented_assignment_expression")
                if parent.child_by_field_name("left") == Some(reference) => {}
            ("identifier" | "member_expression" | "subscript_expression", _) => {
                return Self::from_declaration(reference, source, assignment.provenance);
            }
            _ => return Err(ScopeAdmissionFailure::UnsupportedBinding),
        }
        let ReferenceName::Static(name) = source.name(reference) else {
            return Err(ScopeAdmissionFailure::UnsupportedBinding);
        };
        let mut root = parent;
        while let Some(parent) = root.parent() {
            root = parent;
        }
        let search = DeclarationSearch {
            assignment,
            name,
            assignment_end: parent.end_byte(),
        };
        match search.find(root)? {
            DeclarationMatch::Visible(scoped) => Ok(scoped),
            // No visible outer effect. A local use after the assignment can
            // still refer to the value, even inside an uncalled function.
            DeclarationMatch::OutsideScope
            | DeclarationMatch::Uninvoked
            | DeclarationMatch::Unrelated => {
                Self::from_declaration(reference, source, search.assignment.provenance)
            }
        }
    }
}

impl DeclarationSearch<'_> {
    fn find(&self, node: Node<'_>) -> Result<DeclarationMatch, ScopeAdmissionFailure> {
        let mut best = self.candidate(node)?;
        if let DeclarationMatch::Visible(_) = best {
            return Ok(best);
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            match self.find(child)? {
                found @ DeclarationMatch::Visible(_) => return Ok(found),
                DeclarationMatch::Uninvoked => best = DeclarationMatch::Uninvoked,
                DeclarationMatch::OutsideScope if matches!(best, DeclarationMatch::Unrelated) => {
                    best = DeclarationMatch::OutsideScope;
                }
                DeclarationMatch::OutsideScope | DeclarationMatch::Unrelated => {}
            }
        }
        Ok(best)
    }

    fn candidate(&self, node: Node<'_>) -> Result<DeclarationMatch, ScopeAdmissionFailure> {
        let "variable_declarator" = node.kind() else {
            return Ok(DeclarationMatch::Unrelated);
        };
        let Some(binding) = node.child_by_field_name("name") else {
            return Ok(DeclarationMatch::Unrelated);
        };
        let Assignment { reference, source } = self.assignment.target;
        match source.name(binding) {
            ReferenceName::Static(found) if found == self.name => {}
            ReferenceName::Static(_)
            | ReferenceName::Dynamic
            | ReferenceName::Incomplete
            | ReferenceName::Unsupported => return Ok(DeclarationMatch::Unrelated),
        }
        let mut scoped =
            ScopedBinding::from_declaration(binding, source, self.assignment.provenance.clone())?;
        if let VisibleBinding::OutsideScope = ScopedBinding::visible_scoped_binding(
            reference,
            &self.name,
            source,
            std::slice::from_ref(&scoped),
        ) {
            return Ok(DeclarationMatch::OutsideScope);
        }
        scoped.declaration_end = match scoped.deferred_invocation(self.assignment.target) {
            Invocation::NotObserved => return Ok(DeclarationMatch::Uninvoked),
            Invocation::CompletesAt(end) => end,
            Invocation::Immediate => self.assignment_end,
        };
        Ok(DeclarationMatch::Visible(scoped))
    }
}

impl DynamicScopeInventory {
    #[must_use]
    pub(super) fn collect_bindings(mut self, request: BindingAliasObservation<'_>) -> Self {
        let target = Assignment {
            reference: request.binding,
            source: request.source,
        };
        let resolve = |provenance| {
            ScopedBinding::try_from(ValueAssignment { target, provenance })
                .map_err(AliasResolutionFailure::from)
        };
        if let "identifier" = request.binding.kind() {
            let namespace = (NamespaceScope {
                source: request.source,
                source_path: request.source_path,
                imported: request.wasm_namespace_bindings,
                scoped: &self.namespaces,
            })
            .resolve(request.value)
            .map(BindingProvenance::Module);
            self = self.record_binding(namespace.and_then(resolve));
        }
        let instance = request
            .instance(InstanceScope::from(&self))
            .map(BindingProvenance::Class);
        self.record_binding(instance.and_then(resolve))
    }

    #[must_use]
    fn record_binding(mut self, binding: Result<ScopedBinding, AliasResolutionFailure>) -> Self {
        match binding {
            Ok(scoped) => match scoped.provenance {
                BindingProvenance::Module(_) => self.namespaces.push(scoped),
                BindingProvenance::Class(_) => self.instances.push(scoped),
                BindingProvenance::Callable => self.callable.callables.push(scoped),
            },
            // Failed reads and resolver faults already belong to ModuleInputs::finish.
            Err(AliasResolutionFailure::Export(_)) => return self,
            // The admission traversal already rejected malformed static text.
            // A shape, visibility, or recovered-scope miss contributes no binding.
            Err(
                AliasResolutionFailure::UnresolvedBinding
                | AliasResolutionFailure::UnsupportedBinding
                | AliasResolutionFailure::UnknownInstance
                | AliasResolutionFailure::UnsupportedConstructor
                | AliasResolutionFailure::MissingMember
                | AliasResolutionFailure::UnknownClass
                | AliasResolutionFailure::MissingModuleArgument
                | AliasResolutionFailure::NotModuleLoad
                | AliasResolutionFailure::WrongBindingProvenance
                | AliasResolutionFailure::Scope(_),
            ) => {}
        }
        self
    }
}
impl<'a> From<&'a DynamicScopeInventory> for InstanceScope<'a> {
    fn from(scope: &'a DynamicScopeInventory) -> Self {
        Self {
            namespaces: &scope.namespaces,
            instances: &scope.instances,
        }
    }
}

#[derive(Clone, Copy)]
struct InstanceScope<'a> {
    namespaces: &'a [ScopedBinding],
    instances: &'a [ScopedBinding],
}

impl BindingAliasObservation<'_> {
    fn instance(self, scope: InstanceScope<'_>) -> Result<JavaScriptName, AliasResolutionFailure> {
        let value = self.value.runtime_expression();
        match value.kind() {
            "identifier" => self.instance_copy(scope),
            "new_expression" => {
                let constructor = value
                    .child_by_field_name("constructor")
                    .ok_or(AliasResolutionFailure::UnsupportedConstructor)?;
                ClassScope {
                    source: self.source,
                    source_path: self.source_path,
                    classes: self.wasm_class_bindings,
                    namespaces: self.wasm_namespace_bindings,
                    scoped_namespaces: scope.namespaces,
                    types: self.wasm_type_names,
                }
                .constructor_wasm_class(constructor)
            }
            "call_expression" => self.factory_instance(scope),
            "await_expression" => {
                let mut cursor = value.walk();
                let Some(value) = value
                    .named_children(&mut cursor)
                    .find(|child| !child.is_extra())
                else {
                    return Err(AliasResolutionFailure::UnknownInstance);
                };
                Self {
                    value: value.runtime_expression(),
                    ..self
                }
                .instance(scope)
            }
            _ => Err(AliasResolutionFailure::UnknownInstance),
        }
    }

    fn instance_copy(
        self,
        scope: InstanceScope<'_>,
    ) -> Result<JavaScriptName, AliasResolutionFailure> {
        let ReferenceName::Static(name) = self.source.name(self.value) else {
            return Err(AliasResolutionFailure::UnknownInstance);
        };
        let scoped =
            ScopedBinding::visible_scoped_binding(self.value, &name, self.source, scope.instances);
        match FactoryOwner::from(scoped) {
            FactoryOwner::Class(class) => Ok(class),
            FactoryOwner::DifferentBinding => Err(AliasResolutionFailure::WrongBindingProvenance),
            FactoryOwner::OutsideScope => {
                let query = BindingQuery {
                    name: &name,
                    source: self.source,
                };
                if let Some(class) = self.wasm_instance_bindings.get(&name)
                    && let BindingVisibility::Visible = query.root_visibility(self.value)
                {
                    return Ok(class.clone());
                }
                Err(AliasResolutionFailure::UnknownInstance)
            }
        }
    }

    fn factory_instance(
        self,
        scope: InstanceScope<'_>,
    ) -> Result<JavaScriptName, AliasResolutionFailure> {
        let function = self
            .value
            .child_by_field_name("function")
            .ok_or(AliasResolutionFailure::MissingMember)?;
        let name = match self.source.callable_name(function) {
            ReferenceName::Static(name) => name,
            ReferenceName::Dynamic | ReferenceName::Unsupported => {
                return Err(AliasResolutionFailure::UnknownInstance);
            }
            ReferenceName::Incomplete => return Err(AliasResolutionFailure::MissingMember),
        };
        if let Some(object) = function.child_by_field_name("object")
            && let Some(class) = self.wasm_types.free_returns.get(&name)
        {
            let result = (NamespaceScope {
                source: self.source,
                source_path: self.source_path,
                imported: self.wasm_namespace_bindings,
                scoped: scope.namespaces,
            })
            .resolve(object)
            .and_then(|module| {
                let query = SymbolQuery {
                    module: &module,
                    exported_name: &name,
                    source_path: self.source_path,
                };
                query.resolve().map_err(AliasResolutionFailure::from)
            });
            match result {
                Ok(_) => return Ok(class.clone()),
                // A missing free export leaves the resolved JavaScript factory eligible.
                Err(
                    AliasResolutionFailure::NotModuleLoad
                    | AliasResolutionFailure::UnresolvedBinding
                    | AliasResolutionFailure::Export(
                        ExportResolutionFailure::NoMatchingExport
                        | ExportResolutionFailure::NoMatchingFactory
                        | ExportResolutionFailure::Module(
                            ModuleResolutionFailure::Resolve(_)
                            | ModuleResolutionFailure::OutsideRepository,
                        )
                        | ExportResolutionFailure::RepeatedExport,
                    )
                    | AliasResolutionFailure::WrongBindingProvenance,
                ) => {}
                Err(reason) => return Err(reason),
            }
        }
        if let RootClass::Visible(class) = self.root_factory(function) {
            return Ok(class);
        }
        match &name {
            method if method == &"requireManager" => {
                match self.scoped_wasm_runtime_receivers.receiver(Assignment {
                    reference: function,
                    source: self.source,
                }) {
                    RuntimeReceiver::Window
                    | RuntimeReceiver::GlobalThis
                    | RuntimeReceiver::Scoped => return Ok("NookVaultManager".into()),
                    RuntimeReceiver::Dynamic
                    | RuntimeReceiver::Incomplete
                    | RuntimeReceiver::Unrecognized => {}
                }
            }
            _ => {}
        }
        match self.scoped_factory(NamedReference {
            node: function,
            name,
        }) {
            FactoryOwner::Class(class) => Ok(class),
            FactoryOwner::DifferentBinding => Err(AliasResolutionFailure::WrongBindingProvenance),
            FactoryOwner::OutsideScope => Err(AliasResolutionFailure::UnknownInstance),
        }
    }
}

pub(crate) struct NamespaceScope<'scan> {
    pub(crate) source: &'scan CheckedSource,
    pub(crate) source_path: &'scan ModuleSource<'scan>,
    pub(crate) imported: &'scan HashMap<JavaScriptName, ModuleSpecifier>,
    pub(crate) scoped: &'scan [ScopedBinding],
}

impl NamespaceScope<'_> {
    pub(crate) fn resolve(
        self,
        value: Node<'_>,
    ) -> Result<ModuleSpecifier, AliasResolutionFailure> {
        let Self {
            source,
            source_path,
            imported,
            scoped,
        } = self;
        match source.module_load(value) {
            ModuleLoad::StaticImport(module) | ModuleLoad::StaticRequire(module) => {
                return (WasmModuleSources {
                    module: &module,
                    source_path,
                })
                .resolve()
                .map_err(AliasResolutionFailure::from);
            }
            ModuleLoad::Incomplete => return Err(AliasResolutionFailure::MissingModuleArgument),
            ModuleLoad::Dynamic | ModuleLoad::ShadowedRequire => {
                return Err(AliasResolutionFailure::NotModuleLoad);
            }
            ModuleLoad::OtherCall => {}
        }
        let ReferenceName::Static(name) = source.name(value) else {
            return Err(AliasResolutionFailure::NotModuleLoad);
        };
        let query = BindingQuery {
            name: &name,
            source,
        };
        if let Some(module) = imported.get(&name)
            && let BindingVisibility::Visible = query.root_visibility(value)
        {
            return Ok(module.clone());
        }
        DynamicWasmAliases::scoped_wasm_module_visible(value, &name, source, scoped)
    }
}

impl DynamicWasmAliases<'_> {
    pub(crate) fn scoped_wasm_type_visible(
        reference: tree_sitter::Node<'_>,
        name: &JavaScriptName,
        source: &CheckedSource,
        bindings: &[ScopedBinding],
    ) -> Result<JavaScriptName, AliasResolutionFailure> {
        match FactoryOwner::from(ScopedBinding::visible_scoped_binding(
            reference, name, source, bindings,
        )) {
            FactoryOwner::Class(class) => Ok(class),
            FactoryOwner::DifferentBinding => Err(AliasResolutionFailure::WrongBindingProvenance),
            FactoryOwner::OutsideScope => Err(AliasResolutionFailure::UnresolvedBinding),
        }
    }
}

impl DynamicWasmAliases<'_> {
    pub(crate) fn scoped_wasm_module_visible(
        reference: tree_sitter::Node<'_>,
        name: &JavaScriptName,
        source: &CheckedSource,
        bindings: &[ScopedBinding],
    ) -> Result<ModuleSpecifier, AliasResolutionFailure> {
        match ScopedBinding::visible_scoped_binding(reference, name, source, bindings) {
            VisibleBinding::Visible(binding) => match &binding.provenance {
                BindingProvenance::Module(module) => Ok(module.clone()),
                BindingProvenance::Callable | BindingProvenance::Class(_) => {
                    Err(AliasResolutionFailure::WrongBindingProvenance)
                }
            },
            VisibleBinding::OutsideScope => Err(AliasResolutionFailure::UnresolvedBinding),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Assignment, BindingProvenance, ScopedBinding, ValueAssignment};
    use crate::javascript_literals::JavaScriptLiteral;
    use crate::javascript_references::CheckedSource;
    use anyhow::Context;

    #[test]
    fn a_declared_binding_resolves_without_searching_an_unrelated_outer_declaration()
    -> anyhow::Result<()> {
        let source = "let manager; { const manager = candidate; }";
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .context("TypeScript grammar must load")?;
        let tree = parser.parse(source, None).context("fixture must parse")?;
        let root = tree.root_node();
        let binding = root
            .named_child(1)
            .context("inner block")?
            .named_child(0)
            .context("lexical declaration")?
            .named_child(0)
            .context("variable declarator")?
            .child_by_field_name("name")
            .context("declared binding")?;

        let checked = CheckedSource::try_from(JavaScriptLiteral { node: root, source })?;
        let resolved = ScopedBinding::try_from(ValueAssignment {
            target: Assignment {
                reference: binding,
                source: &checked,
            },
            provenance: BindingProvenance::Class("Manager".into()),
        })
        .context("the declaration must resolve")?;
        let block = root.named_child(1).context("inner block")?;
        assert_eq!(resolved.scope_start, block.start_byte());
        assert_eq!(resolved.scope_end, block.end_byte());
        assert_eq!(
            resolved.declaration_end,
            block
                .named_child(0)
                .context("local declaration")?
                .end_byte()
        );
        Ok(())
    }
}
