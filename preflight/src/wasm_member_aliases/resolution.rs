use super::{ModuleMember, WasmMemberAliases};
use crate::javascript_references::{JavaScriptName, ModuleSpecifier, ReferenceName};
use crate::javascript_scopes::{BindingProvenance, ScopedBinding, VisibleBinding};
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_dynamic_aliases::{AliasResolutionFailure, DynamicWasmAliases};
use crate::wasm_factories::values::ExpressionValue;
use crate::wasm_module_sources::WasmModuleSources;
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
            ModuleOrigin::Incomplete => MemberResolution::Incomplete,
        }
    }

    pub(super) fn module_member(self, member: ModuleMember<'_>) -> MemberResolution {
        let ModuleMember { module, name } = member;
        match self.callable_names.get(name) {
            Some(name)
                if WasmModuleSources::is_wasm_callable_export(module, name, self.source_path) =>
            {
                MemberResolution::Callable(name.clone())
            }
            Some(_) | None => MemberResolution::UnknownCallable,
        }
    }

    pub(super) fn module(self, value: Node<'_>) -> ModuleOrigin {
        match DynamicWasmAliases::wasm_module_specifier(
            value,
            self.source,
            self.source_path,
            self.wasm_namespace_bindings,
            self.scoped_wasm_namespaces,
        ) {
            Ok(module) => ModuleOrigin::Known(module),
            Err(
                AliasResolutionFailure::MissingModuleArgument
                | AliasResolutionFailure::MissingMember
                | AliasResolutionFailure::Scope(_),
            ) => ModuleOrigin::Incomplete,
            Err(
                AliasResolutionFailure::UnsupportedBinding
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
            match self
                .wasm_class_bindings
                .get(&name)
                .or_else(|| self.wasm_instance_bindings.get(&name))
            {
                Some(owner)
                    if ScopedBinding::root_binding_is_visible(receiver, &name, self.source) =>
                {
                    return ReceiverType::Class(owner.clone());
                }
                Some(_) | None => {}
            }
        }
        self.namespace_type(receiver)
    }

    fn constructed_type(self, expression: Node<'_>) -> ReceiverType {
        let Some(constructor) = expression.child_by_field_name("constructor") else {
            return ReceiverType::Incomplete;
        };
        match DynamicWasmAliases::constructor_wasm_class(
            constructor,
            self.source,
            self.wasm_class_bindings,
            self.wasm_namespace_bindings,
            self.scoped_wasm_namespaces,
            self.wasm_type_names,
        ) {
            Ok(class) => ReceiverType::Class(class),
            Err(
                AliasResolutionFailure::MissingModuleArgument
                | AliasResolutionFailure::MissingMember
                | AliasResolutionFailure::Scope(_),
            ) => ReceiverType::Incomplete,
            Err(
                AliasResolutionFailure::UnsupportedBinding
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
        match self.module(object) {
            ModuleOrigin::Known(module)
                if WasmModuleSources::is_wasm_callable_export(&module, &name, self.source_path) =>
            {
                if let Some(class) = self.wasm_types.free_returns.get(&name)
                    && let Some(class) = self.wasm_type_names.get(class)
                {
                    return ReceiverType::Class(class.clone());
                }
            }
            ModuleOrigin::Incomplete => return ReceiverType::Incomplete,
            ModuleOrigin::Known(_) | ModuleOrigin::Unrelated => {}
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
        match self.module(namespace) {
            ModuleOrigin::Known(module)
                if WasmModuleSources::is_wasm_export(&module, &class, self.source_path) =>
            {
                ReceiverType::Class(class)
            }
            ModuleOrigin::Known(_) | ModuleOrigin::Unrelated => ReceiverType::Unknown,
            ModuleOrigin::Incomplete => ReceiverType::Incomplete,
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
