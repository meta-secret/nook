use crate::javascript_references::{
    CheckedSource, JavaScriptName, ModuleLoad, ModuleSpecifier, ReferenceName,
};
use crate::javascript_scopes::BindingProvenance;
use crate::scan_error::SyntaxSearch;
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_dynamic_aliases::AliasResolutionFailure;
pub struct WasmMemberAliases<'scan> {
    pub binding: tree_sitter::Node<'scan>,
    pub value: tree_sitter::Node<'scan>,
    pub source: &'scan CheckedSource,
    pub source_path: &'scan ModuleSource<'scan>,
    pub first_line: usize,
    pub callable_names: &'scan HashSet<JavaScriptName>,
    pub wasm_type_names: &'scan HashSet<JavaScriptName>,
    pub wasm_types: &'scan WasmTypeInventory,
    pub wasm_namespace_bindings: &'scan HashMap<JavaScriptName, ModuleSpecifier>,
    pub wasm_class_bindings: &'scan HashMap<JavaScriptName, JavaScriptName>,
    pub wasm_instance_bindings: &'scan HashMap<JavaScriptName, JavaScriptName>,
    pub scoped_wasm_namespaces: &'scan [ScopedBinding],
    pub scoped_wasm_instances: &'scan [ScopedBinding],
    pub inventory: CallableAliasInventory,
}
use crate::wasm_module_sources::inputs::ModuleSource;
use std::collections::{HashMap, HashSet};

use crate::javascript_scopes::ScopedBinding;
use crate::wasm_dynamic_aliases::DynamicWasmAliases;
use crate::wasm_inventory::WasmTypeInventory;
use crate::wasm_module_sources::WasmModuleSources;

#[allow(clippy::too_many_arguments)]
impl WasmMemberAliases<'_> {
    pub fn collect_destructuring_aliases(self) -> (CallableAliasInventory, AliasDescent) {
        let Self {
            binding,
            value,
            source,
            source_path,
            first_line,
            callable_names,
            wasm_type_names,
            wasm_types,
            wasm_namespace_bindings,
            wasm_class_bindings,
            wasm_instance_bindings,
            scoped_wasm_namespaces,
            scoped_wasm_instances,
            mut inventory,
        } = self;
        if binding.kind() == "array_pattern" && value.kind() == "array" {
            let values = WasmMemberAliases::array_elements(value);
            for (index, binding) in WasmMemberAliases::array_elements(binding) {
                let Some(value) = values.get(&index).copied() else {
                    continue;
                };
                if let Ok(callable) = WasmMemberAliases::wasm_callable_member_name(
                    value,
                    source,
                    source_path,
                    callable_names,
                    wasm_type_names,
                    wasm_types,
                    wasm_namespace_bindings,
                    wasm_class_bindings,
                    wasm_instance_bindings,
                    scoped_wasm_namespaces,
                    scoped_wasm_instances,
                ) && let ReferenceName::Static(name) = source.name(binding)
                {
                    if name != callable {
                        inventory
                            .lines
                            .push(first_line + binding.start_position().row);
                    }
                    if let Ok(scoped) = ScopedBinding::from_declaration(
                        binding,
                        source,
                        BindingProvenance::Callable,
                    ) {
                        inventory.callables.push(scoped);
                    }
                }
            }
            return (inventory, AliasDescent::Complete);
        }
        if binding.kind() != "object_pattern" {
            return (inventory, AliasDescent::Descend);
        }
        if {
            let matched;
            (inventory, matched) = inventory
                .collect_tracked_object_pattern_aliases(binding, value, source, first_line);
            matches!(matched, AliasDescent::Complete)
        } {
            return (inventory, AliasDescent::Complete);
        }
        if let Ok(module) = DynamicWasmAliases::wasm_module_specifier(
            value,
            source,
            source_path,
            wasm_namespace_bindings,
            scoped_wasm_namespaces,
        ) {
            inventory = inventory.collect_object_pattern_aliases(
                binding,
                source,
                first_line,
                callable_names,
                &module,
                source_path,
            );
            return (inventory, AliasDescent::Complete);
        }
        let Ok(wasm_type) = WasmMemberAliases::wasm_receiver_type(
            value,
            source,
            source_path,
            wasm_type_names,
            wasm_namespace_bindings,
            wasm_class_bindings,
            wasm_instance_bindings,
            wasm_types,
            scoped_wasm_namespaces,
            scoped_wasm_instances,
        ) else {
            return (inventory, AliasDescent::Descend);
        };
        inventory = inventory
            .collect_type_pattern_aliases(binding, source, first_line, &wasm_type, wasm_types);
        (inventory, AliasDescent::Complete)
    }
}

impl CallableAliasInventory {
    fn collect_tracked_object_pattern_aliases(
        mut self,
        pattern: tree_sitter::Node<'_>,
        value: tree_sitter::Node<'_>,
        source: &CheckedSource,
        first_line: usize,
    ) -> (Self, AliasDescent) {
        let ReferenceName::Static(owner) = source.name(value) else {
            return (self, AliasDescent::Descend);
        };
        let mut found = false;
        let mut cursor = pattern.walk();
        for pair in pattern.named_children(&mut cursor) {
            let Some(property) = pair.child_by_field_name("key") else {
                continue;
            };
            let ReferenceName::Static(property_name) = source.name(property) else {
                continue;
            };
            let full_name = owner.qualify(&property_name);
            if !ScopedBinding::scoped_binding_is_visible(value, &full_name, source, &self.callables)
            {
                continue;
            }
            let binding = pair.child_by_field_name("value").unwrap_or(property);
            if matches!(source.name(binding), ReferenceName::Static(name) if name != property_name)
            {
                self.lines.push(first_line + property.start_position().row);
            }
            if let Ok(scoped) =
                ScopedBinding::from_declaration(binding, source, BindingProvenance::Callable)
            {
                self.callables.push(scoped);
            }
            found = true;
        }
        (self, AliasDescent::from(found))
    }
}

impl WasmMemberAliases<'_> {
    fn array_elements(node: tree_sitter::Node<'_>) -> HashMap<usize, tree_sitter::Node<'_>> {
        let (mut elements, mut index, mut cursor) = (HashMap::new(), 0, node.walk());
        for child in node.children(&mut cursor) {
            if child.kind() == "," {
                index += 1;
            } else if child.is_named() {
                elements.insert(index, child);
            }
        }
        elements
    }
}

#[allow(clippy::too_many_arguments)]
impl CallableAliasInventory {
    pub(super) fn collect_object_pattern_aliases(
        mut self,
        pattern: tree_sitter::Node<'_>,
        source: &CheckedSource,
        first_line: usize,
        callable_names: &HashSet<JavaScriptName>,
        module: &ModuleSpecifier,
        source_path: &ModuleSource<'_>,
    ) -> Self {
        let mut cursor = pattern.walk();
        for child in pattern.named_children(&mut cursor) {
            if child.kind() == "pair_pattern"
                && let Some(authored_name) = child.child_by_field_name("key")
                && let ReferenceName::Static(name) = source.name(authored_name)
                && callable_names.contains(&name)
                && WasmModuleSources::is_wasm_callable_export(module, &name, source_path)
                && let Some(binding) = child.child_by_field_name("value")
                && matches!(source.name(binding), ReferenceName::Static(binding_name) if binding_name != name)
            {
                self.lines
                    .push(first_line + authored_name.start_position().row);
            }
        }
        self
    }
}

#[allow(clippy::too_many_arguments)]
impl CallableAliasInventory {
    pub(super) fn collect_namespace_member_alias(
        mut self,
        binding: tree_sitter::Node<'_>,
        value: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        first_line: usize,
        callable_names: &HashSet<JavaScriptName>,
        wasm_type_names: &HashSet<JavaScriptName>,
        wasm_types: &WasmTypeInventory,
        wasm_namespace_bindings: &HashMap<JavaScriptName, ModuleSpecifier>,
        wasm_class_bindings: &HashMap<JavaScriptName, JavaScriptName>,
        wasm_instance_bindings: &HashMap<JavaScriptName, JavaScriptName>,
        scoped_wasm_namespaces: &[ScopedBinding],
        scoped_wasm_instances: &[ScopedBinding],
    ) -> Self {
        let value = value.runtime_expression();
        let binding_name_node = match binding.kind() {
            "identifier" | "property_identifier" | "private_property_identifier" => Some(binding),
            "member_expression" => binding.child_by_field_name("property"),
            "subscript_expression" => binding.child_by_field_name("index"),
            _ => None,
        };
        let Some(binding_name_node) = binding_name_node else {
            return self;
        };
        let Ok(callable_name) = WasmMemberAliases::wasm_callable_member_name(
            value,
            source,
            source_path,
            callable_names,
            wasm_type_names,
            wasm_types,
            wasm_namespace_bindings,
            wasm_class_bindings,
            wasm_instance_bindings,
            scoped_wasm_namespaces,
            scoped_wasm_instances,
        ) else {
            return self;
        };
        let ReferenceName::Static(binding_name) = source.name(binding_name_node) else {
            return self;
        };
        if binding_name != callable_name {
            self.lines
                .push(first_line + binding_name_node.start_position().row);
        }
        if binding.kind() == "identifier" {
            if let Ok(scoped) =
                ScopedBinding::from_declaration(binding, source, BindingProvenance::Callable)
            {
                self.callables.push(scoped);
            } else {
                self.imported.insert(binding_name);
            }
        }
        self
    }
}

#[allow(clippy::too_many_arguments)]
#[rustfmt::skip]
impl CallableAliasInventory {
pub(super) fn collect_type_pattern_aliases(mut self, pattern: tree_sitter::Node<'_>, source: &CheckedSource, first_line: usize, wasm_type: &JavaScriptName, wasm_types: &WasmTypeInventory,) -> Self {
    let Some(methods) = wasm_types.methods.get(wasm_type) else {
        return self;
    };
    let mut cursor = pattern.walk();
    for child in pattern.named_children(&mut cursor) {
        let pair = (child.kind() == "pair_pattern").then(|| Some((child.child_by_field_name("key")?, child.child_by_field_name("value")?))).flatten();
        let defaulted = (child.kind() == "object_assignment_pattern").then(|| child.child_by_field_name("left").map(|left| (left, left))).flatten();
        let shorthand =
            (child.kind() == "shorthand_property_identifier_pattern").then_some((child, child));
        let Some((method_node, binding)) = pair.or(defaulted).or(shorthand) else {
            continue;
        };
        let ReferenceName::Static(method_name) = source.name(method_node)
        else {
            continue;
        };
        if !methods.contains(&method_name) { continue; }
        let binding = binding.child_by_field_name("left").unwrap_or(binding);
        let ReferenceName::Static(binding_name) = source.name(binding) else {
            continue;
        };
        if binding_name != method_name { self.lines.push(first_line + method_node.start_position().row); }
        if let Ok(scoped) = ScopedBinding::from_declaration(binding, source, BindingProvenance::Callable) {
            self.callables.push(scoped);
        } else {
            self.imported.insert(binding_name);
        }
    }
self
}
}

#[allow(clippy::too_many_arguments)]
#[rustfmt::skip]
impl CallableAliasInventory {
pub(super) fn collect_object_literal_aliases(mut self, object: tree_sitter::Node<'_>, source: &CheckedSource, source_path: &ModuleSource<'_>, first_line: usize, callable_names: &HashSet<JavaScriptName>, wasm_type_names: &HashSet<JavaScriptName>, wasm_types: &WasmTypeInventory, wasm_namespace_bindings: &HashMap<JavaScriptName, ModuleSpecifier>, wasm_class_bindings: &HashMap<JavaScriptName, JavaScriptName>, wasm_instance_bindings: &HashMap<JavaScriptName, JavaScriptName>, scoped_wasm_namespaces: &[ScopedBinding], scoped_wasm_instances: &[ScopedBinding],) -> Self {
    let mut cursor = object.walk();
    for child in object.named_children(&mut cursor) {
        let pair = (child.kind() == "pair").then(|| {
            Some((
                child.child_by_field_name("key"),
                child.child_by_field_name("value"),
            ))
        });
        let shorthand = matches!(child.kind(), "shorthand_property_identifier" | "shorthand_property_identifier_pattern").then_some((Some(child), Some(child)));
        let Some((Some(key), Some(value))) = pair.flatten().or(shorthand) else {
            continue;
        };
        let ReferenceName::Static(property_name) = source.name(key) else {
            continue;
        };
        let callable_name = WasmMemberAliases::wasm_callable_member_name(
            value,
            source,
            source_path,
            callable_names,
            wasm_type_names,
            wasm_types,
            wasm_namespace_bindings,
            wasm_class_bindings,
            wasm_instance_bindings,
            scoped_wasm_namespaces,
            scoped_wasm_instances,
        ).ok()
        .or_else(|| {
            let ReferenceName::Static(name)=source.name(value) else {return None;};
            ((self.imported.contains(&name)
                && ScopedBinding::root_binding_is_visible(value, &name, source))
                || ScopedBinding::scoped_binding_is_visible(value, &name, source, &self.callables))
            .then_some(name)
        });
        if let Some(callable_name) = callable_name {
            if property_name != callable_name {
                self.lines.push(first_line + key.start_position().row);
            }
            if let Some(owner) = object
                .parent()
                .filter(|parent| parent.kind() == "variable_declarator")
                .and_then(|parent| parent.child_by_field_name("name"))
                && let ReferenceName::Static(owner_name) = source.name(owner)
                && let Ok(mut scoped) = ScopedBinding::from_declaration(owner, source, BindingProvenance::Callable)
            {
                scoped.name = owner_name.qualify(&property_name);
                self.callables.push(scoped);
            }
        }
    }
self
}
}

#[allow(clippy::too_many_arguments)]
impl CallableAliasInventory {
    pub(super) fn collect_object_literal_aliases_in_tree(
        mut self,
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        first_line: usize,
        callable_names: &HashSet<JavaScriptName>,
        wasm_type_names: &HashSet<JavaScriptName>,
        wasm_types: &WasmTypeInventory,
        wasm_namespace_bindings: &HashMap<JavaScriptName, ModuleSpecifier>,
        wasm_class_bindings: &HashMap<JavaScriptName, JavaScriptName>,
        wasm_instance_bindings: &HashMap<JavaScriptName, JavaScriptName>,
        scoped_wasm_namespaces: &[ScopedBinding],
        scoped_wasm_instances: &[ScopedBinding],
    ) -> Self {
        if node.kind() == "object" {
            self = self.collect_object_literal_aliases(
                node,
                source,
                source_path,
                first_line,
                callable_names,
                wasm_type_names,
                wasm_types,
                wasm_namespace_bindings,
                wasm_class_bindings,
                wasm_instance_bindings,
                scoped_wasm_namespaces,
                scoped_wasm_instances,
            );
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self = self.collect_object_literal_aliases_in_tree(
                child,
                source,
                source_path,
                first_line,
                callable_names,
                wasm_type_names,
                wasm_types,
                wasm_namespace_bindings,
                wasm_class_bindings,
                wasm_instance_bindings,
                scoped_wasm_namespaces,
                scoped_wasm_instances,
            );
        }
        self
    }
}

#[allow(clippy::too_many_arguments)]
#[rustfmt::skip]
impl WasmMemberAliases<'_> {
fn wasm_callable_member_name(value: tree_sitter::Node<'_>, source: &CheckedSource, source_path: &ModuleSource<'_>, callable_names: &HashSet<JavaScriptName>, wasm_type_names: &HashSet<JavaScriptName>, wasm_types: &WasmTypeInventory, wasm_namespace_bindings: &HashMap<JavaScriptName, ModuleSpecifier>, wasm_class_bindings: &HashMap<JavaScriptName, JavaScriptName>, wasm_instance_bindings: &HashMap<JavaScriptName, JavaScriptName>, scoped_wasm_namespaces: &[ScopedBinding], scoped_wasm_instances: &[ScopedBinding]) -> Result<JavaScriptName, MemberResolutionFailure> {
    let mut value = value.runtime_expression();
    if value.kind() == "sequence_expression" {
        let mut cursor = value.walk();
        let result = value.named_children(&mut cursor).last().ok_or(MemberResolutionFailure::UnknownCallable)?;
        return Self::wasm_callable_member_name(result, source, source_path, callable_names, wasm_type_names, wasm_types, wasm_namespace_bindings, wasm_class_bindings, wasm_instance_bindings, scoped_wasm_namespaces, scoped_wasm_instances);
    }
    if value.kind() == "assignment_expression" {
        let result = value.child_by_field_name("right").ok_or(MemberResolutionFailure::UnknownCallable)?;
        return Self::wasm_callable_member_name(result, source, source_path, callable_names, wasm_type_names, wasm_types, wasm_namespace_bindings, wasm_class_bindings, wasm_instance_bindings, scoped_wasm_namespaces, scoped_wasm_instances);
    }
    if matches!(value.kind(), "ternary_expression" | "binary_expression") {
        let mut cursor = value.walk();
        return MemberResolutionFailure::UnknownCallable.first_match(value.named_children(&mut cursor).map(|branch| {
            WasmMemberAliases::wasm_callable_member_name(
                branch,
                source,
                source_path,
                callable_names,
                wasm_type_names,
                wasm_types,
                wasm_namespace_bindings,
                wasm_class_bindings,
                wasm_instance_bindings,
                scoped_wasm_namespaces,
                scoped_wasm_instances,
            )
        }));
    }
    if value.kind() == "call_expression"
        && let Some(function) = value.child_by_field_name("function")
        && matches!(
            function.kind(),
            "member_expression" | "subscript_expression"
        )
        && matches!(source.member_name(function),ReferenceName::Static(name) if name=="bind")
        && let Some(bound) = function.child_by_field_name("object")
    {
        value = bound.runtime_expression();
    }
    if !matches!(value.kind(), "member_expression" | "subscript_expression") {
        return Err(MemberResolutionFailure::NotMember);
    }
    let namespace = value.child_by_field_name("object").ok_or(MemberResolutionFailure::MissingReceiver)?.runtime_expression();
    let ReferenceName::Static(callable_name) = source.member_name(value) else {return Err(MemberResolutionFailure::MissingName);};
    let receiver_type = WasmMemberAliases::wasm_receiver_type(
        namespace,
        source,
        source_path,
        wasm_type_names,
        wasm_namespace_bindings,
        wasm_class_bindings,
        wasm_instance_bindings,
        wasm_types,
        scoped_wasm_namespaces,
        scoped_wasm_instances,
    );
    let module = match source.module_load(namespace) {
        ModuleLoad::StaticImport(module)|ModuleLoad::StaticRequire(module)=>Ok(module),
        ModuleLoad::OtherCall => match source.name(namespace) {
            ReferenceName::Static(name) => match wasm_namespace_bindings.get(&name) {
                Some(module) if ScopedBinding::root_binding_is_visible(namespace,&name,source) => Ok(module.clone()),
                Some(_) | None => DynamicWasmAliases::scoped_wasm_module_visible(namespace,&name,source,scoped_wasm_namespaces),
            },
            _=>Err(AliasResolutionFailure::NotModuleLoad),
        },
        ModuleLoad::Incomplete | ModuleLoad::ShadowedRequire | ModuleLoad::Dynamic => Err(AliasResolutionFailure::NotModuleLoad),
    };
    let is_callable = receiver_type.as_ref().is_ok_and(|wasm_type| {
        wasm_types
            .methods
            .get(wasm_type)
            .is_some_and(|methods| methods.contains(&callable_name))
    }) || module.as_ref()
        .is_ok_and(|module| {
            callable_names.contains(&callable_name)
                && WasmModuleSources::is_wasm_callable_export(module, &callable_name, source_path)
        });
    if is_callable { return Ok(callable_name); }
    let mut failure = MemberResolutionFailure::UnknownCallable;
    if let Err(error) = receiver_type {
        failure = failure.retain_cause(error);
    }
    if let Err(error) = module {
        failure = failure.retain_cause(MemberResolutionFailure::Alias(error));
    }
    Err(failure)
}
}

#[allow(clippy::too_many_arguments)]
impl WasmMemberAliases<'_> {
    pub(super) fn wasm_receiver_type(
        receiver: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        wasm_type_names: &HashSet<JavaScriptName>,
        wasm_namespace_bindings: &HashMap<JavaScriptName, ModuleSpecifier>,
        wasm_class_bindings: &HashMap<JavaScriptName, JavaScriptName>,
        wasm_instance_bindings: &HashMap<JavaScriptName, JavaScriptName>,
        wasm_types: &WasmTypeInventory,
        scoped_wasm_namespaces: &[ScopedBinding],
        scoped_wasm_instances: &[ScopedBinding],
    ) -> Result<JavaScriptName, MemberResolutionFailure> {
        let receiver = receiver.runtime_expression();
        if receiver.kind() == "new_expression"
            && let Some(constructor) = receiver.child_by_field_name("constructor")
            && let Ok(wasm_type) = DynamicWasmAliases::constructor_wasm_class(
                constructor,
                source,
                wasm_class_bindings,
                wasm_namespace_bindings,
                scoped_wasm_namespaces,
                wasm_type_names,
            )
        {
            return Ok(wasm_type);
        }
        if receiver.kind() == "call_expression"
            && let Some(function) = receiver.child_by_field_name("function")
            && matches!(
                function.kind(),
                "member_expression" | "subscript_expression"
            )
            && let Some(object) = function.child_by_field_name("object")
            && let ReferenceName::Static(name) = source.member_name(function)
            && DynamicWasmAliases::wasm_module_specifier(
                object,
                source,
                source_path,
                wasm_namespace_bindings,
                scoped_wasm_namespaces,
            )
            .is_ok_and(|module| {
                WasmModuleSources::is_wasm_callable_export(&module, &name, source_path)
            })
            && let Some(returned) = wasm_types.free_returns.get(&name)
            && wasm_type_names.contains(returned)
        {
            return Ok(returned.clone());
        }
        if receiver.kind() == "call_expression"
            && let Some(function) = receiver.child_by_field_name("function")
            && matches!(
                function.kind(),
                "member_expression" | "subscript_expression"
            )
            && let Some(object) = function.child_by_field_name("object")
            && let Ok(owner) = WasmMemberAliases::wasm_receiver_type(
                object,
                source,
                source_path,
                wasm_type_names,
                wasm_namespace_bindings,
                wasm_class_bindings,
                wasm_instance_bindings,
                wasm_types,
                scoped_wasm_namespaces,
                scoped_wasm_instances,
            )
            && let ReferenceName::Static(method) = source.member_name(function)
            && let Some(returned) = wasm_types.returns.get(&(owner, method))
            && wasm_type_names.contains(returned)
        {
            return Ok(returned.clone());
        }
        let ReferenceName::Static(ref name) = source.name(receiver) else {
            return Self::namespace_member_wasm_type(
                receiver,
                source,
                source_path,
                wasm_type_names,
                wasm_namespace_bindings,
                scoped_wasm_namespaces,
            );
        };
        if let Ok(class) = DynamicWasmAliases::scoped_wasm_type_visible(
            receiver,
            name,
            source,
            scoped_wasm_instances,
        ) {
            return Ok(class);
        }
        match wasm_class_bindings
            .get(name)
            .or_else(|| wasm_instance_bindings.get(name))
        {
            Some(class) if ScopedBinding::root_binding_is_visible(receiver, name, source) => {
                Ok(class.clone())
            }
            Some(_) | None => Self::namespace_member_wasm_type(
                receiver,
                source,
                source_path,
                wasm_type_names,
                wasm_namespace_bindings,
                scoped_wasm_namespaces,
            ),
        }
    }
}

impl WasmMemberAliases<'_> {
    fn namespace_member_wasm_type(
        expression: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        wasm_type_names: &HashSet<JavaScriptName>,
        wasm_namespace_bindings: &HashMap<JavaScriptName, ModuleSpecifier>,
        scoped_wasm_namespaces: &[ScopedBinding],
    ) -> Result<JavaScriptName, MemberResolutionFailure> {
        if !matches!(
            expression.kind(),
            "member_expression" | "subscript_expression"
        ) {
            return Err(MemberResolutionFailure::UnknownReceiver);
        }
        let namespace = expression
            .child_by_field_name("object")
            .ok_or(MemberResolutionFailure::MissingReceiver)?;
        let ReferenceName::Static(wasm_type) = source.member_name(expression) else {
            return Err(MemberResolutionFailure::MissingName);
        };
        if !wasm_type_names.contains(&wasm_type) {
            return Err(MemberResolutionFailure::UnknownReceiver);
        }
        let module = DynamicWasmAliases::wasm_module_specifier(
            namespace,
            source,
            source_path,
            wasm_namespace_bindings,
            scoped_wasm_namespaces,
        )?;
        if WasmModuleSources::is_wasm_export(&module, &wasm_type, source_path) {
            Ok(wasm_type)
        } else {
            Err(MemberResolutionFailure::UnknownReceiver)
        }
    }
}

#[derive(Default)]
pub(super) struct CallableAliasInventory {
    pub(super) callables: Vec<ScopedBinding>,
    pub(super) imported: HashSet<JavaScriptName>,
    pub(super) lines: Vec<usize>,
}
#[derive(Clone, Copy)]
pub(super) enum AliasDescent {
    Descend,
    Complete,
}
impl From<bool> for AliasDescent {
    fn from(matched: bool) -> Self {
        if matched {
            Self::Complete
        } else {
            Self::Descend
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum MemberResolutionFailure {
    #[error("not a member expression")]
    NotMember,
    #[error("missing receiver")]
    MissingReceiver,
    #[error("missing member name")]
    MissingName,
    #[error("unknown callable")]
    UnknownCallable,
    #[error("unknown receiver")]
    UnknownReceiver,
    #[error("{0}")]
    Alias(#[from] AliasResolutionFailure),
}

impl SyntaxSearch for MemberResolutionFailure {}
