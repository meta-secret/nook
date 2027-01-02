use crate::javascript_references::{
    CheckedSource, ImportStatement, JavaScriptName, ModuleSpecifier, NamespaceImport,
    ReferenceName, TypeAnnotation,
};
use crate::javascript_scopes::BindingProvenance;
use crate::scan_error::SyntaxSearch;
use crate::typescript_runtime::TypeScriptRuntimeNode;
pub struct WasmInstanceFactories<'scan> {
    pub node: tree_sitter::Node<'scan>,
    pub source: &'scan CheckedSource,
    pub wasm_class_bindings: &'scan HashMap<JavaScriptName, JavaScriptName>,
    pub factories: Vec<ScopedBinding>,
}
use crate::wasm_module_sources::inputs::ModuleSource;
use std::collections::{HashMap, HashSet};

use crate::javascript_scopes::ScopedBinding;
use crate::wasm_module_sources::WasmModuleSources;

impl WasmInstanceFactories<'_> {
    pub fn collect_wasm_instance_factories(self) -> Vec<ScopedBinding> {
        let Self {
            node,
            source,
            wasm_class_bindings,
            mut factories,
        } = self;
        if matches!(
            node.kind(),
            "function_declaration"
                | "generator_function_declaration"
                | "function_expression"
                | "generator_function"
                | "arrow_function"
        ) && let Some(wasm_type) = node
            .child_by_field_name("return_type")
            .and_then(|return_type| {
                WasmInstanceFactories::referenced_wasm_class(
                    return_type,
                    source,
                    wasm_class_bindings,
                )
                .ok()
            })
            .or_else(|| {
                WasmInstanceFactories::inferred_wasm_class(node, source, wasm_class_bindings).ok()
            })
            && let Ok(binding) = WasmInstanceFactories::callable_declaration_binding(node)
            && let Ok(mut factory) = ScopedBinding::from_declaration(
                binding,
                source,
                BindingProvenance::Class(wasm_type),
            )
        {
            if matches!(
                node.kind(),
                "function_declaration" | "generator_function_declaration"
            ) {
                if let Some(scope) = node.parent() {
                    factory.scope_start = scope.start_byte();
                    factory.scope_end = scope.end_byte();
                }
                factory.declaration_end = factory.scope_start;
            }
            factories.push(factory);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            factories = (WasmInstanceFactories {
                node: child,
                source,
                wasm_class_bindings,
                factories,
            })
            .collect_wasm_instance_factories();
        }
        factories
    }
}

#[rustfmt::skip]
impl WasmInstanceFactories<'_> {
fn inferred_wasm_class(function: tree_sitter::Node<'_>, source: &CheckedSource, classes: &HashMap<JavaScriptName, JavaScriptName>) -> Result<JavaScriptName, FactoryResolutionFailure> {
    let body = function.child_by_field_name("body").ok_or(FactoryResolutionFailure::MissingBody)?;
    if body.kind() == "statement_block" { Self::find_returned_wasm_class(body, source, classes) } else { Self::constructed_wasm_class(body, source, classes) }
}
}

#[rustfmt::skip]
impl WasmInstanceFactories<'_> {
fn find_returned_wasm_class(node: tree_sitter::Node<'_>, source: &CheckedSource, classes: &HashMap<JavaScriptName, JavaScriptName>) -> Result<JavaScriptName, FactoryResolutionFailure> {
    if node.kind() == "return_statement" { return Self::constructed_wasm_class(node, source, classes); }
    if matches!(node.kind(), "function_declaration" | "function_expression" | "generator_function_declaration" | "generator_function" | "arrow_function") { return Err(FactoryResolutionFailure::NestedFunction); }
    let mut cursor = node.walk();
    FactoryResolutionFailure::NoConstructedClass.first_match(
        node.named_children(&mut cursor).map(|child| Self::find_returned_wasm_class(child, source, classes))
    )
}
}

#[rustfmt::skip]
impl WasmInstanceFactories<'_> {
fn constructed_wasm_class(node: tree_sitter::Node<'_>, source: &CheckedSource, classes: &HashMap<JavaScriptName, JavaScriptName>) -> Result<JavaScriptName, FactoryResolutionFailure> {
    if node.kind() == "new_expression" {
        let constructor = node.child_by_field_name("constructor").ok_or(FactoryResolutionFailure::MissingBinding)?;
        let ReferenceName::Static(name)=source.name(constructor) else {return Err(FactoryResolutionFailure::UnboundClass);};
        return classes.get(&name).cloned().ok_or(FactoryResolutionFailure::UnboundClass);
    }
    let mut cursor = node.walk();
    FactoryResolutionFailure::NoConstructedClass.first_match(
        node.named_children(&mut cursor).map(|child| Self::constructed_wasm_class(child, source, classes))
    )
}
}

#[rustfmt::skip]
impl WasmInstanceFactories<'_> {
pub(super) fn collect_typed_wasm_instances(node: tree_sitter::Node<'_>, source: &CheckedSource, classes: &HashMap<JavaScriptName, JavaScriptName>, mut instances: Vec<ScopedBinding>) -> Vec<ScopedBinding> {
    if matches!(node.kind(), "required_parameter" | "optional_parameter" | "public_field_definition")
        && let Some(binding) = node.child_by_field_name("name").or_else(|| node.child_by_field_name("pattern"))
        && let Some(annotation) = node.child_by_field_name("type").or_else(|| {
            let mut cursor = node.walk();
            node.named_children(&mut cursor)
                .find(|child| child.kind() == "type_annotation")
        })
        && let TypeAnnotation::Plain(name)=source.annotation(annotation)
        && let Some(wasm_type) = classes.get(&name)
        && let Ok(mut scoped) = ScopedBinding::from_declaration(binding, source, BindingProvenance::Class(wasm_type.clone()))
    {
        if node.kind() == "public_field_definition"
            && let ReferenceName::Static(name) = source.name(binding)
        {
            scoped.name = JavaScriptName::from("this").qualify(&name);
            if let Some(body) = node.parent() {
                scoped.scope_start = body.start_byte();
                scoped.scope_end = body.end_byte();
            }
        }
        instances.push(scoped);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        instances = WasmInstanceFactories::collect_typed_wasm_instances(child, source, classes, instances);
    }
instances
}
}

impl WasmInstanceFactories<'_> {
    pub(super) fn collect_imported_wasm_instance_factories(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        wasm_type_names: &HashSet<JavaScriptName>,
        called_bindings: &HashSet<JavaScriptName>,
        mut factories: HashMap<JavaScriptName, JavaScriptName>,
    ) -> HashMap<JavaScriptName, JavaScriptName> {
        if node.kind() == "import_statement"
            && let ImportStatement::Static(import) = source.import_statement(node)
        {
            let module = ModuleSpecifier::from(import);
            if let Ok(local) = WasmInstanceFactories::default_import_binding(node, source)
                && called_bindings.contains(&local)
                && let Ok(wasm_type) = WasmModuleSources::wasm_factory_return_type(
                    &module,
                    &"default".into(),
                    source_path,
                    wasm_type_names,
                )
            {
                factories.insert(local, wasm_type);
            }
            factories = WasmInstanceFactories::collect_imported_factory_specifiers(
                node,
                source,
                source_path,
                &module,
                wasm_type_names,
                called_bindings,
                factories,
            );
            return factories;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            factories = WasmInstanceFactories::collect_imported_wasm_instance_factories(
                child,
                source,
                source_path,
                wasm_type_names,
                called_bindings,
                factories,
            );
        }
        factories
    }
}

impl WasmInstanceFactories<'_> {
    fn default_import_binding(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
    ) -> Result<JavaScriptName, FactoryResolutionFailure> {
        match source.default_import(node) {
            ReferenceName::Static(binding) if !node.is_type_only_import() => Ok(binding),
            _ => Err(FactoryResolutionFailure::NotDefaultImport),
        }
    }
}

#[allow(clippy::too_many_arguments)]
impl WasmInstanceFactories<'_> {
    fn collect_imported_factory_specifiers(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        source_path: &ModuleSource<'_>,
        module: &ModuleSpecifier,
        wasm_type_names: &HashSet<JavaScriptName>,
        called_bindings: &HashSet<JavaScriptName>,
        mut factories: HashMap<JavaScriptName, JavaScriptName>,
    ) -> HashMap<JavaScriptName, JavaScriptName> {
        if node.kind() == "namespace_import"
            && let NamespaceImport::Bound(local) = source.namespace_import(node)
        {
            for called in called_bindings {
                let ReferenceName::Static(imported) = called.member_of(&local) else {
                    continue;
                };
                if let Ok(wasm_type) = WasmModuleSources::wasm_factory_return_type(
                    module,
                    &imported,
                    source_path,
                    wasm_type_names,
                ) {
                    factories.insert(called.clone(), wasm_type);
                }
            }
            return factories;
        }
        if node.kind() == "import_specifier"
            && !node.is_type_only_import()
            && let Some(imported_node) = node.child_by_field_name("name")
            && let ReferenceName::Static(imported_name) = source.name(imported_node)
        {
            let local_node = node.child_by_field_name("alias").unwrap_or(imported_node);
            if let ReferenceName::Static(local_name) = source.name(local_node)
                && called_bindings.contains(&local_name)
                && let Ok(wasm_type) = WasmModuleSources::wasm_factory_return_type(
                    module,
                    &imported_name,
                    source_path,
                    wasm_type_names,
                )
            {
                factories.insert(local_name, wasm_type);
            }
            return factories;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            factories = WasmInstanceFactories::collect_imported_factory_specifiers(
                child,
                source,
                source_path,
                module,
                wasm_type_names,
                called_bindings,
                factories,
            );
        }
        factories
    }
}

impl WasmInstanceFactories<'_> {
    pub(super) fn collect_member_alias_receiver_names(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        callable_names: &HashSet<JavaScriptName>,
        mut receivers: HashSet<JavaScriptName>,
    ) -> HashSet<JavaScriptName> {
        if matches!(node.kind(), "variable_declarator" | "assignment_expression")
            && let Some(value) = node
                .child_by_field_name("value")
                .or_else(|| node.child_by_field_name("right"))
            && let value = value.runtime_expression()
            && matches!(value.kind(), "member_expression" | "subscript_expression")
            && let Some(object) = value.child_by_field_name("object")
            && object.kind() == "identifier"
            && let ReferenceName::Static(callable_name) = source.member_name(value)
            && callable_names.contains(&callable_name)
            && let ReferenceName::Static(receiver_name) = source.name(object)
        {
            receivers.insert(receiver_name);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            receivers = WasmInstanceFactories::collect_member_alias_receiver_names(
                child,
                source,
                callable_names,
                receivers,
            );
        }
        receivers
    }
}

impl WasmInstanceFactories<'_> {
    pub(super) fn collect_factory_calls_for_receivers(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        receivers: &HashSet<JavaScriptName>,
        mut called_bindings: HashSet<JavaScriptName>,
    ) -> HashSet<JavaScriptName> {
        if matches!(node.kind(), "member_expression" | "subscript_expression")
            && let Some(object) = node.child_by_field_name("object")
            && let Ok(factory_name) = WasmInstanceFactories::called_identifier(object, source)
        {
            called_bindings.insert(factory_name);
        }
        if matches!(node.kind(), "variable_declarator" | "assignment_expression")
            && let Some(binding) = node
                .child_by_field_name("name")
                .or_else(|| node.child_by_field_name("left"))
            && let ReferenceName::Static(binding_name) = source.name(binding)
            && receivers.contains(&binding_name)
            && let Some(value) = node
                .child_by_field_name("value")
                .or_else(|| node.child_by_field_name("right"))
            && let Ok(factory_name) = WasmInstanceFactories::called_identifier(value, source)
        {
            called_bindings.insert(factory_name);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            called_bindings = WasmInstanceFactories::collect_factory_calls_for_receivers(
                child,
                source,
                receivers,
                called_bindings,
            );
        }
        called_bindings
    }
}

impl WasmInstanceFactories<'_> {
    fn called_identifier(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
    ) -> Result<JavaScriptName, FactoryResolutionFailure> {
        let node = node.runtime_expression();
        if node.kind() == "await_expression" {
            let mut cursor = node.walk();
            return FactoryResolutionFailure::NotInvocation.first_match(
                node.named_children(&mut cursor)
                    .map(|child| Self::called_identifier(child, source)),
            );
        }
        if node.kind() != "call_expression" {
            return Err(FactoryResolutionFailure::NotInvocation);
        }
        let function = node
            .child_by_field_name("function")
            .ok_or(FactoryResolutionFailure::MissingBinding)?;
        if !matches!(function.kind(), "identifier" | "member_expression") {
            return Err(FactoryResolutionFailure::NotInvocation);
        }
        match source.name(function) {
            ReferenceName::Static(name) => Ok(name),
            _ => Err(FactoryResolutionFailure::NotInvocation),
        }
    }
}

impl WasmInstanceFactories<'_> {
    fn callable_declaration_binding(
        node: tree_sitter::Node<'_>,
    ) -> Result<tree_sitter::Node<'_>, FactoryResolutionFailure> {
        if let Some(name) = node.child_by_field_name("name") {
            return Ok(name);
        }
        let declarator = node
            .parent()
            .ok_or(FactoryResolutionFailure::MissingBinding)?;
        if declarator.kind() != "variable_declarator" {
            return Err(FactoryResolutionFailure::MissingBinding);
        }
        declarator
            .child_by_field_name("name")
            .ok_or(FactoryResolutionFailure::MissingBinding)
    }
}

impl WasmInstanceFactories<'_> {
    fn referenced_wasm_class(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        wasm_class_bindings: &HashMap<JavaScriptName, JavaScriptName>,
    ) -> Result<JavaScriptName, FactoryResolutionFailure> {
        let actual = match source.annotation(node) {
            TypeAnnotation::Plain(name) | TypeAnnotation::Promise(name) => name,
            TypeAnnotation::Other | TypeAnnotation::Incomplete => {
                return Err(FactoryResolutionFailure::UnboundClass);
            }
        };
        wasm_class_bindings
            .get(&actual)
            .cloned()
            .ok_or(FactoryResolutionFailure::UnboundClass)
    }
}

#[derive(Debug, thiserror::Error)]
enum FactoryResolutionFailure {
    #[error("missing factory body")]
    MissingBody,
    #[error("nested function")]
    NestedFunction,
    #[error("no constructed class")]
    NoConstructedClass,
    #[error("missing factory binding")]
    MissingBinding,
    #[error("unbound WASM class")]
    UnboundClass,
    #[error("not a default import")]
    NotDefaultImport,
    #[error("not a factory invocation")]
    NotInvocation,
}

impl SyntaxSearch for FactoryResolutionFailure {}
