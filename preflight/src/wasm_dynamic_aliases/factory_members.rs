use super::classes::{NamedReference, RootClass, RootClassQuery};
use super::{AliasSpelling, BindingAliasObservation, CallableAliasInventory, Rename};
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
            ReferenceName::Static(name) => match ScopedBinding::visible_scoped_binding(
                reference,
                &name,
                site.source,
                &self.bindings,
            ) {
                VisibleBinding::Visible(_) => RuntimeReceiver::Scoped,
                VisibleBinding::OutsideScope => RuntimeReceiver::Unrecognized,
            },
            ReferenceName::Unsupported => RuntimeReceiver::Unrecognized,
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

pub(super) enum FactoryAlias {
    Local {
        scoped: ScopedBinding,
        rename: Rename,
    },
    Property(Rename),
}

impl BindingAliasObservation<'_> {
    pub(super) fn root_factory(&self, function: Node<'_>) -> RootClass {
        RootClass::from(RootClassQuery {
            source: self.source,
            reference: function,
            classes: self.wasm_instance_factories,
        })
    }

    pub(super) fn scoped_factory(&self, callee: NamedReference<'_>) -> FactoryOwner {
        let NamedReference {
            node: function,
            name,
        } = callee;
        // A member such as sdk.make has no lexical binding named make.
        let "identifier" = function.kind() else {
            return FactoryOwner::DifferentBinding;
        };
        FactoryOwner::from(ScopedBinding::visible_scoped_binding(
            function,
            &name,
            self.source,
            self.scoped_wasm_factories,
        ))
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
            RootClass::Visible(class) => class,
            RootClass::Shadowed | RootClass::Unbound => {
                match self.scoped_factory(NamedReference {
                    node: function,
                    name,
                }) {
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
        if let "member_expression" | "subscript_expression" = self.binding.kind() {
            let local = match self.source.member_name(self.binding) {
                ReferenceName::Static(name) => name,
                ReferenceName::Dynamic => return FactoryMember::Dynamic,
                ReferenceName::Incomplete => return FactoryMember::Incomplete,
                ReferenceName::Unsupported => return FactoryMember::Unrelated,
            };
            let Some(target) = self
                .binding
                .child_by_field_name("property")
                .or_else(|| self.binding.child_by_field_name("index"))
            else {
                return FactoryMember::Incomplete;
            };
            let rename = Rename::from(AliasSpelling {
                original: method,
                local: &local,
                line: self.first_line + target.start_position().row,
            });
            return FactoryMember::Known(FactoryAlias::Property(rename));
        }
        let scoped = match ScopedBinding::from_declaration(
            self.binding,
            self.source,
            BindingProvenance::Callable,
        ) {
            Ok(scoped) => scoped,
            Err(ScopeAdmissionFailure::UnsupportedBinding) => return FactoryMember::Unrelated,
            Err(
                ScopeAdmissionFailure::MissingDeclaration
                | ScopeAdmissionFailure::MissingFunctionBody
                | ScopeAdmissionFailure::NoEnclosingScope,
            ) => return FactoryMember::Incomplete,
        };
        let rename = Rename::from(AliasSpelling {
            original: method,
            local: &scoped.name,
            line: self.first_line + self.binding.start_position().row,
        });
        FactoryMember::Known(FactoryAlias::Local { scoped, rename })
    }
}

impl CallableAliasInventory {
    #[must_use]
    pub(super) fn register_factory_method(mut self, alias: FactoryAlias) -> Self {
        let rename = match alias {
            FactoryAlias::Local { scoped, rename } => {
                self.callables.push(scoped);
                rename
            }
            FactoryAlias::Property(rename) => rename,
        };
        if let Rename::At(line) = rename {
            self.lines.push(line);
        }
        self
    }
}
