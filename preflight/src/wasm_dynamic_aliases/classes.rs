use super::resolution::ValueAssignment;
use super::{AliasResolutionFailure, DynamicWasmAliases};
use crate::javascript_references::{CheckedSource, JavaScriptName, ModuleSpecifier, ReferenceName};
use crate::javascript_scopes::{
    Assignment, BindingProvenance, BindingQuery, BindingVisibility, ScopedBinding,
};
use crate::wasm_member_aliases::WasmMemberAliases;
use crate::wasm_module_sources::inputs::ModuleSource;
use crate::wasm_module_sources::{ExportResolutionFailure, ModuleResolutionFailure, SymbolQuery};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

pub(super) enum RootClass {
    Visible(JavaScriptName),
    Shadowed,
    Unbound,
}

pub(super) struct RootClassQuery<'a> {
    pub(super) source: &'a CheckedSource,
    pub(super) reference: Node<'a>,
    pub(super) classes: &'a HashMap<JavaScriptName, JavaScriptName>,
}

pub(super) struct NamedReference<'a> {
    pub(super) node: Node<'a>,
    pub(super) name: JavaScriptName,
}

impl From<RootClassQuery<'_>> for RootClass {
    fn from(query: RootClassQuery<'_>) -> Self {
        let RootClassQuery {
            reference,
            source,
            classes,
        } = query;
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

struct ClassExport<'a> {
    module: &'a ModuleSpecifier,
    class: JavaScriptName,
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
            bindings: Vec::new(),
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
        self.exported_class(ClassExport {
            module: &module,
            class,
        })
    }

    fn exported_class(
        &self,
        export: ClassExport<'_>,
    ) -> Result<JavaScriptName, AliasResolutionFailure> {
        let ClassExport { module, class } = export;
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
            // Other declarations may still supply this class.
            Err(
                ExportResolutionFailure::NoMatchingExport
                | ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::Module(
                    ModuleResolutionFailure::Resolve(_)
                    | ModuleResolutionFailure::OutsideRepository,
                )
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
    Destructuring(ClassDestructuring<'tree>),
    OtherPattern,
    Incomplete,
}

struct ClassDestructuring<'tree> {
    pattern: Node<'tree>,
    namespace: Node<'tree>,
    declaration_end: usize,
}

struct ClassDeclaration<'tree> {
    binding: Node<'tree>,
    class: JavaScriptName,
    declaration_end: usize,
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
                return Self::Destructuring(ClassDestructuring {
                    pattern: binding,
                    namespace: value,
                    declaration_end: node.end_byte(),
                });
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
    bindings: Vec<ScopedBinding>,
}

impl ClassSearch<'_> {
    fn find(self, root: Node<'_>) -> Result<JavaScriptName, AliasResolutionFailure> {
        let search = self.collect(root)?;
        match DynamicWasmAliases::scoped_wasm_type_visible(
            search.reference,
            &search.name,
            search.scope.source,
            &search.bindings,
        ) {
            Err(AliasResolutionFailure::UnresolvedBinding) => {
                Err(AliasResolutionFailure::UnknownClass)
            }
            result => result,
        }
    }

    fn collect(mut self, node: Node<'_>) -> Result<Self, AliasResolutionFailure> {
        let target = CopyTarget::from(Assignment {
            reference: node,
            source: self.scope.source,
        });
        let candidate = match target {
            CopyTarget::Declaration(copy) if copy.bound == self.name => {
                self.copied_class(copy.value).and_then(|class| {
                    self.declared_class(ClassDeclaration {
                        binding: copy.binding,
                        class,
                        declaration_end: node.end_byte(),
                    })
                })
            }
            // The previous value is still visible while the right-hand side runs.
            // Only completed writes can end its range at this reference.
            CopyTarget::Assignment(copy)
                if copy.bound == self.name && node.end_byte() <= self.reference.start_byte() =>
            {
                // A non-WASM replacement also ends the preceding class range.
                (self.bindings, _) = ScopedBinding::invalidate_visible_scoped_binding(
                    copy.binding,
                    &copy.bound,
                    self.scope.source,
                    self.bindings,
                );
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
            CopyTarget::Destructuring(declaration) => self.destructured(declaration),
            CopyTarget::Declaration(_)
            | CopyTarget::Assignment(_)
            | CopyTarget::Incomplete
            | CopyTarget::OtherPattern => Err(AliasResolutionFailure::UnknownClass),
        };
        match candidate {
            Ok(scoped) => self.bindings.push(scoped),
            Err(
                AliasResolutionFailure::UnknownClass
                | AliasResolutionFailure::UnresolvedBinding
                | AliasResolutionFailure::WrongBindingProvenance,
            ) => {}
            Err(error) => return Err(error),
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self = self.collect(child)?;
        }
        Ok(self)
    }

    fn copied_class(&self, value: Node<'_>) -> Result<JavaScriptName, AliasResolutionFailure> {
        match RootClass::from(RootClassQuery {
            reference: value,
            source: self.scope.source,
            classes: self.scope.classes,
        }) {
            RootClass::Visible(class) => Ok(class),
            RootClass::Unbound | RootClass::Shadowed => Err(AliasResolutionFailure::UnknownClass),
        }
    }

    fn declared_class(
        &self,
        declaration: ClassDeclaration<'_>,
    ) -> Result<ScopedBinding, AliasResolutionFailure> {
        let ClassDeclaration {
            binding,
            class,
            declaration_end,
        } = declaration;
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
        declaration: ClassDestructuring<'_>,
    ) -> Result<ScopedBinding, AliasResolutionFailure> {
        let ClassDestructuring {
            pattern,
            namespace,
            declaration_end,
        } = declaration;
        let module = self.scope.namespace(namespace)?;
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
            let class = self.scope.exported_class(ClassExport {
                module: &module,
                class: pair.exported,
            })?;
            return self.declared_class(ClassDeclaration {
                binding: pair.binding,
                class,
                declaration_end,
            });
        }
        Err(AliasResolutionFailure::UnknownClass)
    }
}
