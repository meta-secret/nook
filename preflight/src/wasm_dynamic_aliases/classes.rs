use super::resolution::ValueAssignment;
use super::{AliasResolutionFailure, DynamicWasmAliases};
use crate::javascript_references::{CheckedSource, JavaScriptName, ModuleSpecifier, ReferenceName};
use crate::javascript_scopes::{
    Assignment, BindingProvenance, BindingQuery, BindingVisibility, ScopedBinding,
};
use crate::wasm_member_aliases::WasmMemberAliases;
use crate::wasm_module_sources::inputs::ModuleSource;
use crate::wasm_module_sources::{ExportResolutionFailure, SymbolQuery};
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
        match reference.kind() {
            "identifier" | "member_expression" | "subscript_expression" => {}
            _ => return Self::Unbound,
        }
        let query = BindingQuery {
            name: &full_name,
            source,
        };
        match query.root_visibility(reference) {
            BindingVisibility::Visible => Self::Visible(class.clone()),
            BindingVisibility::Shadowed | BindingVisibility::OutsideScope => Self::Shadowed,
        }
    }
}

pub(crate) struct ClassScope<'a> {
    pub(super) source: &'a CheckedSource,
    pub(super) source_path: &'a ModuleSource<'a>,
    pub(super) classes: &'a HashMap<JavaScriptName, JavaScriptName>,
    pub(super) namespaces: &'a HashMap<JavaScriptName, ModuleSpecifier>,
    pub(super) scoped_namespaces: &'a [ScopedBinding],
    pub(super) types: &'a HashSet<JavaScriptName>,
}

impl<'a> From<WasmMemberAliases<'a>> for ClassScope<'a> {
    fn from(aliases: WasmMemberAliases<'a>) -> Self {
        Self {
            source: aliases.source,
            source_path: aliases.source_path,
            classes: aliases.wasm_class_bindings,
            namespaces: aliases.wasm_namespace_bindings,
            scoped_namespaces: aliases.scoped_wasm_namespaces,
            types: aliases.wasm_type_names,
        }
    }
}

impl ClassScope<'_> {
    pub(crate) fn constructor_wasm_class(
        &self,
        constructor: Node<'_>,
    ) -> Result<JavaScriptName, AliasResolutionFailure> {
        match constructor.kind() {
            "identifier" => self.named_class(constructor),
            "member_expression" => self.qualified_class(constructor),
            _ => Err(AliasResolutionFailure::UnsupportedConstructor),
        }
    }

    fn named_class(&self, reference: Node<'_>) -> Result<JavaScriptName, AliasResolutionFailure> {
        let ReferenceName::Static(name) = self.source.name(reference) else {
            return Err(AliasResolutionFailure::UnsupportedBinding);
        };
        let query = BindingQuery {
            name: &name,
            source: self.source,
        };
        if let Some(class) = self.classes.get(&name)
            && let BindingVisibility::Visible = query.root_visibility(reference)
        {
            return Ok(class.clone());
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
        let module = self.namespace(namespace)?;
        self.exported_class(&module, class)
    }

    fn exported_class(
        &self,
        module: &ModuleSpecifier,
        class: JavaScriptName,
    ) -> Result<JavaScriptName, AliasResolutionFailure> {
        let Some(exported_name) = self.types.get(&class) else {
            return Err(AliasResolutionFailure::UnknownClass);
        };
        let query = SymbolQuery {
            module,
            exported_name,
            source_path: self.source_path,
        };
        match query.resolve() {
            Ok(name) => Ok(name),
            Err(
                ExportResolutionFailure::NoMatchingExport
                | ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::RepeatedExport,
            ) => Err(AliasResolutionFailure::UnknownClass),
            Err(reason) => Err(reason.into()),
        }
    }

    fn namespace(&self, node: Node<'_>) -> Result<ModuleSpecifier, AliasResolutionFailure> {
        let ReferenceName::Static(name) = self.source.name(node) else {
            return Err(AliasResolutionFailure::UnknownClass);
        };
        let query = BindingQuery {
            name: &name,
            source: self.source,
        };
        if let Some(module) = self.namespaces.get(&name)
            && let BindingVisibility::Visible = query.root_visibility(node)
        {
            return Ok(module.clone());
        }
        DynamicWasmAliases::scoped_wasm_module_visible(
            node,
            &name,
            self.source,
            self.scoped_namespaces,
        )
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
            CopyTarget::Declaration(copy) if copy.bound == self.name => self
                .copied_class(copy.value)
                .and_then(|class| self.declared_class(copy.binding, class, node.end_byte())),
            CopyTarget::Assignment(copy) if copy.bound == self.name => {
                self.copied_class(copy.value).and_then(|class| {
                    Ok(ScopedBinding::try_from(ValueAssignment {
                        target: Assignment {
                            reference: copy.binding,
                            source: self.scope.source,
                        },
                        provenance: BindingProvenance::Class(class),
                    })?)
                })
            }
            CopyTarget::Destructuring { pattern, namespace } => self
                .scope
                .namespace(namespace)
                .and_then(|module| self.destructured(pattern, &module, node.end_byte())),
            CopyTarget::Declaration(_)
            | CopyTarget::Assignment(_)
            | CopyTarget::Incomplete
            | CopyTarget::OtherPattern => Err(AliasResolutionFailure::UnknownClass),
        };
        let visible = candidate.and_then(|scoped| {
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

    fn copied_class(&self, value: Node<'_>) -> Result<JavaScriptName, AliasResolutionFailure> {
        let source = self.scope.source;
        match RootClass::lookup(
            Assignment {
                reference: value,
                source,
            },
            self.scope.classes,
        ) {
            RootClass::Visible(class) => Ok(class),
            RootClass::Unbound | RootClass::Shadowed => Err(AliasResolutionFailure::UnknownClass),
        }
    }

    fn declared_class(
        &self,
        binding: Node<'_>,
        class: JavaScriptName,
        declaration_end: usize,
    ) -> Result<ScopedBinding, AliasResolutionFailure> {
        let mut scoped = ScopedBinding::from_declaration(
            binding,
            self.scope.source,
            BindingProvenance::Class(class),
        )?;
        scoped.declaration_end = declaration_end;
        Ok(scoped)
    }

    fn destructured(
        &self,
        pattern: Node<'_>,
        module: &ModuleSpecifier,
        declaration_end: usize,
    ) -> Result<ScopedBinding, AliasResolutionFailure> {
        let mut cursor = pattern.walk();
        for reference in pattern.named_children(&mut cursor) {
            let site = Assignment {
                reference,
                source: self.scope.source,
            };
            let pair = match ClassPattern::from(site) {
                ClassPattern::Pair(pair) if pair.local == self.name => pair,
                ClassPattern::Pair(_)
                | ClassPattern::Shorthand
                | ClassPattern::Computed
                | ClassPattern::Nested
                | ClassPattern::Incomplete
                | ClassPattern::Other => continue,
            };
            let class = self.scope.exported_class(module, pair.exported)?;
            return self.declared_class(pair.binding, class, declaration_end);
        }
        Err(AliasResolutionFailure::UnknownClass)
    }
}
