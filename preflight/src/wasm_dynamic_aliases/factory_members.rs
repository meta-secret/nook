use super::{BindingAliasObservation, CallableAliasInventory};
use crate::javascript_references::{JavaScriptName, ReferenceName};
use crate::javascript_scopes::{
    Assignment, BindingProvenance, ScopeAdmissionFailure, ScopedBinding, VisibleBinding,
};
use crate::typescript_runtime::TypeScriptRuntimeNode;
use tree_sitter::Node;

#[derive(Default)]
pub(super) struct RuntimeReceivers {
    bindings: Vec<ScopedBinding>,
}

pub(super) enum RuntimeReceiver {
    Window,
    GlobalThis,
    Scoped,
    Unrecognized,
    Dynamic,
    Incomplete,
}

impl From<Assignment<'_>> for RuntimeReceiver {
    fn from(site: Assignment<'_>) -> Self {
        let value = site.reference.runtime_expression();
        match site.source.member_name(value) {
            ReferenceName::Static(property) if property == "__nookVault" => {}
            ReferenceName::Static(_) | ReferenceName::Unsupported => return Self::Unrecognized,
            ReferenceName::Dynamic => return Self::Dynamic,
            ReferenceName::Incomplete => return Self::Incomplete,
        }
        let Some(owner) = value.child_by_field_name("object") else {
            return Self::Incomplete;
        };
        match site.source.name(owner.runtime_expression()) {
            ReferenceName::Static(owner) if owner == "window" => Self::Window,
            ReferenceName::Static(owner) if owner == "globalThis" => Self::GlobalThis,
            ReferenceName::Static(_) | ReferenceName::Unsupported => Self::Unrecognized,
            ReferenceName::Dynamic => Self::Dynamic,
            ReferenceName::Incomplete => Self::Incomplete,
        }
    }
}

impl RuntimeReceivers {
    #[must_use]
    pub(super) fn collect(mut self, site: Assignment<'_>) -> Self {
        if let "variable_declarator" = site.reference.kind()
            && let Some(binding) = site.reference.child_by_field_name("name")
            && let "identifier" = binding.kind()
            && let Some(reference) = site.reference.child_by_field_name("value")
            && let RuntimeReceiver::Window | RuntimeReceiver::GlobalThis =
                RuntimeReceiver::from(Assignment { reference, ..site })
        {
            match ScopedBinding::from_declaration(binding, site.source, BindingProvenance::Callable)
            {
                Ok(receiver) => self.bindings.push(receiver),
                // Incomplete declarations cannot establish a runtime receiver.
                Err(
                    ScopeAdmissionFailure::UnsupportedBinding
                    | ScopeAdmissionFailure::MissingFunctionBody
                    | ScopeAdmissionFailure::NoEnclosingScope
                    | ScopeAdmissionFailure::MissingDeclaration,
                ) => {}
            }
        }
        let mut cursor = site.reference.walk();
        for reference in site.reference.named_children(&mut cursor) {
            self = self.collect(Assignment { reference, ..site });
        }
        self
    }

    pub(super) fn receiver(&self, site: Assignment<'_>) -> RuntimeReceiver {
        let Some(reference) = site.reference.child_by_field_name("object") else {
            return RuntimeReceiver::Unrecognized;
        };
        let direct = RuntimeReceiver::from(Assignment { reference, ..site });
        let RuntimeReceiver::Unrecognized = direct else {
            return direct;
        };
        match site.source.name(reference) {
            ReferenceName::Static(name)
                if ScopedBinding::scoped_binding_is_visible(
                    reference,
                    &name,
                    site.source,
                    &self.bindings,
                ) =>
            {
                RuntimeReceiver::Scoped
            }
            ReferenceName::Static(_) | ReferenceName::Unsupported => RuntimeReceiver::Unrecognized,
            ReferenceName::Dynamic => RuntimeReceiver::Dynamic,
            ReferenceName::Incomplete => RuntimeReceiver::Incomplete,
        }
    }
}

pub(super) enum FactoryOwner {
    Class(JavaScriptName),
    OutsideScope,
    DifferentBinding,
}

impl From<VisibleBinding<'_>> for FactoryOwner {
    fn from(visible: VisibleBinding<'_>) -> Self {
        match visible {
            VisibleBinding::Visible(binding) => match &binding.provenance {
                BindingProvenance::Class(class) => Self::Class(class.clone()),
                BindingProvenance::Module(_) | BindingProvenance::Callable => {
                    Self::DifferentBinding
                }
            },
            VisibleBinding::OutsideScope => Self::OutsideScope,
        }
    }
}

pub(super) enum FactoryMember {
    Known(FactoryAlias),
    Unknown,
    Dynamic,
    Incomplete,
    Unrelated,
    OutsideScope,
    DifferentBinding,
}

pub(super) struct FactoryAlias {
    scoped: ScopedBinding,
    rename: Rename,
}

enum Rename {
    Original,
    At(usize),
}

pub(super) enum RootFactory {
    Visible(JavaScriptName),
    Shadowed,
    Unbound,
}

impl BindingAliasObservation<'_> {
    pub(super) fn root_factory(&self, function: Node<'_>) -> RootFactory {
        // A qualified root import is indexed by the whole path, but its
        // visibility is determined by the namespace that introduces that path.
        let ReferenceName::Static(full_name) = self.source.name(function) else {
            return RootFactory::Unbound;
        };
        let Some(class) = self.wasm_instance_factories.get(&full_name) else {
            return RootFactory::Unbound;
        };
        let binding = match function.kind() {
            "identifier" => function,
            "member_expression" | "subscript_expression" => {
                let Some(object) = function.child_by_field_name("object") else {
                    return RootFactory::Unbound;
                };
                object
            }
            _ => return RootFactory::Unbound,
        };
        match self.source.name(binding) {
            ReferenceName::Static(root)
                if ScopedBinding::root_binding_is_visible(binding, &root, self.source) =>
            {
                RootFactory::Visible(class.clone())
            }
            ReferenceName::Static(_) => RootFactory::Shadowed,
            ReferenceName::Unsupported | ReferenceName::Dynamic | ReferenceName::Incomplete => {
                RootFactory::Unbound
            }
        }
    }

    pub(super) fn factory_member(&self) -> FactoryMember {
        let member = match self.source.member_name(self.value) {
            ReferenceName::Static(member) => member,
            ReferenceName::Unsupported => return FactoryMember::Unrelated,
            ReferenceName::Dynamic => return FactoryMember::Dynamic,
            ReferenceName::Incomplete => return FactoryMember::Incomplete,
        };
        let Some(receiver) = self.value.child_by_field_name("object") else {
            return FactoryMember::Incomplete;
        };
        let receiver = receiver.runtime_expression();
        let "call_expression" = receiver.kind() else {
            return FactoryMember::Unrelated;
        };
        let Some(function) = receiver.child_by_field_name("function") else {
            return FactoryMember::Incomplete;
        };
        let name = match self.source.callable_name(function) {
            ReferenceName::Static(name) => name,
            ReferenceName::Unsupported => return FactoryMember::Unrelated,
            ReferenceName::Dynamic => return FactoryMember::Dynamic,
            ReferenceName::Incomplete => return FactoryMember::Incomplete,
        };
        let class = match self.root_factory(function) {
            RootFactory::Visible(class) => class,
            RootFactory::Shadowed | RootFactory::Unbound => {
                match FactoryOwner::from(ScopedBinding::visible_scoped_binding(
                    function,
                    &name,
                    self.source,
                    self.scoped_wasm_factories,
                )) {
                    FactoryOwner::Class(class) => class,
                    FactoryOwner::OutsideScope => return FactoryMember::OutsideScope,
                    FactoryOwner::DifferentBinding => return FactoryMember::DifferentBinding,
                }
            }
        };
        match self.wasm_types.methods.get(&class) {
            Some(methods) if methods.contains(&member) => self.bind_method(&member),
            Some(_) | None => FactoryMember::Unknown,
        }
    }

    fn bind_method(&self, method: &JavaScriptName) -> FactoryMember {
        let target = match self.binding.kind() {
            "member_expression" | "subscript_expression" => {
                match self.source.member_name(self.binding) {
                    ReferenceName::Static(_) => {}
                    ReferenceName::Dynamic => return FactoryMember::Dynamic,
                    ReferenceName::Incomplete => return FactoryMember::Incomplete,
                    ReferenceName::Unsupported => return FactoryMember::Unrelated,
                }
                let Some(target) = self
                    .binding
                    .child_by_field_name("property")
                    .or_else(|| self.binding.child_by_field_name("index"))
                else {
                    return FactoryMember::Incomplete;
                };
                target
            }
            _ => self.binding,
        };
        let scoped =
            match ScopedBinding::from_declaration(target, self.source, BindingProvenance::Callable)
            {
                Ok(scoped) => scoped,
                Err(ScopeAdmissionFailure::UnsupportedBinding) => return FactoryMember::Unrelated,
                Err(
                    ScopeAdmissionFailure::MissingDeclaration
                    | ScopeAdmissionFailure::MissingFunctionBody
                    | ScopeAdmissionFailure::NoEnclosingScope,
                ) => return FactoryMember::Incomplete,
            };
        let rename = match &scoped.name == method {
            true => Rename::Original,
            false => Rename::At(self.first_line + target.start_position().row),
        };
        FactoryMember::Known(FactoryAlias { scoped, rename })
    }
}

impl CallableAliasInventory {
    #[must_use]
    pub(super) fn register_factory_method(mut self, alias: FactoryAlias) -> Self {
        if let Rename::At(line) = alias.rename {
            self.lines.push(line);
        }
        self.callables.push(alias.scoped);
        self
    }
}
