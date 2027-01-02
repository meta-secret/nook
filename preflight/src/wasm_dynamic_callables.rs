use crate::javascript_references::{
    CheckedSource, JavaScriptName, ModuleLoad, ModuleSpecifier, ReferenceName,
};
use crate::javascript_scopes::BindingProvenance;
use crate::javascript_scopes::ScopeAdmissionFailure;
pub struct DynamicWasmCallables<'scan> {
    pub node: tree_sitter::Node<'scan>,
    pub source: &'scan CheckedSource,
    pub source_path: &'scan ModuleSource<'scan>,
    pub callable_names: &'scan HashSet<JavaScriptName>,
    pub wasm_namespace_bindings: &'scan HashMap<JavaScriptName, ModuleSpecifier>,
    pub state: ScopedCallableInventory,
    pub first_line: usize,
}
use crate::wasm_module_sources::inputs::ModuleSource;
use std::collections::{HashMap, HashSet};

use crate::javascript_scopes::ScopedBinding;
use crate::wasm_dynamic_aliases::DynamicWasmAliases;
use crate::wasm_module_sources::WasmModuleSources;

impl DynamicWasmCallables<'_> {
    pub fn collect_scoped_dynamic_callable_bindings(self) -> ScopedCallableInventory {
        let Self {
            node,
            source,
            source_path,
            callable_names,
            wasm_namespace_bindings,
            mut state,
            first_line,
        } = self;
        state = state.collect_assigned_pattern(
            node,
            source,
            source_path,
            callable_names,
            wasm_namespace_bindings,
            first_line,
        );
        state = state.collect_import_callback_pattern(
            node,
            source,
            source_path,
            callable_names,
            first_line,
        );
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            state = (DynamicWasmCallables {
                node: child,
                source,
                source_path,
                callable_names,
                wasm_namespace_bindings,
                state,
                first_line,
            })
            .collect_scoped_dynamic_callable_bindings();
        }
        state
    }
}
#[derive(Default)]
pub(super) struct ScopedCallableInventory {
    pub(super) scoped_wasm_namespaces: Vec<ScopedBinding>,
    pub(super) bindings: Vec<ScopedBinding>,
    pub(super) lines: Vec<usize>,
}

#[allow(clippy::too_many_arguments)]
impl ScopedCallableInventory {
    fn collect_assigned_pattern(
        mut self,
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        callable_names: &HashSet<JavaScriptName>,
        wasm_namespace_bindings: &HashMap<JavaScriptName, ModuleSpecifier>,
        first_line: usize,
    ) -> Self {
        if !matches!(node.kind(), "variable_declarator" | "assignment_expression") {
            return self;
        }
        let (Some(pattern), Some(value)) = (
            node.child_by_field_name("name")
                .or_else(|| node.child_by_field_name("left")),
            node.child_by_field_name("value")
                .or_else(|| node.child_by_field_name("right")),
        ) else {
            return self;
        };
        if pattern.kind() != "object_pattern" {
            return self;
        }
        let Ok(module) = DynamicWasmAliases::wasm_module_specifier(
            value,
            source,
            source_path,
            wasm_namespace_bindings,
            &self.scoped_wasm_namespaces,
        ) else {
            return self;
        };
        let context = PatternContext {
            source,
            source_path,
            callable_names,
            module: &module,
            first_line,
            binding: BindingContext::Declaration,
        };
        self = self.record_callable_pattern_bindings(pattern, &context);
        self
    }
}

#[allow(clippy::too_many_arguments)]
impl ScopedCallableInventory {
    fn collect_import_callback_pattern(
        mut self,
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        callable_names: &HashSet<JavaScriptName>,
        first_line: usize,
    ) -> Self {
        if node.kind() != "call_expression" {
            return self;
        }
        let Some(function) = node.child_by_field_name("function") else {
            return self;
        };
        if !matches!(
            function.kind(),
            "member_expression" | "subscript_expression"
        ) || !matches!(source.member_name(function), ReferenceName::Static(name) if name == "then")
        {
            return self;
        }
        let Some(receiver) = function.child_by_field_name("object") else {
            return self;
        };
        let module = match source.module_load(receiver) {
            ModuleLoad::StaticImport(module) | ModuleLoad::StaticRequire(module) => module,
            ModuleLoad::Dynamic
            | ModuleLoad::Incomplete
            | ModuleLoad::ShadowedRequire
            | ModuleLoad::OtherCall => return self,
        };
        if !(WasmModuleSources {
            module: &module,
            source_path,
        })
        .is_wasm_callable_source()
        {
            return self;
        }
        let Some(arguments) = node.child_by_field_name("arguments") else {
            return self;
        };
        let context = PatternContext {
            source,
            source_path,
            callable_names,
            module: &module,
            first_line,
            binding: BindingContext::Parameter,
        };
        let mut cursor = arguments.walk();
        for callback in arguments.named_children(&mut cursor) {
            let Some(parameters) = callback.child_by_field_name("parameters") else {
                continue;
            };
            let mut parameter_cursor = parameters.walk();
            for parameter in parameters.named_children(&mut parameter_cursor) {
                let pattern = parameter
                    .child_by_field_name("pattern")
                    .unwrap_or(parameter);
                if pattern.kind() == "object_pattern" {
                    self = self.record_callable_pattern_bindings(pattern, &context);
                } else if pattern.kind() == "identifier"
                    && let Ok(namespace) = DynamicWasmCallables::scoped_parameter_binding(
                        pattern,
                        source,
                        BindingProvenance::Module(module.clone()),
                    )
                {
                    self.scoped_wasm_namespaces.push(namespace);
                }
            }
        }
        self
    }
}

struct PatternContext<'a> {
    source: &'a CheckedSource,
    source_path: &'a ModuleSource<'a>,
    callable_names: &'a HashSet<JavaScriptName>,
    module: &'a ModuleSpecifier,
    first_line: usize,
    binding: BindingContext,
}

impl ScopedCallableInventory {
    fn record_callable_pattern_bindings(
        mut self,
        pattern: tree_sitter::Node<'_>,
        context: &PatternContext<'_>,
    ) -> Self {
        let mut cursor = pattern.walk();
        for child in pattern.named_children(&mut cursor) {
            let PatternBinding::Pair { authored, binding } = PatternBinding::from(child) else {
                continue;
            };
            let ReferenceName::Static(authored_name) = context.source.name(authored) else {
                continue;
            };
            if !context.callable_names.contains(&authored_name)
                || !WasmModuleSources::is_wasm_callable_export(
                    context.module,
                    &authored_name,
                    context.source_path,
                )
            {
                continue;
            }
            if let ReferenceName::Static(binding_name) = context.source.name(binding)
                && binding_name != authored_name
            {
                self.lines
                    .push(context.first_line + authored.start_position().row);
            }
            let scoped = if matches!(context.binding, BindingContext::Parameter) {
                DynamicWasmCallables::scoped_parameter_binding(
                    binding,
                    context.source,
                    BindingProvenance::Callable,
                )
            } else {
                ScopedBinding::from_declaration(
                    binding,
                    context.source,
                    BindingProvenance::Callable,
                )
            };
            if let Ok(scoped) = scoped {
                self.bindings.push(scoped);
            }
        }
        self
    }
}

impl<'tree> From<tree_sitter::Node<'tree>> for PatternBinding<'tree> {
    fn from(child: tree_sitter::Node<'tree>) -> Self {
        match child.kind() {
            "pair_pattern" => match (
                child.child_by_field_name("key"),
                child.child_by_field_name("value"),
            ) {
                (Some(authored), Some(binding)) => Self::Pair { authored, binding },
                _ => Self::Unsupported,
            },
            "shorthand_property_identifier_pattern" => Self::Pair {
                authored: child,
                binding: child,
            },
            "object_assignment_pattern" => match child.child_by_field_name("left") {
                Some(binding) => Self::Pair {
                    authored: binding,
                    binding,
                },
                None => Self::Unsupported,
            },
            _ => Self::Unsupported,
        }
    }
}

impl DynamicWasmCallables<'_> {
    fn scoped_parameter_binding(
        binding: tree_sitter::Node<'_>,
        source: &CheckedSource,
        provenance: BindingProvenance,
    ) -> Result<ScopedBinding, ScopeAdmissionFailure> {
        let ReferenceName::Static(name) = source.name(binding) else {
            return Err(ScopeAdmissionFailure::UnsupportedBinding);
        };
        let mut ancestor = binding.parent();
        while let Some(function) = ancestor {
            if matches!(
                function.kind(),
                "arrow_function" | "function_expression" | "generator_function"
            ) {
                let body = function
                    .child_by_field_name("body")
                    .ok_or(ScopeAdmissionFailure::MissingFunctionBody)?;
                return Ok(ScopedBinding {
                    name,
                    scope_start: body.start_byte(),
                    scope_end: body.end_byte(),
                    declaration_end: body.start_byte(),
                    provenance,
                });
            }
            ancestor = function.parent();
        }
        Err(ScopeAdmissionFailure::NoEnclosingScope)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BindingContext {
    Declaration,
    Parameter,
}

enum PatternBinding<'tree> {
    Pair {
        authored: tree_sitter::Node<'tree>,
        binding: tree_sitter::Node<'tree>,
    },
    Unsupported,
}
