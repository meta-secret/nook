use super::{
    AliasResolutionFailure, DynamicWasmAliases, HashMap, HashSet, JavaScriptLiteral, ScopedBinding,
    WASM_MANAGER_ACCESSOR, WasmModuleSources, WasmTypeInventory,
};
use crate::javascript_scopes::BindingProvenance;
use crate::javascript_scopes::Invocation;
use crate::javascript_scopes::VisibleBinding;
use crate::scan_error::SyntaxSearch;
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_module_sources::inputs::ModuleSource;

impl DynamicWasmAliases<'_> {
    pub(super) fn dynamic_namespace_binding(
        binding: tree_sitter::Node<'_>,
        value: tree_sitter::Node<'_>,
        source: &str,
        source_path: &ModuleSource<'_>,
        wasm_namespace_bindings: &HashMap<String, String>,
        scoped_wasm_namespaces: &[ScopedBinding],
    ) -> Result<ScopedBinding, AliasResolutionFailure> {
        let reference = binding;
        let binding = match Self::declared_binding(binding, source) {
            Ok(declaration) => declaration,
            Err(
                AliasResolutionFailure::UnsupportedBinding
                | AliasResolutionFailure::UnresolvedBinding,
            ) => binding,
            Err(error) => return Err(error),
        };
        if binding.kind() != "identifier" {
            return Err(AliasResolutionFailure::UnresolvedBinding);
        }
        let module = DynamicWasmAliases::wasm_module_specifier(
            value,
            source,
            source_path,
            wasm_namespace_bindings,
            scoped_wasm_namespaces,
        )?;
        let mut scoped =
            ScopedBinding::from_declaration(binding, source, BindingProvenance::Module(module))?;
        if let Invocation::CompletesAt(invocation_end) =
            ScopedBinding::deferred_invocation_end(reference, &scoped, source)
        {
            scoped.declaration_end = invocation_end;
        }
        Ok(scoped)
    }
}

#[allow(clippy::too_many_arguments)]
#[rustfmt::skip]
impl DynamicWasmAliases<'_> {
pub(super) fn wasm_instance_binding(binding: tree_sitter::Node<'_>, value: tree_sitter::Node<'_>, source: &str, source_path: &ModuleSource<'_>, wasm_types: &WasmTypeInventory, wasm_class_bindings: &HashMap<String, String>, wasm_namespace_bindings: &HashMap<String, String>, scoped_wasm_namespaces: &[ScopedBinding], wasm_type_names: &HashSet<String>, wasm_instance_factories: &HashMap<String, String>, scoped_wasm_factories: &[ScopedBinding], scoped_wasm_runtime_receivers: &[ScopedBinding], wasm_instance_bindings: &HashMap<String, String>, scoped_wasm_instances: &[ScopedBinding]) -> Result<ScopedBinding, AliasResolutionFailure> {
    let reference = binding;
    let binding = match Self::declared_binding(binding, source) {
        Ok(declaration) => declaration,
        Err(AliasResolutionFailure::UnsupportedBinding | AliasResolutionFailure::UnresolvedBinding) => binding,
        Err(error) => return Err(error),
    };
    if !matches!(
        binding.kind(),
        "identifier" | "member_expression" | "subscript_expression"
    ) {
        return Err(AliasResolutionFailure::UnsupportedBinding);
    }
    let wasm_type = DynamicWasmAliases::value_is_wasm_instance(value, source, source_path, wasm_types, wasm_class_bindings, wasm_namespace_bindings, scoped_wasm_namespaces, wasm_type_names, wasm_instance_factories, scoped_wasm_factories, scoped_wasm_runtime_receivers, wasm_instance_bindings, scoped_wasm_instances)?;
    let mut scoped = ScopedBinding::from_declaration(binding, source, BindingProvenance::Class(wasm_type))?;
    if let Invocation::CompletesAt(invocation_end) = ScopedBinding::deferred_invocation_end(reference, &scoped, source) {
        scoped.declaration_end = invocation_end;
    }
    Ok(scoped)
}
}

impl DynamicWasmAliases<'_> {
    pub(super) fn declared_binding<'a>(
        reference: tree_sitter::Node<'a>,
        source: &str,
    ) -> Result<tree_sitter::Node<'a>, AliasResolutionFailure> {
        if reference.kind() != "identifier" {
            return Err(AliasResolutionFailure::UnsupportedBinding);
        }
        if reference.parent().is_some_and(|parent| {
            parent.kind() == "variable_declarator"
                && parent
                    .child_by_field_name("name")
                    .is_some_and(|binding| binding.id() == reference.id())
        }) {
            return Ok(reference);
        }
        let name = (JavaScriptLiteral {
            node: reference,
            source,
        })
        .semantic_javascript_name()?;
        let mut root = reference;
        while let Some(parent) = root.parent() {
            root = parent;
        }
        DynamicWasmAliases::find_declared_binding(root, reference, &name, source)
    }
}

impl DynamicWasmAliases<'_> {
    pub(super) fn find_declared_binding<'a>(
        node: tree_sitter::Node<'a>,
        reference: tree_sitter::Node<'_>,
        name: &str,
        source: &str,
    ) -> Result<tree_sitter::Node<'a>, AliasResolutionFailure> {
        if node.kind() == "variable_declarator"
            && let Some(binding) = node.child_by_field_name("name")
            && (JavaScriptLiteral {
                node: binding,
                source,
            })
            .semantic_javascript_name()?
                == name
        {
            let scoped =
                ScopedBinding::from_declaration(binding, source, BindingProvenance::Callable)?;
            if ScopedBinding::deferred_assignment_executes(reference, &scoped, source)
                && ScopedBinding::scoped_binding_is_visible(reference, name, source, &[scoped])
            {
                return Ok(binding);
            }
        }
        let mut cursor = node.walk();
        AliasResolutionFailure::UnresolvedBinding.first_match(
            node.named_children(&mut cursor).map(|child| {
                DynamicWasmAliases::find_declared_binding(child, reference, name, source)
            }),
        )
    }
}

#[allow(clippy::too_many_arguments)]
#[rustfmt::skip]
impl DynamicWasmAliases<'_> {
pub(super) fn value_is_wasm_instance(value: tree_sitter::Node<'_>, source: &str, source_path: &ModuleSource<'_>, wasm_types: &WasmTypeInventory, wasm_class_bindings: &HashMap<String, String>, wasm_namespace_bindings: &HashMap<String, String>, scoped_wasm_namespaces: &[ScopedBinding], wasm_type_names: &HashSet<String>, wasm_instance_factories: &HashMap<String, String>, scoped_wasm_factories: &[ScopedBinding], scoped_wasm_runtime_receivers: &[ScopedBinding], wasm_instance_bindings: &HashMap<String, String>, scoped_wasm_instances: &[ScopedBinding]) -> Result<String, AliasResolutionFailure> {
    let value = value.runtime_expression();
    if value.kind() == "identifier" {
        let name = value.utf8_text(source.as_bytes())?;
        if let Ok(wasm_type) =
            DynamicWasmAliases::scoped_wasm_type_visible(value, name, source, scoped_wasm_instances)
        {
            return Ok(wasm_type);
        }
        if let Some(wasm_type) = wasm_instance_bindings.get(name)
            && ScopedBinding::root_binding_is_visible(value, name, source)
        {
            return Ok(wasm_type.clone());
        }
    }
    if value.kind() == "new_expression"
        && let Some(constructor) = value.child_by_field_name("constructor")
    {
        return DynamicWasmAliases::constructor_wasm_class(
            constructor,
            source,
            wasm_class_bindings,
            wasm_namespace_bindings,
            scoped_wasm_namespaces,
            wasm_type_names,
        );
    }
    if value.kind() == "call_expression"
        && let Some(function) = value.child_by_field_name("function")
    {
        let name = (JavaScriptLiteral { node: function, source }).callable_expression_name()?;
        if matches!(
            function.kind(),
            "member_expression" | "subscript_expression"
        ) && let Some(object) = function.child_by_field_name("object")
            && DynamicWasmAliases::wasm_module_specifier(object, source, source_path, wasm_namespace_bindings, scoped_wasm_namespaces).is_ok_and(|module| WasmModuleSources::is_wasm_callable_export(&module, &name, source_path))
            && let Some(wasm_type) = wasm_types.free_returns.get(&name)
        {
            return Ok(wasm_type.clone());
        }
        let full_name = function.utf8_text(source.as_bytes())?;
        if let Some(wasm_type) = wasm_instance_factories.get(full_name)
            && DynamicWasmAliases::callable_binding_is_visible(function, source)
        {
            return Ok(wasm_type.clone());
        }
        if name == WASM_MANAGER_ACCESSOR
            && DynamicWasmAliases::wasm_runtime_accessor_receiver_is_visible(
                function,
                source,
                scoped_wasm_runtime_receivers,
            )
        {
            return Ok("NookVaultManager".to_owned());
        }
        if let Ok(wasm_type) =
            DynamicWasmAliases::scoped_wasm_type_visible(function, &name, source, scoped_wasm_factories)
        {
            return Ok(wasm_type);
        }
        if let Some(wasm_type) = wasm_instance_factories.get(&name)
            && ScopedBinding::root_binding_is_visible(function, &name, source)
        {
            return Ok(wasm_type.clone());
        }
    }
    if value.kind() == "await_expression" {
        let mut cursor = value.walk();
        return AliasResolutionFailure::UnknownInstance.first_match(value.named_children(&mut cursor).map(|child| DynamicWasmAliases::value_is_wasm_instance(child, source, source_path, wasm_types, wasm_class_bindings, wasm_namespace_bindings, scoped_wasm_namespaces, wasm_type_names, wasm_instance_factories, scoped_wasm_factories, scoped_wasm_runtime_receivers, wasm_instance_bindings, scoped_wasm_instances)));
    }
    Err(AliasResolutionFailure::UnknownInstance)
}
}

impl DynamicWasmAliases<'_> {
    pub(crate) fn constructor_wasm_class(
        constructor: tree_sitter::Node<'_>,
        source: &str,
        wasm_class_bindings: &HashMap<String, String>,
        wasm_namespace_bindings: &HashMap<String, String>,
        scoped_wasm_namespaces: &[ScopedBinding],
        wasm_type_names: &HashSet<String>,
    ) -> Result<String, AliasResolutionFailure> {
        if constructor.kind() == "identifier" {
            let name = constructor.utf8_text(source.as_bytes())?;
            if let Some(wasm_type) = wasm_class_bindings.get(name)
                && ScopedBinding::root_binding_is_visible(constructor, name, source)
            {
                return Ok(wasm_type.clone());
            }
            let mut root = constructor;
            while let Some(parent) = root.parent() {
                root = parent;
            }
            return DynamicWasmAliases::copied_wasm_class(
                root,
                constructor,
                name,
                source,
                wasm_class_bindings,
                wasm_namespace_bindings,
                scoped_wasm_namespaces,
                wasm_type_names,
            );
        }
        if constructor.kind() != "member_expression" {
            return Err(AliasResolutionFailure::UnsupportedConstructor);
        }
        let namespace = constructor
            .child_by_field_name("object")
            .ok_or(AliasResolutionFailure::MissingMember)?;
        let property = constructor
            .child_by_field_name("property")
            .ok_or(AliasResolutionFailure::MissingMember)?;
        let class_name = JavaScriptLiteral {
            node: property,
            source,
        }
        .semantic_javascript_name()?;
        let namespace_name = namespace.utf8_text(source.as_bytes())?;
        let namespace_is_wasm = (wasm_namespace_bindings.contains_key(namespace_name)
            && ScopedBinding::root_binding_is_visible(namespace, namespace_name, source))
            || DynamicWasmAliases::scoped_wasm_module_visible(
                namespace,
                namespace_name,
                source,
                scoped_wasm_namespaces,
            )
            .is_ok();
        (namespace_is_wasm && wasm_type_names.contains(&class_name))
            .then_some(class_name)
            .ok_or(AliasResolutionFailure::UnknownClass)
    }
}

#[allow(clippy::too_many_arguments)]
#[rustfmt::skip]
impl DynamicWasmAliases<'_> {
pub(super) fn copied_wasm_class(node: tree_sitter::Node<'_>, reference: tree_sitter::Node<'_>, name: &str, source: &str, classes: &HashMap<String, String>, namespaces: &HashMap<String, String>, scoped_namespaces: &[ScopedBinding], wasm_type_names: &HashSet<String>) -> Result<String, AliasResolutionFailure> {
    if node.kind() == "variable_declarator"
        && let (Some(pattern), Some(namespace)) = (node.child_by_field_name("name"), node.child_by_field_name("value"))
        && pattern.kind() == "object_pattern"
        && let Ok(namespace_name) = (JavaScriptLiteral { node: namespace, source }).semantic_javascript_name()
        && ((namespaces.contains_key(&namespace_name) && ScopedBinding::root_binding_is_visible(namespace, &namespace_name, source)) || DynamicWasmAliases::scoped_wasm_module_visible(namespace, &namespace_name, source, scoped_namespaces).is_ok())
    {
        let mut cursor = pattern.walk();
        if let Some(wasm_type) = pattern.named_children(&mut cursor).find_map(|pair| {
            let key = pair.child_by_field_name("key").and_then(|key| (JavaScriptLiteral { node: key, source }).semantic_javascript_name().ok())?;
            let alias = pair.child_by_field_name("value").and_then(|value| (JavaScriptLiteral { node: value, source }).semantic_javascript_name().ok())?;
            (alias == name && wasm_type_names.contains(&key)).then_some(key)
        }) {
            return Ok(wasm_type);
        }
    }
    if matches!(node.kind(), "variable_declarator" | "assignment_expression")
        && let (Some(binding), Some(value)) = (
            node.child_by_field_name("name")
                .or_else(|| node.child_by_field_name("left")),
            node.child_by_field_name("value")
                .or_else(|| node.child_by_field_name("right")),
        )
        && (JavaScriptLiteral { node: binding, source }).semantic_javascript_name().ok().as_deref() == Some(name)
        && let Ok(source_name) = (JavaScriptLiteral { node: value, source }).semantic_javascript_name()
        && let Some(wasm_type) = classes.get(&source_name)
        && ScopedBinding::root_binding_is_visible(value, &source_name, source)
        && let Ok(mut scoped) = ScopedBinding::from_declaration(binding, source, BindingProvenance::Class(wasm_type.clone()))
        && {
            scoped.declaration_end = node.end_byte();
            true
        }
        && ScopedBinding::scoped_binding_is_visible(reference, name, source, &[scoped])
    {
        return Ok(wasm_type.clone());
    }
    let mut cursor = node.walk();
    AliasResolutionFailure::UnknownClass.first_match(node.named_children(&mut cursor).map(|child| DynamicWasmAliases::copied_wasm_class(child, reference, name, source, classes, namespaces, scoped_namespaces, wasm_type_names)))
}
}

impl DynamicWasmAliases<'_> {
    pub(crate) fn wasm_module_specifier(
        value: tree_sitter::Node<'_>,
        source: &str,
        source_path: &ModuleSource<'_>,
        wasm_namespace_bindings: &HashMap<String, String>,
        scoped_wasm_namespaces: &[ScopedBinding],
    ) -> Result<String, AliasResolutionFailure> {
        let loaded = Self::loaded_module_specifier(value, source);
        if let Ok(module) = &loaded
            && (WasmModuleSources {
                module,
                source_path,
            })
            .is_wasm_callable_source()
        {
            return Ok(module.clone());
        }
        let name = value.utf8_text(source.as_bytes())?;
        if let Some(module) = wasm_namespace_bindings.get(name)
            && ScopedBinding::root_binding_is_visible(value, name, source)
        {
            return Ok(module.clone());
        }
        let scoped = Self::scoped_wasm_module_visible(value, name, source, scoped_wasm_namespaces);
        match (scoped, loaded) {
            (Err(reason), Err(error)) => Err(reason.retain_cause(error)),
            (result, _) => result,
        }
    }
}

impl DynamicWasmAliases<'_> {
    pub(crate) fn loaded_module_specifier(
        node: tree_sitter::Node<'_>,
        source: &str,
    ) -> Result<String, AliasResolutionFailure> {
        if node.kind() == "call_expression"
            && let Some(function) = node.child_by_field_name("function")
            && (function.kind() == "import"
                || (function.utf8_text(source.as_bytes())? == "require"
                    && ScopedBinding::root_binding_is_visible(function, "require", source)))
        {
            let arguments = node
                .child_by_field_name("arguments")
                .ok_or(AliasResolutionFailure::MissingModuleArgument)?;
            let mut cursor = arguments.walk();
            let argument = arguments
                .named_children(&mut cursor)
                .find(|argument| matches!(argument.kind(), "string" | "template_string"))
                .ok_or(AliasResolutionFailure::MissingModuleArgument)?;
            return Ok(JavaScriptLiteral {
                node: argument,
                source,
            }
            .decode_static_literal()?);
        }

        if matches!(
            node.kind(),
            "await_expression"
                | "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
        ) {
            let mut cursor = node.walk();
            return AliasResolutionFailure::NotModuleLoad.first_match(
                node.named_children(&mut cursor)
                    .map(|child| Self::loaded_module_specifier(child, source)),
            );
        }

        Err(AliasResolutionFailure::NotModuleLoad)
    }
}

impl DynamicWasmAliases<'_> {
    pub(crate) fn scoped_wasm_type_visible(
        reference: tree_sitter::Node<'_>,
        name: &str,
        source: &str,
        bindings: &[ScopedBinding],
    ) -> Result<String, AliasResolutionFailure> {
        match ScopedBinding::visible_scoped_binding(reference, name, source, bindings) {
            VisibleBinding::Visible(binding) => match &binding.provenance {
                BindingProvenance::Class(name) => Ok(name.clone()),
                _ => Err(AliasResolutionFailure::WrongBindingProvenance),
            },
            VisibleBinding::OutsideScope => Err(AliasResolutionFailure::UnresolvedBinding),
        }
    }
}

impl DynamicWasmAliases<'_> {
    pub(crate) fn scoped_wasm_module_visible(
        reference: tree_sitter::Node<'_>,
        name: &str,
        source: &str,
        bindings: &[ScopedBinding],
    ) -> Result<String, AliasResolutionFailure> {
        match ScopedBinding::visible_scoped_binding(reference, name, source, bindings) {
            VisibleBinding::Visible(binding) => match &binding.provenance {
                BindingProvenance::Module(module) => Ok(module.clone()),
                _ => Err(AliasResolutionFailure::WrongBindingProvenance),
            },
            VisibleBinding::OutsideScope => Err(AliasResolutionFailure::UnresolvedBinding),
        }
    }
}

impl SyntaxSearch for AliasResolutionFailure {}

#[cfg(test)]
mod tests {
    use super::DynamicWasmAliases;
    use crate::javascript_literals::JavaScriptLiteralFailure;
    use anyhow::Context;
    use std::error::Error;

    #[test]
    fn malformed_module_literals_retain_the_decoder_failure() -> anyhow::Result<()> {
        let source = r#"await (import("private-module\uD800"));"#;
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())?;
        let tree = parser.parse(source, None).context("module fixture")?;
        let call = tree
            .root_node()
            .named_child(0)
            .context("expression")?
            .named_child(0)
            .context("wrapped import")?;
        let Err(failure) = DynamicWasmAliases::loaded_module_specifier(call, source) else {
            anyhow::bail!("the double-quoted module must use valid JSON escapes");
        };
        let cause = failure.source().context("module literal error")?;
        assert!(cause.is::<JavaScriptLiteralFailure>());
        assert!(
            cause
                .source()
                .is_some_and(<dyn Error>::is::<serde_json::Error>)
        );
        assert!(!format!("{failure:?}").contains("private-module"));
        Ok(())
    }

    #[test]
    fn a_declared_binding_resolves_without_searching_an_unrelated_outer_declaration()
    -> anyhow::Result<()> {
        let source = "let manager; { const manager = candidate; }";
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .context("TypeScript grammar must load")?;
        let Some(tree) = parser.parse(source, None) else {
            panic!("fixture must parse");
        };
        let root = tree.root_node();
        let Some(inner_block) = root.named_child(1) else {
            panic!("inner block");
        };
        let Some(lexical_declaration) = inner_block.named_child(0) else {
            panic!("lexical declaration");
        };
        let Some(variable_declarator) = lexical_declaration.named_child(0) else {
            panic!("variable declarator");
        };
        let Some(binding) = variable_declarator.child_by_field_name("name") else {
            panic!("declared binding");
        };

        let resolved = DynamicWasmAliases::declared_binding(binding, source)
            .context("the declaration must resolve")?;
        assert_eq!(
            resolved.id(),
            binding.id(),
            "a declaration-site identifier must resolve directly instead of scanning the file"
        );
        Ok(())
    }
}
