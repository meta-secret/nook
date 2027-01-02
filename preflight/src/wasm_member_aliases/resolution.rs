use super::{ModuleMember, WasmMemberAliases};
use crate::javascript_references::{JavaScriptName, ModuleSpecifier, ReferenceName};
use crate::javascript_scopes::{
    BindingProvenance, BindingQuery, BindingVisibility, ScopedBinding, VisibleBinding,
};
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_dynamic_aliases::{AliasResolutionFailure, NamespaceScope};
use crate::wasm_factories::values::ExpressionValue;
use crate::wasm_module_sources::{ExportResolutionFailure, SymbolQuery};
use tree_sitter::Node;

pub(super) enum MemberResolution {
    Callable(JavaScriptName),
    UnknownReceiver,
    UnknownCallable,
    Dynamic,
    Incomplete,
    Other,
}

pub(super) enum ReceiverType {
    Class(JavaScriptName),
    Unknown,
    Incomplete,
}

pub(super) enum ModuleOrigin {
    Known(ModuleSpecifier),
    Unavailable,
    Unrelated,
    Incomplete,
}

impl<'scan> WasmMemberAliases<'scan> {
    pub(super) fn member(self) -> MemberResolution {
        let value = match ExpressionValue::from(self.value) {
            ExpressionValue::Direct(node) => node,
            ExpressionValue::Choice(arms) => return self.branches(arms),
            ExpressionValue::Incomplete => return MemberResolution::Incomplete,
        };
        match value.kind() {
            "call_expression" => self.bound_member(value),
            "member_expression" | "subscript_expression" => self.direct_member(value),
            _ => MemberResolution::Other,
        }
    }

    fn branches(self, arms: [Node<'scan>; 2]) -> MemberResolution {
        let mut result = MemberResolution::Other;
        for value in arms {
            match (Self { value, ..self }).member() {
                found @ MemberResolution::Callable(_) => return found,
                MemberResolution::Other => {}
                miss @ (MemberResolution::Incomplete
                | MemberResolution::UnknownReceiver
                | MemberResolution::UnknownCallable
                | MemberResolution::Dynamic) => result = miss,
            }
        }
        result
    }

    fn bound_member(self, call: Node<'_>) -> MemberResolution {
        let Some(function) = call.child_by_field_name("function") else {
            return MemberResolution::Incomplete;
        };
        match self.source.member_name(function) {
            ReferenceName::Static(name) if name == "bind" => {}
            ReferenceName::Static(_) | ReferenceName::Unsupported => {
                return MemberResolution::Other;
            }
            ReferenceName::Dynamic => return MemberResolution::Dynamic,
            ReferenceName::Incomplete => return MemberResolution::Incomplete,
        }
        let Some(bound) = function.child_by_field_name("object") else {
            return MemberResolution::Incomplete;
        };
        let bound = bound.runtime_expression();
        match bound.kind() {
            "member_expression" | "subscript_expression" => self.direct_member(bound),
            _ => MemberResolution::Other,
        }
    }

    fn direct_member(self, value: Node<'_>) -> MemberResolution {
        let Some(receiver) = value.child_by_field_name("object") else {
            return MemberResolution::Incomplete;
        };
        let name = match self.source.member_name(value) {
            ReferenceName::Static(name) => name,
            ReferenceName::Dynamic => return MemberResolution::Dynamic,
            ReferenceName::Incomplete => return MemberResolution::Incomplete,
            ReferenceName::Unsupported => return MemberResolution::Other,
        };
        let receiver = receiver.runtime_expression();
        let class_match = match self.receiver_type(receiver) {
            ReceiverType::Class(owner) => match self.wasm_types.methods.get(&owner) {
                Some(methods) if methods.contains(&name) => {
                    return MemberResolution::Callable(name);
                }
                Some(_) | None => MemberResolution::UnknownCallable,
            },
            ReceiverType::Unknown => MemberResolution::UnknownReceiver,
            ReceiverType::Incomplete => return MemberResolution::Incomplete,
        };
        match self.module(receiver) {
            ModuleOrigin::Known(module) => self.module_member(ModuleMember {
                module: &module,
                name: &name,
            }),
            ModuleOrigin::Unrelated => class_match,
            ModuleOrigin::Unavailable => MemberResolution::UnknownReceiver,
            ModuleOrigin::Incomplete => MemberResolution::Incomplete,
        }
    }

    pub(super) fn module_member(self, member: ModuleMember<'_>) -> MemberResolution {
        let ModuleMember { module, name } = member;
        let Some(exported_name) = self.callable_names.get(name) else {
            return MemberResolution::UnknownCallable;
        };
        let query = SymbolQuery {
            module,
            exported_name,
            source_path: self.source_path,
        };
        match query.resolve() {
            Ok(name) => MemberResolution::Callable(name),
            Err(ExportResolutionFailure::Read(_) | ExportResolutionFailure::Module(_)) => {
                MemberResolution::UnknownReceiver
            }
            Err(
                ExportResolutionFailure::NoMatchingExport
                | ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::RepeatedExport,
            ) => MemberResolution::UnknownCallable,
        }
    }

    pub(super) fn module(self, value: Node<'_>) -> ModuleOrigin {
        match (NamespaceScope {
            source: self.source,
            source_path: self.source_path,
            imported: self.wasm_namespace_bindings,
            scoped: self.scoped_wasm_namespaces,
        })
        .resolve(value)
        {
            Ok(module) => ModuleOrigin::Known(module),
            // ModuleInputs::finish retains fatal dependency errors. An
            // unavailable source cannot be interpreted as a class binding.
            Err(AliasResolutionFailure::Export(
                ExportResolutionFailure::Read(_) | ExportResolutionFailure::Module(_),
            )) => ModuleOrigin::Unavailable,
            Err(
                AliasResolutionFailure::MissingModuleArgument
                | AliasResolutionFailure::MissingMember
                | AliasResolutionFailure::Scope(_),
            ) => ModuleOrigin::Incomplete,
            Err(
                AliasResolutionFailure::Export(
                    ExportResolutionFailure::NoMatchingExport
                    | ExportResolutionFailure::NoMatchingFactory
                    | ExportResolutionFailure::RepeatedExport,
                )
                | AliasResolutionFailure::UnsupportedBinding
                | AliasResolutionFailure::UnresolvedBinding
                | AliasResolutionFailure::UnknownInstance
                | AliasResolutionFailure::UnsupportedConstructor
                | AliasResolutionFailure::UnknownClass
                | AliasResolutionFailure::NotModuleLoad
                | AliasResolutionFailure::WrongBindingProvenance,
            ) => ModuleOrigin::Unrelated,
        }
    }

    pub(super) fn receiver_type(self, receiver: Node<'_>) -> ReceiverType {
        let receiver = receiver.runtime_expression();
        match receiver.kind() {
            "new_expression" => return self.constructed_type(receiver),
            "call_expression" => return self.returned_type(receiver),
            _ => {}
        }
        if let ReferenceName::Static(name) = self.source.name(receiver) {
            if let VisibleBinding::Visible(ScopedBinding {
                provenance: BindingProvenance::Class(owner),
                ..
            }) = ScopedBinding::visible_scoped_binding(
                receiver,
                &name,
                self.source,
                self.scoped_wasm_instances,
            ) {
                return ReceiverType::Class(owner.clone());
            }
            let query = BindingQuery {
                name: &name,
                source: self.source,
            };
            if let Some(owner) = self
                .wasm_class_bindings
                .get(&name)
                .or_else(|| self.wasm_instance_bindings.get(&name))
                && let BindingVisibility::Visible = query.root_visibility(receiver)
            {
                return ReceiverType::Class(owner.clone());
            }
        }
        self.namespace_type(receiver)
    }

    fn constructed_type(self, expression: Node<'_>) -> ReceiverType {
        let Some(constructor) = expression.child_by_field_name("constructor") else {
            return ReceiverType::Incomplete;
        };
        match crate::wasm_dynamic_aliases::ClassScope::from(self)
            .constructor_wasm_class(constructor)
        {
            Ok(class) => ReceiverType::Class(class),
            Err(
                AliasResolutionFailure::MissingModuleArgument
                | AliasResolutionFailure::MissingMember
                | AliasResolutionFailure::Scope(_),
            ) => ReceiverType::Incomplete,
            Err(
                AliasResolutionFailure::Export(_)
                | AliasResolutionFailure::UnsupportedBinding
                | AliasResolutionFailure::UnresolvedBinding
                | AliasResolutionFailure::UnknownInstance
                | AliasResolutionFailure::UnsupportedConstructor
                | AliasResolutionFailure::UnknownClass
                | AliasResolutionFailure::NotModuleLoad
                | AliasResolutionFailure::WrongBindingProvenance,
            ) => ReceiverType::Unknown,
        }
    }

    fn returned_type(self, call: Node<'_>) -> ReceiverType {
        let Some(function) = call.child_by_field_name("function") else {
            return ReceiverType::Incomplete;
        };
        let name = match self.source.member_name(function) {
            ReferenceName::Static(name) => name,
            ReferenceName::Incomplete => return ReceiverType::Incomplete,
            ReferenceName::Unsupported | ReferenceName::Dynamic => return ReceiverType::Unknown,
        };
        let Some(object) = function.child_by_field_name("object") else {
            return ReceiverType::Incomplete;
        };
        let returned = match self.module(object) {
            ModuleOrigin::Known(module) => self.exported_return(SymbolQuery {
                module: &module,
                exported_name: &name,
                source_path: self.source_path,
            }),
            ModuleOrigin::Incomplete => return ReceiverType::Incomplete,
            ModuleOrigin::Unavailable => return ReceiverType::Unknown,
            ModuleOrigin::Unrelated => ReceiverType::Unknown,
        };
        if let ReceiverType::Class(_) = returned {
            return returned;
        }
        let owner = match self.receiver_type(object) {
            ReceiverType::Class(owner) => owner,
            other @ (ReceiverType::Unknown | ReceiverType::Incomplete) => return other,
        };
        match self.wasm_types.returns.get(&(owner, name)) {
            Some(class) if self.wasm_type_names.contains(class) => {
                ReceiverType::Class(class.clone())
            }
            Some(_) | None => ReceiverType::Unknown,
        }
    }

    fn exported_return(self, query: SymbolQuery<'_>) -> ReceiverType {
        let name = match query.resolve() {
            Ok(name) => name,
            // An unresolved export contributes no free-function return. A
            // fatal dependency error still prevents publication at finish().
            Err(
                ExportResolutionFailure::Read(_)
                | ExportResolutionFailure::Module(_)
                | ExportResolutionFailure::RepeatedExport
                | ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::NoMatchingExport,
            ) => return ReceiverType::Unknown,
        };
        match self.wasm_types.free_returns.get(&name) {
            Some(class) if self.wasm_type_names.contains(class) => {
                ReceiverType::Class(class.clone())
            }
            Some(_) | None => ReceiverType::Unknown,
        }
    }

    fn namespace_type(self, expression: Node<'_>) -> ReceiverType {
        let class = match self.source.member_name(expression) {
            ReferenceName::Static(class) if self.wasm_type_names.contains(&class) => class,
            ReferenceName::Incomplete => return ReceiverType::Incomplete,
            ReferenceName::Static(_) | ReferenceName::Unsupported | ReferenceName::Dynamic => {
                return ReceiverType::Unknown;
            }
        };
        let Some(namespace) = expression.child_by_field_name("object") else {
            return ReceiverType::Incomplete;
        };
        let module = match self.module(namespace) {
            ModuleOrigin::Known(module) => module,
            ModuleOrigin::Unavailable | ModuleOrigin::Unrelated => return ReceiverType::Unknown,
            ModuleOrigin::Incomplete => return ReceiverType::Incomplete,
        };
        let query = SymbolQuery {
            module: &module,
            exported_name: &class,
            source_path: self.source_path,
        };
        match query.resolve() {
            Ok(name) => ReceiverType::Class(name),
            Err(
                ExportResolutionFailure::Read(_)
                | ExportResolutionFailure::Module(_)
                | ExportResolutionFailure::RepeatedExport
                | ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::NoMatchingExport,
            ) => ReceiverType::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::rust_wasm_names::RustWasmNames;
    use std::fs;

    #[test]
    fn aliases_follow_value_arms_but_ignore_conditions_and_comparisons() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&rust)?;
        fs::create_dir_all(&web)?;
        fs::write(
            rust.join("lib.rs"),
            "#[wasm_bindgen] pub fn connect() {}
             #[wasm_bindgen] pub struct Vault;
             #[wasm_bindgen] impl Vault { pub fn open(&self) {} }",
        )?;
        fs::write(
            web.join("consumer.ts"),
            r#"import * as api from "$app-wasm";
register({ enabled: api.connect ? yes : no });
const equal = api.connect === other;
register({ count: 1 + api.connect, flag: ready && (api.connect !== other) });
const earlier = (api.connect, other);
register({ called: run(api.connect), pair: [api.connect] });
register({ selected: ready ? api.connect : other });
const alternative = ready ? other : (api.connect as Handler);
const finalItem = (other, api.connect);
register({ any: api.connect || other });
const conditional = ready && api.connect;
register({ selectedWhenMissing: other ?? api.connect });
register({ guarded: api.connect && other });
const guard = api.connect && other;
const first = await api.connect;
register({ second: await api.connect });
let connect;
const assigned = (connect ||= api.connect);
register({ renamed: (connect ||= api.connect) });
const v = new api.Vault();
const existing = (v.open ||= other);
register({ existingIfPresent: (v.open ??= other) });
const replaced = (v.open &&= other);"#,
        )?;
        let findings = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            findings.iter().map(|v| v.line).collect::<Vec<_>>(),
            [7, 8, 9, 10, 11, 12, 15, 16, 18, 19, 21, 22]
        );
        Ok(())
    }
}
