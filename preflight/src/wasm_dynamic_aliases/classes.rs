use super::{AliasResolutionFailure, DynamicWasmAliases};
use crate::javascript_references::{CheckedSource, JavaScriptName, ModuleSpecifier, ReferenceName};
use crate::javascript_scopes::{Assignment, BindingProvenance, ScopedBinding};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

pub(super) enum RootClass {
    Visible(JavaScriptName),
    Shadowed,
    Unbound,
}

impl RootClass {
    pub(super) fn lookup(
        site: Assignment<'_>,
        classes: &HashMap<JavaScriptName, JavaScriptName>,
    ) -> Self {
        let Assignment { reference, source } = site;
        // A qualified root import is indexed by the whole path, but its
        // visibility is determined by the namespace that introduces that path.
        let ReferenceName::Static(full_name) = source.name(reference) else {
            return Self::Unbound;
        };
        let Some(class) = classes.get(&full_name) else {
            return Self::Unbound;
        };
        let (binding, root) = match reference.kind() {
            "identifier" => (reference, full_name),
            "member_expression" | "subscript_expression" => {
                let Some(object) = reference.child_by_field_name("object") else {
                    return Self::Unbound;
                };
                let ReferenceName::Static(owner) = source.name(object) else {
                    return Self::Unbound;
                };
                (object, owner)
            }
            _ => return Self::Unbound,
        };
        match ScopedBinding::root_binding_is_visible(binding, &root, source) {
            true => Self::Visible(class.clone()),
            false => Self::Shadowed,
        }
    }
}

struct ClassScope<'a> {
    source: &'a CheckedSource,
    classes: &'a HashMap<JavaScriptName, JavaScriptName>,
    namespaces: &'a HashMap<JavaScriptName, ModuleSpecifier>,
    scoped_namespaces: &'a [ScopedBinding],
    types: &'a HashSet<JavaScriptName>,
}

impl DynamicWasmAliases<'_> {
    pub(crate) fn constructor_wasm_class(
        constructor: Node<'_>,
        source: &CheckedSource,
        wasm_class_bindings: &HashMap<JavaScriptName, JavaScriptName>,
        wasm_namespace_bindings: &HashMap<JavaScriptName, ModuleSpecifier>,
        scoped_wasm_namespaces: &[ScopedBinding],
        wasm_type_names: &HashSet<JavaScriptName>,
    ) -> Result<JavaScriptName, AliasResolutionFailure> {
        let scope = ClassScope {
            source,
            classes: wasm_class_bindings,
            namespaces: wasm_namespace_bindings,
            scoped_namespaces: scoped_wasm_namespaces,
            types: wasm_type_names,
        };
        match constructor.kind() {
            "identifier" => scope.named_class(constructor),
            "member_expression" => scope.qualified_class(constructor),
            _ => Err(AliasResolutionFailure::UnsupportedConstructor),
        }
    }
}

impl ClassScope<'_> {
    fn named_class(&self, reference: Node<'_>) -> Result<JavaScriptName, AliasResolutionFailure> {
        let ReferenceName::Static(name) = self.source.name(reference) else {
            return Err(AliasResolutionFailure::UnsupportedBinding);
        };
        match self.classes.get(&name) {
            Some(class)
                if ScopedBinding::root_binding_is_visible(reference, &name, self.source) =>
            {
                return Ok(class.clone());
            }
            Some(_) | None => {}
        }
        let mut root = reference;
        while let Some(parent) = root.parent() {
            root = parent;
        }
        ClassSearch {
            scope: self,
            reference,
            name,
        }
        .find(root)
    }

    fn qualified_class(
        &self,
        constructor: Node<'_>,
    ) -> Result<JavaScriptName, AliasResolutionFailure> {
        let namespace = constructor
            .child_by_field_name("object")
            .ok_or(AliasResolutionFailure::MissingMember)?;
        let ReferenceName::Static(class) = self.source.member_name(constructor) else {
            return Err(AliasResolutionFailure::MissingMember);
        };
        self.namespace(namespace)?;
        self.types
            .get(&class)
            .cloned()
            .ok_or(AliasResolutionFailure::UnknownClass)
    }

    fn namespace(&self, node: Node<'_>) -> Result<ModuleSpecifier, AliasResolutionFailure> {
        let ReferenceName::Static(name) = self.source.name(node) else {
            return Err(AliasResolutionFailure::UnknownClass);
        };
        match self.namespaces.get(&name) {
            Some(module) if ScopedBinding::root_binding_is_visible(node, &name, self.source) => {
                Ok(module.clone())
            }
            Some(_) | None => DynamicWasmAliases::scoped_wasm_module_visible(
                node,
                &name,
                self.source,
                self.scoped_namespaces,
            ),
        }
    }
}

enum ClassPattern<'tree> {
    Pair(ClassPair<'tree>),
    Shorthand,
    Computed,
    Nested,
    Incomplete,
    Other,
}

struct ClassPair<'tree> {
    exported: JavaScriptName,
    local: JavaScriptName,
    binding: Node<'tree>,
}

impl<'tree> From<Assignment<'tree>> for ClassPattern<'tree> {
    fn from(site: Assignment<'tree>) -> Self {
        let Assignment {
            reference: property,
            source,
        } = site;
        match property.kind() {
            "pair_pattern" => {}
            "shorthand_property_identifier_pattern" | "object_assignment_pattern" => {
                return Self::Shorthand;
            }
            _ if property.is_missing() || property.is_error() => return Self::Incomplete,
            _ => return Self::Other,
        }
        let Some(key) = property.child_by_field_name("key") else {
            return Self::Incomplete;
        };
        if let "computed_property_name" = key.kind() {
            return Self::Computed;
        }
        let exported = match source.name(key) {
            ReferenceName::Static(name) => name,
            ReferenceName::Dynamic => return Self::Computed,
            ReferenceName::Incomplete => return Self::Incomplete,
            ReferenceName::Unsupported => return Self::Other,
        };
        let Some(binding) = property.child_by_field_name("value") else {
            return Self::Incomplete;
        };
        match binding.kind() {
            "identifier" | "assignment_pattern" => {}
            "object_pattern" | "array_pattern" => return Self::Nested,
            _ if binding.is_missing() || binding.is_error() => return Self::Incomplete,
            _ => return Self::Other,
        }
        match source.name(binding) {
            ReferenceName::Static(local) => Self::Pair(ClassPair {
                exported,
                local,
                binding,
            }),
            ReferenceName::Dynamic => Self::Computed,
            ReferenceName::Incomplete => Self::Incomplete,
            ReferenceName::Unsupported => Self::Other,
        }
    }
}

enum CopyTarget<'tree> {
    Declaration(ClassCopy<'tree>),
    Assignment(ClassCopy<'tree>),
    Destructuring {
        pattern: Node<'tree>,
        namespace: Node<'tree>,
    },
    OtherPattern,
    Incomplete,
}

struct ClassCopy<'tree> {
    bound: JavaScriptName,
    binding: Node<'tree>,
    value: Node<'tree>,
}

impl<'tree> From<Assignment<'tree>> for CopyTarget<'tree> {
    fn from(site: Assignment<'tree>) -> Self {
        let Assignment {
            reference: node,
            source,
        } = site;
        let binding = match node.kind() {
            "variable_declarator" => node.child_by_field_name("name"),
            "assignment_expression" => node.child_by_field_name("left"),
            _ => return Self::OtherPattern,
        };
        let Some(binding) = binding else {
            return Self::Incomplete;
        };
        let value = match node.kind() {
            "variable_declarator" => node.child_by_field_name("value"),
            _ => node.child_by_field_name("right"),
        };
        let Some(value) = value else {
            return Self::Incomplete;
        };
        match binding.kind() {
            "identifier" => {}
            "object_pattern" if node.kind() == "variable_declarator" => {
                return Self::Destructuring {
                    pattern: binding,
                    namespace: value,
                };
            }
            _ => return Self::OtherPattern,
        }
        let ReferenceName::Static(bound) = source.name(binding) else {
            return Self::Incomplete;
        };
        let copy = ClassCopy {
            bound,
            binding,
            value,
        };
        match node.kind() {
            "variable_declarator" => Self::Declaration(copy),
            _ => Self::Assignment(copy),
        }
    }
}

struct ClassSearch<'a> {
    scope: &'a ClassScope<'a>,
    reference: Node<'a>,
    name: JavaScriptName,
}

impl ClassSearch<'_> {
    fn find(&self, node: Node<'_>) -> Result<JavaScriptName, AliasResolutionFailure> {
        let target = CopyTarget::from(Assignment {
            reference: node,
            source: self.scope.source,
        });
        let candidate = match target {
            CopyTarget::Declaration(copy) | CopyTarget::Assignment(copy)
                if copy.bound == self.name =>
            {
                self.copied(copy)
            }
            CopyTarget::Destructuring { pattern, namespace } => self
                .scope
                .namespace(namespace)
                .and_then(|_| self.destructured(pattern)),
            CopyTarget::Declaration(_)
            | CopyTarget::Assignment(_)
            | CopyTarget::Incomplete
            | CopyTarget::OtherPattern => Err(AliasResolutionFailure::UnknownClass),
        };
        let visible = candidate.and_then(|mut scoped| {
            scoped.declaration_end = node.end_byte();
            DynamicWasmAliases::scoped_wasm_type_visible(
                self.reference,
                &self.name,
                self.scope.source,
                &[scoped],
            )
        });
        match visible {
            Ok(class) => return Ok(class),
            Err(
                AliasResolutionFailure::UnknownClass
                | AliasResolutionFailure::UnresolvedBinding
                | AliasResolutionFailure::WrongBindingProvenance,
            ) => {}
            Err(error) => return Err(error),
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            match self.find(child) {
                Err(AliasResolutionFailure::UnknownClass) => {}
                found => return found,
            }
        }
        Err(AliasResolutionFailure::UnknownClass)
    }

    fn copied(&self, copy: ClassCopy<'_>) -> Result<ScopedBinding, AliasResolutionFailure> {
        let source = self.scope.source;
        let ClassCopy { binding, value, .. } = copy;
        let class = match RootClass::lookup(
            Assignment {
                reference: value,
                source,
            },
            self.scope.classes,
        ) {
            RootClass::Visible(class) => class,
            RootClass::Unbound | RootClass::Shadowed => {
                return Err(AliasResolutionFailure::UnknownClass);
            }
        };
        Ok(ScopedBinding::from_declaration(
            binding,
            source,
            BindingProvenance::Class(class),
        )?)
    }

    fn destructured(&self, pattern: Node<'_>) -> Result<ScopedBinding, AliasResolutionFailure> {
        let mut cursor = pattern.walk();
        for reference in pattern.named_children(&mut cursor) {
            let site = Assignment {
                reference,
                source: self.scope.source,
            };
            let pair = match ClassPattern::from(site) {
                ClassPattern::Pair(pair)
                    if pair.local == self.name && self.scope.types.contains(&pair.exported) =>
                {
                    pair
                }
                ClassPattern::Pair(_)
                | ClassPattern::Shorthand
                | ClassPattern::Computed
                | ClassPattern::Nested
                | ClassPattern::Incomplete
                | ClassPattern::Other => continue,
            };
            return Ok(ScopedBinding::from_declaration(
                pair.binding,
                self.scope.source,
                BindingProvenance::Class(pair.exported),
            )?);
        }
        Err(AliasResolutionFailure::UnknownClass)
    }
}
