use super::classes::RootClass;
use super::factory_members::{FactoryOwner, RuntimeReceiver};
use super::imports::ExportedSymbol;
use super::{
    AliasResolutionFailure, BindingAliasObservation, DynamicScopeInventory, DynamicWasmAliases,
    HashMap, ScopedBinding, WasmModuleSources,
};
use crate::javascript_references::{
    CheckedSource, JavaScriptName, ModuleLoad, ModuleSpecifier, ReferenceName,
};
use crate::javascript_scopes::{
    Assignment, BindingProvenance, Invocation, ScopeAdmissionFailure, VisibleBinding,
};
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_module_sources::inputs::ModuleSource;
use tree_sitter::Node;

pub(super) enum DefaultCallable {
    Bound(ScopedBinding),
    OtherCall,
    Dynamic,
    ShadowedRequire,
    UnknownExport,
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
        if let ExportedSymbol::Missing =
            ExportedSymbol::from(WasmModuleSources::is_wasm_callable_export(
                &module,
                &"default".into(),
                self.source_path,
            ))
        {
            return DefaultCallable::UnknownExport;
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

struct DeclaredBinding<'tree> {
    node: Node<'tree>,
    source: &'tree CheckedSource,
    invocation: Invocation,
}

struct DeclarationSearch<'tree> {
    assignment: Assignment<'tree>,
    name: JavaScriptName,
}

enum DeclarationMatch<'tree> {
    Visible(DeclaredBinding<'tree>),
    OutsideScope,
    Uninvoked,
    Unrelated,
}

impl<'tree> TryFrom<Assignment<'tree>> for DeclaredBinding<'tree> {
    type Error = ScopeAdmissionFailure;

    fn try_from(assignment: Assignment<'tree>) -> Result<Self, Self::Error> {
        let Assignment { reference, source } = assignment;
        let local = Self {
            node: reference,
            source,
            invocation: Invocation::Immediate,
        };
        match reference.kind() {
            "member_expression" | "subscript_expression" => return Ok(local),
            "identifier" => {}
            _ => return Err(ScopeAdmissionFailure::UnsupportedBinding),
        }
        match reference.parent() {
            Some(parent)
                if parent.kind() == "variable_declarator"
                    && parent.child_by_field_name("name") == Some(reference) =>
            {
                return Ok(local);
            }
            Some(_) => {}
            None => return Err(ScopeAdmissionFailure::MissingDeclaration),
        }
        let ReferenceName::Static(name) = source.name(reference) else {
            return Err(ScopeAdmissionFailure::UnsupportedBinding);
        };
        let mut root = reference;
        while let Some(parent) = root.parent() {
            root = parent;
        }
        match (DeclarationSearch { assignment, name }).find(root)? {
            DeclarationMatch::Visible(declared) => Ok(declared),
            // Without a visible outer declaration the assignment's effects
            // remain in its own scope, including an uninvoked function body.
            DeclarationMatch::OutsideScope
            | DeclarationMatch::Uninvoked
            | DeclarationMatch::Unrelated => Ok(local),
        }
    }
}

impl<'tree> DeclarationSearch<'tree> {
    fn find(&self, node: Node<'tree>) -> Result<DeclarationMatch<'tree>, ScopeAdmissionFailure> {
        let candidate = self.candidate(node)?;
        if let DeclarationMatch::Visible(_) = candidate {
            return Ok(candidate);
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if let found @ DeclarationMatch::Visible(_) = self.find(child)? {
                return Ok(found);
            }
        }
        Ok(candidate)
    }

    fn candidate(
        &self,
        node: Node<'tree>,
    ) -> Result<DeclarationMatch<'tree>, ScopeAdmissionFailure> {
        let "variable_declarator" = node.kind() else {
            return Ok(DeclarationMatch::Unrelated);
        };
        let Some(binding) = node.child_by_field_name("name") else {
            return Ok(DeclarationMatch::Unrelated);
        };
        let Assignment { reference, source } = self.assignment;
        match source.name(binding) {
            ReferenceName::Static(found) if found == self.name => {}
            ReferenceName::Static(_)
            | ReferenceName::Dynamic
            | ReferenceName::Incomplete
            | ReferenceName::Unsupported => return Ok(DeclarationMatch::Unrelated),
        }
        let scoped = ScopedBinding::from_declaration(binding, source, BindingProvenance::Callable)?;
        let invocation = scoped.deferred_invocation(self.assignment);
        if let Invocation::NotObserved = invocation {
            return Ok(DeclarationMatch::Uninvoked);
        }
        match ScopedBinding::visible_scoped_binding(reference, &self.name, source, &[scoped]) {
            VisibleBinding::Visible(_) => Ok(DeclarationMatch::Visible(DeclaredBinding {
                node: binding,
                source,
                invocation,
            })),
            VisibleBinding::OutsideScope => Ok(DeclarationMatch::OutsideScope),
        }
    }
}

impl DeclaredBinding<'_> {
    fn register(
        &self,
        provenance: BindingProvenance,
    ) -> Result<ScopedBinding, AliasResolutionFailure> {
        let mut scoped = ScopedBinding::from_declaration(self.node, self.source, provenance)?;
        if let Invocation::CompletesAt(end) = self.invocation {
            scoped.declaration_end = end;
        }
        Ok(scoped)
    }
}

impl DynamicScopeInventory {
    #[must_use]
    pub(super) fn collect_bindings(mut self, request: BindingAliasObservation<'_>) -> Self {
        let source = request.source;
        let declaration = match DeclaredBinding::try_from(Assignment {
            reference: request.binding,
            source,
        }) {
            Ok(declaration) => declaration,
            Err(
                ScopeAdmissionFailure::UnsupportedBinding
                | ScopeAdmissionFailure::MissingFunctionBody
                | ScopeAdmissionFailure::NoEnclosingScope
                | ScopeAdmissionFailure::MissingDeclaration,
            ) => return self,
        };
        if let "identifier" = declaration.node.kind() {
            let namespace = DynamicWasmAliases::wasm_module_specifier(
                request.value,
                source,
                request.source_path,
                request.wasm_namespace_bindings,
                &self.namespaces,
            )
            .map(BindingProvenance::Module);
            self = self.record_binding(namespace.and_then(|role| declaration.register(role)));
        }
        let instance = request
            .instance(InstanceScope::from(&self))
            .map(BindingProvenance::Class);
        self.record_binding(instance.and_then(|role| declaration.register(role)))
    }

    #[must_use]
    fn record_binding(mut self, binding: Result<ScopedBinding, AliasResolutionFailure>) -> Self {
        match binding {
            Ok(scoped) => match scoped.provenance {
                BindingProvenance::Module(_) => self.namespaces.push(scoped),
                BindingProvenance::Class(_) => self.instances.push(scoped),
                BindingProvenance::Callable => self.callable.callables.push(scoped),
            },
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
                DynamicWasmAliases::constructor_wasm_class(
                    constructor,
                    self.source,
                    self.wasm_class_bindings,
                    self.wasm_namespace_bindings,
                    scope.namespaces,
                    self.wasm_type_names,
                )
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
            FactoryOwner::OutsideScope => match self.wasm_instance_bindings.get(&name) {
                Some(class)
                    if ScopedBinding::root_binding_is_visible(self.value, &name, self.source) =>
                {
                    Ok(class.clone())
                }
                Some(_) | None => Err(AliasResolutionFailure::UnknownInstance),
            },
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
            match DynamicWasmAliases::wasm_module_specifier(
                object,
                self.source,
                self.source_path,
                self.wasm_namespace_bindings,
                scope.namespaces,
            ) {
                Ok(module)
                    if WasmModuleSources::is_wasm_callable_export(
                        &module,
                        &name,
                        self.source_path,
                    ) =>
                {
                    return Ok(class.clone());
                }
                Ok(_)
                | Err(
                    AliasResolutionFailure::NotModuleLoad
                    | AliasResolutionFailure::UnresolvedBinding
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
        match FactoryOwner::from(ScopedBinding::visible_scoped_binding(
            function,
            &name,
            self.source,
            self.scoped_wasm_factories,
        )) {
            FactoryOwner::Class(class) => Ok(class),
            FactoryOwner::DifferentBinding => Err(AliasResolutionFailure::WrongBindingProvenance),
            FactoryOwner::OutsideScope => match self.wasm_instance_factories.get(&name) {
                Some(class)
                    if ScopedBinding::root_binding_is_visible(function, &name, self.source) =>
                {
                    Ok(class.clone())
                }
                Some(_) | None => Err(AliasResolutionFailure::UnknownInstance),
            },
        }
    }
}

impl DynamicWasmAliases<'_> {
    pub(crate) fn wasm_module_specifier(
        value: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        wasm_namespace_bindings: &HashMap<JavaScriptName, ModuleSpecifier>,
        scoped_wasm_namespaces: &[ScopedBinding],
    ) -> Result<ModuleSpecifier, AliasResolutionFailure> {
        match source.module_load(value) {
            ModuleLoad::StaticImport(module) | ModuleLoad::StaticRequire(module) => {
                return (WasmModuleSources {
                    module: &module,
                    source_path,
                })
                .is_wasm_callable_source()
                .then_some(module)
                .ok_or(AliasResolutionFailure::UnresolvedBinding);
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
        if let Some(module) = wasm_namespace_bindings.get(&name)
            && ScopedBinding::root_binding_is_visible(value, &name, source)
        {
            return Ok(module.clone());
        }
        Self::scoped_wasm_module_visible(value, &name, source, scoped_wasm_namespaces)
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
    use super::{Assignment, DeclaredBinding};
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
        let resolved = DeclaredBinding::try_from(Assignment {
            reference: binding,
            source: &checked,
        })
        .context("the declaration must resolve")?;
        assert_eq!(
            resolved.node.id(),
            binding.id(),
            "a declaration-site identifier must resolve directly instead of scanning the file"
        );
        Ok(())
    }
}
