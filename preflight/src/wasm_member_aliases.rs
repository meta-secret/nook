use crate::javascript_references::{CheckedSource, JavaScriptName, ModuleSpecifier, ReferenceName};
use crate::javascript_scopes::{
    BindingProvenance, BindingQuery, BindingVisibility, ScopeAdmissionFailure, ScopedBinding,
    VisibleBinding,
};
use crate::typescript_runtime::TypeScriptRuntimeNode;
use crate::wasm_inventory::WasmTypeInventory;
use crate::wasm_module_sources::DeclarationScope;
use crate::wasm_module_sources::inputs::ModuleSource;
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

mod resolution;
use resolution::{MemberResolution, ModuleOrigin, ReceiverType};

#[derive(Clone, Copy)]
pub(super) struct WasmMemberAliases<'scan> {
    pub(super) value: Node<'scan>,
    pub(super) source: &'scan CheckedSource,
    pub(super) source_path: &'scan ModuleSource<'scan>,
    pub(super) first_line: usize,
    pub(super) callable_names: &'scan HashSet<JavaScriptName>,
    pub(super) wasm_type_names: &'scan HashSet<JavaScriptName>,
    pub(super) wasm_types: &'scan WasmTypeInventory,
    pub(super) wasm_namespace_bindings: &'scan HashMap<JavaScriptName, ModuleSpecifier>,
    pub(super) wasm_class_bindings: &'scan HashMap<JavaScriptName, JavaScriptName>,
    pub(super) wasm_instance_bindings: &'scan HashMap<JavaScriptName, JavaScriptName>,
    pub(super) scoped_wasm_namespaces: &'scan [ScopedBinding],
    pub(super) scoped_wasm_instances: &'scan [ScopedBinding],
}

#[derive(Clone, Copy)]
pub(super) struct MemberBinding<'scan> {
    pub(super) binding: Node<'scan>,
    pub(super) aliases: WasmMemberAliases<'scan>,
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

pub(super) struct PatternAliases {
    pub(super) inventory: CallableAliasInventory,
    pub(super) descent: AliasDescent,
}

struct AliasDeclaration<'scan> {
    binding: Node<'scan>,
    source: &'scan CheckedSource,
}

struct Rename<'scan> {
    site: Node<'scan>,
    first_line: usize,
    original: &'scan JavaScriptName,
    local: &'scan JavaScriptName,
}

impl CallableAliasInventory {
    #[must_use]
    fn renamed(mut self, alias: Rename<'_>) -> Self {
        match alias {
            Rename {
                original, local, ..
            } if original == local => {}
            Rename {
                site, first_line, ..
            } => self.lines.push(first_line + site.start_position().row),
        }
        self
    }

    #[must_use]
    fn declare(mut self, declaration: AliasDeclaration<'_>) -> Self {
        match ScopedBinding::from_declaration(
            declaration.binding,
            declaration.source,
            BindingProvenance::Callable,
        ) {
            Ok(binding) => self.callables.push(binding),
            // A missing scope never establishes an imported binding.
            Err(
                ScopeAdmissionFailure::UnsupportedBinding
                | ScopeAdmissionFailure::MissingFunctionBody
                | ScopeAdmissionFailure::MissingDeclaration
                | ScopeAdmissionFailure::NoEnclosingScope,
            ) => {}
        }
        self
    }

    #[must_use]
    pub(super) fn collect_namespace_member_alias(self, assignment: MemberBinding<'_>) -> Self {
        let MemberBinding { binding, aliases } = assignment;
        let site = match binding.kind() {
            "identifier" | "property_identifier" | "private_property_identifier" => binding,
            "member_expression" => match binding.child_by_field_name("property") {
                Some(property) => property,
                None => return self,
            },
            "subscript_expression" => match binding.child_by_field_name("index") {
                Some(index) => index,
                None => return self,
            },
            _ => return self,
        };
        let MemberResolution::Callable(original) = aliases.member() else {
            return self;
        };
        let ReferenceName::Static(local) = aliases.source.name(site) else {
            return self;
        };
        let inventory = self.renamed(Rename {
            site,
            first_line: aliases.first_line,
            original: &original,
            local: &local,
        });
        match binding.kind() {
            "identifier" => inventory.declare(AliasDeclaration {
                binding,
                source: aliases.source,
            }),
            _ => inventory,
        }
    }

    pub(super) fn collect_destructuring_aliases(
        self,
        assignment: MemberBinding<'_>,
    ) -> PatternAliases {
        let MemberBinding { binding, aliases } = assignment;
        match binding.kind() {
            "array_pattern" if aliases.value.kind() == "array" => PatternAliases {
                inventory: self.array_pattern(assignment),
                descent: AliasDescent::Complete,
            },
            "object_pattern" => self.object_pattern(assignment),
            _ => PatternAliases {
                inventory: self,
                descent: AliasDescent::Descend,
            },
        }
    }

    #[must_use]
    fn array_pattern(mut self, assignment: MemberBinding<'_>) -> Self {
        let MemberBinding { binding, aliases } = assignment;
        let values = ArrayElements::from(aliases.value);
        for (index, binding) in ArrayElements::from(binding).elements {
            let Some(&value) = values.elements.get(&index) else {
                continue;
            };
            let MemberResolution::Callable(original) =
                (WasmMemberAliases { value, ..aliases }).member()
            else {
                continue;
            };
            let ReferenceName::Static(local) = aliases.source.name(binding) else {
                continue;
            };
            self = self
                .renamed(Rename {
                    site: binding,
                    first_line: aliases.first_line,
                    original: &original,
                    local: &local,
                })
                .declare(AliasDeclaration {
                    binding,
                    source: aliases.source,
                });
        }
        self
    }

    fn object_pattern(self, assignment: MemberBinding<'_>) -> PatternAliases {
        let tracked = self.tracked_properties(assignment);
        if let AliasDescent::Complete = tracked.descent {
            return tracked;
        }
        let MemberBinding { binding, aliases } = assignment;
        let inventory = match aliases.module(aliases.value) {
            ModuleOrigin::Known(module) => tracked.inventory.module_properties(ModulePattern {
                binding,
                aliases,
                module,
            }),
            ModuleOrigin::Unavailable | ModuleOrigin::Incomplete => return tracked,
            ModuleOrigin::Unrelated => {
                let ReceiverType::Class(owner) = aliases.receiver_type(aliases.value) else {
                    return tracked;
                };
                let Some(methods) = aliases.wasm_types.methods.get(&owner) else {
                    return PatternAliases {
                        inventory: tracked.inventory,
                        descent: AliasDescent::Complete,
                    };
                };
                tracked.inventory.type_properties(TypePattern {
                    binding,
                    aliases,
                    methods,
                })
            }
        };
        PatternAliases {
            inventory,
            descent: AliasDescent::Complete,
        }
    }

    fn tracked_properties(mut self, assignment: MemberBinding<'_>) -> PatternAliases {
        let MemberBinding { binding, aliases } = assignment;
        let ReferenceName::Static(owner) = aliases.source.name(aliases.value) else {
            return PatternAliases {
                inventory: self,
                descent: AliasDescent::Descend,
            };
        };
        let mut descent = AliasDescent::Descend;
        let mut cursor = binding.walk();
        for pair in binding.named_children(&mut cursor) {
            let Some(key) = pair.child_by_field_name("key") else {
                continue;
            };
            let ReferenceName::Static(property) = aliases.source.name(key) else {
                continue;
            };
            let CallableBinding::Scoped(_) = self.scoped_callable(CallableReference {
                node: aliases.value,
                name: owner.qualify(&property),
                source: aliases.source,
            }) else {
                continue;
            };
            let Some(binding) = pair.child_by_field_name("value") else {
                continue;
            };
            let ReferenceName::Static(local) = aliases.source.name(binding) else {
                continue;
            };
            self = self
                .renamed(Rename {
                    site: key,
                    first_line: aliases.first_line,
                    original: &property,
                    local: &local,
                })
                .declare(AliasDeclaration {
                    binding,
                    source: aliases.source,
                });
            descent = AliasDescent::Complete;
        }
        PatternAliases {
            inventory: self,
            descent,
        }
    }

    #[must_use]
    fn module_properties(mut self, pattern: ModulePattern<'_>) -> Self {
        let ModulePattern {
            binding,
            aliases,
            module,
        } = pattern;
        let mut cursor = binding.walk();
        for pair in binding.named_children(&mut cursor) {
            let "pair_pattern" = pair.kind() else {
                continue;
            };
            let Some(key) = pair.child_by_field_name("key") else {
                continue;
            };
            let ReferenceName::Static(original) = aliases.source.name(key) else {
                continue;
            };
            let Some(binding) = pair.child_by_field_name("value") else {
                continue;
            };
            let ReferenceName::Static(local) = aliases.source.name(binding) else {
                continue;
            };
            if let MemberResolution::Callable(_) = aliases.module_member(ModuleMember {
                module: &module,
                name: &original,
            }) {
                self = self.renamed(Rename {
                    site: key,
                    first_line: aliases.first_line,
                    original: &original,
                    local: &local,
                });
            }
        }
        self
    }

    #[must_use]
    fn type_properties(mut self, pattern: TypePattern<'_>) -> Self {
        let TypePattern {
            binding,
            aliases,
            methods,
        } = pattern;
        let mut cursor = binding.walk();
        for child in binding.named_children(&mut cursor) {
            let MethodPattern::Bound { key, binding } = MethodPattern::from(child) else {
                continue;
            };
            let ReferenceName::Static(original) = aliases.source.name(key) else {
                continue;
            };
            let Some(method) = methods.get(&original) else {
                continue;
            };
            let binding = binding.child_by_field_name("left").unwrap_or(binding);
            let ReferenceName::Static(local) = aliases.source.name(binding) else {
                continue;
            };
            self = self
                .renamed(Rename {
                    site: key,
                    first_line: aliases.first_line,
                    original: method,
                    local: &local,
                })
                .declare(AliasDeclaration {
                    binding,
                    source: aliases.source,
                });
        }
        self
    }
}

struct ModulePattern<'scan> {
    binding: Node<'scan>,
    aliases: WasmMemberAliases<'scan>,
    module: ModuleSpecifier,
}

struct TypePattern<'scan> {
    binding: Node<'scan>,
    aliases: WasmMemberAliases<'scan>,
    methods: &'scan HashSet<JavaScriptName>,
}

struct ModuleMember<'scan> {
    module: &'scan ModuleSpecifier,
    name: &'scan JavaScriptName,
}

struct ArrayElements<'tree> {
    elements: HashMap<usize, Node<'tree>>,
}

impl<'tree> From<Node<'tree>> for ArrayElements<'tree> {
    fn from(node: Node<'tree>) -> Self {
        let mut cursor = node.walk();
        let mut index = 0;
        let mut elements = HashMap::new();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "," => index += 1,
                _ if child.is_named() => {
                    elements.insert(index, child);
                }
                _ => {}
            }
        }
        Self { elements }
    }
}

enum MethodPattern<'tree> {
    Bound {
        key: Node<'tree>,
        binding: Node<'tree>,
    },
    Incomplete,
    Unrelated,
}

impl<'tree> From<Node<'tree>> for MethodPattern<'tree> {
    fn from(child: Node<'tree>) -> Self {
        match child.kind() {
            "pair_pattern" => {
                let Some(key) = child.child_by_field_name("key") else {
                    return Self::Incomplete;
                };
                let Some(binding) = child.child_by_field_name("value") else {
                    return Self::Incomplete;
                };
                Self::Bound { key, binding }
            }
            "object_assignment_pattern" => match child.child_by_field_name("left") {
                Some(binding) => Self::Bound {
                    key: binding,
                    binding,
                },
                None => Self::Incomplete,
            },
            "shorthand_property_identifier_pattern" => Self::Bound {
                key: child,
                binding: child,
            },
            _ => Self::Unrelated,
        }
    }
}

enum ObjectValue<'scan> {
    Member(WasmMemberAliases<'scan>),
    Identifier(CallableReference<'scan>),
    Shorthand(CallableReference<'scan>),
    Incomplete,
    Other,
}

struct CallableReference<'scan> {
    node: Node<'scan>,
    name: JavaScriptName,
    source: &'scan CheckedSource,
}

enum CallableBinding {
    Imported(JavaScriptName),
    Scoped(JavaScriptName),
    Shadowed,
    Unbound,
}

impl<'scan> From<WasmMemberAliases<'scan>> for ObjectValue<'scan> {
    fn from(aliases: WasmMemberAliases<'scan>) -> Self {
        let node = aliases.value.runtime_expression();
        let source = aliases.source;
        match node.kind() {
            "identifier" => match source.name(node) {
                ReferenceName::Static(name) => {
                    Self::Identifier(CallableReference { node, name, source })
                }
                ReferenceName::Incomplete => Self::Incomplete,
                ReferenceName::Dynamic | ReferenceName::Unsupported => Self::Other,
            },
            "member_expression"
            | "subscript_expression"
            | "sequence_expression"
            | "assignment_expression"
            | "ternary_expression"
            | "binary_expression"
            | "call_expression" => Self::Member(WasmMemberAliases {
                value: node,
                ..aliases
            }),
            _ if node.is_missing() => Self::Incomplete,
            _ => Self::Other,
        }
    }
}

struct ObjectProperty<'scan> {
    key: Node<'scan>,
    name: JavaScriptName,
    value: ObjectValue<'scan>,
}

impl CallableAliasInventory {
    fn scoped_callable(&self, reference: CallableReference<'_>) -> CallableBinding {
        let CallableReference { node, source, name } = reference;
        match ScopedBinding::visible_scoped_binding(node, &name, source, &self.callables) {
            VisibleBinding::Visible(binding) => match binding.provenance {
                BindingProvenance::Callable => CallableBinding::Scoped(name),
                BindingProvenance::Module(_) | BindingProvenance::Class(_) => {
                    CallableBinding::Shadowed
                }
            },
            VisibleBinding::OutsideScope => CallableBinding::Unbound,
        }
    }

    fn identifier(&self, reference: CallableReference<'_>) -> CallableBinding {
        let Some(name) = self.imported.get(&reference.name) else {
            return self.scoped_callable(reference);
        };
        let query = BindingQuery {
            name,
            source: reference.source,
        };
        match query.root_visibility(reference.node) {
            BindingVisibility::Visible => CallableBinding::Imported(reference.name),
            BindingVisibility::Shadowed | BindingVisibility::OutsideScope => match self
                .scoped_callable(reference)
            {
                CallableBinding::Shadowed | CallableBinding::Unbound => CallableBinding::Shadowed,
                visible @ (CallableBinding::Scoped(_) | CallableBinding::Imported(_)) => visible,
            },
        }
    }

    #[must_use]
    pub(super) fn collect_named_callable_copy_alias(mut self, member: MemberBinding<'_>) -> Self {
        let MemberBinding { binding, aliases } = member;
        let "identifier" = binding.kind() else {
            return self;
        };
        let ObjectValue::Identifier(reference) = ObjectValue::from(aliases) else {
            return self;
        };
        let original = match self.identifier(reference) {
            CallableBinding::Imported(name) | CallableBinding::Scoped(name) => name,
            CallableBinding::Shadowed | CallableBinding::Unbound => return self,
        };
        let ReferenceName::Static(local) = aliases.source.name(binding) else {
            return self;
        };
        self = self.renamed(Rename {
            site: binding,
            first_line: aliases.first_line,
            original: &original,
            local: &local,
        });
        if let Some(declarator) = binding.parent()
            && let DeclarationScope::Program = DeclarationScope::from(declarator)
        {
            self.imported.insert(local);
        }
        self
    }

    fn object_member(&self, aliases: WasmMemberAliases<'_>) -> MemberResolution {
        // A qualified name can denote an earlier object property. Only a
        // tracked, visible property establishes that provenance.
        let node = aliases.value;
        if let "member_expression" | "subscript_expression" = node.kind()
            && let ReferenceName::Static(name) = aliases.source.name(node)
            && let CallableBinding::Scoped(_) = self.scoped_callable(CallableReference {
                node,
                name,
                source: aliases.source,
            })
            && let ReferenceName::Static(property) = aliases.source.member_name(node)
        {
            return MemberResolution::Callable(property);
        }
        aliases.member()
    }

    #[must_use]
    pub(super) fn collect_object_literal_aliases_in_tree(
        mut self,
        aliases: WasmMemberAliases<'_>,
    ) -> Self {
        let mut cursor = aliases.value.walk();
        if let "object" = aliases.value.kind() {
            for child in aliases.value.named_children(&mut cursor) {
                self = self.object_property(WasmMemberAliases {
                    value: child,
                    ..aliases
                });
            }
        }
        for value in aliases.value.named_children(&mut cursor) {
            self =
                self.collect_object_literal_aliases_in_tree(WasmMemberAliases { value, ..aliases });
        }
        self
    }

    #[must_use]
    fn object_property(mut self, aliases: WasmMemberAliases<'_>) -> Self {
        let child = aliases.value;
        let source = aliases.source;
        let property = match child.kind() {
            "pair" => {
                let Some(key) = child.child_by_field_name("key") else {
                    return self;
                };
                let ReferenceName::Static(name) = source.name(key) else {
                    return self;
                };
                let Some(value) = child.child_by_field_name("value") else {
                    return self;
                };
                ObjectProperty {
                    key,
                    name,
                    value: ObjectValue::from(WasmMemberAliases { value, ..aliases }),
                }
            }
            "shorthand_property_identifier" => {
                let ReferenceName::Static(name) = source.name(child) else {
                    return self;
                };
                ObjectProperty {
                    key: child,
                    name: name.clone(),
                    value: ObjectValue::Shorthand(CallableReference {
                        node: child,
                        name,
                        source,
                    }),
                }
            }
            _ => return self,
        };
        let original = match property.value {
            ObjectValue::Member(member) => match self.object_member(member) {
                MemberResolution::Callable(name) => name,
                MemberResolution::UnknownReceiver
                | MemberResolution::UnknownCallable
                | MemberResolution::Dynamic
                | MemberResolution::Incomplete
                | MemberResolution::Other => return self,
            },
            ObjectValue::Identifier(reference) | ObjectValue::Shorthand(reference) => {
                match self.identifier(reference) {
                    CallableBinding::Imported(name) | CallableBinding::Scoped(name) => name,
                    CallableBinding::Shadowed | CallableBinding::Unbound => return self,
                }
            }
            ObjectValue::Incomplete | ObjectValue::Other => return self,
        };
        self = self.renamed(Rename {
            site: property.key,
            first_line: aliases.first_line,
            original: &original,
            local: &property.name,
        });
        let Some(owner) = child
            .parent()
            .and_then(|object| object.parent())
            .filter(|parent| parent.kind() == "variable_declarator")
            .and_then(|parent| parent.child_by_field_name("name"))
        else {
            return self;
        };
        match ScopedBinding::from_declaration(owner, source, BindingProvenance::Callable) {
            Ok(mut binding) => {
                binding.name = binding.name.qualify(&property.name);
                self.callables.push(binding);
            }
            Err(
                ScopeAdmissionFailure::UnsupportedBinding
                | ScopeAdmissionFailure::MissingFunctionBody
                | ScopeAdmissionFailure::MissingDeclaration
                | ScopeAdmissionFailure::NoEnclosingScope,
            ) => {}
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use crate::javascript_literals::JavaScriptLiteralFailure;
    use crate::rust_wasm_names::RustWasmNames;
    use std::error::Error;
    use std::{fs, io};

    #[test]
    fn object_aliases_require_visible_callables_and_keep_shorthand_bindings() -> anyhow::Result<()>
    {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&rust)?;
        fs::create_dir_all(&web)?;
        fs::write(rust.join("lib.rs"), "#[wasm_bindgen] pub fn connect() {}")?;
        fs::write(
            web.join("consumer.ts"),
            r#"import { connect } from "$app-wasm";
import * as api from "$app-wasm";
register({ imported: c\u006fnnect });
register({ unbound: unknown, foreign: other.connect, absent: api.missing, dynamic: api[key] });
function shadow(connect: Other) { register({ hidden: connect }); }
function local() {
  const connect = api.connect;
  register({ scoped: connect });
  const tools = { connect };
  const { connect: fromShorthand } = tools;
  register({ fromMember: tools.connect });
}
register({ bound: api["con\x6eect"].bind(api) });
register({ branch: ready ? other.connect : api.connect });
register({ string: "connect", call: connect(), ...api });"#,
        )?;
        let findings = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            findings.iter().map(|v| v.line).collect::<Vec<_>>(),
            [3, 8, 10, 11, 13, 14]
        );
        Ok(())
    }

    #[test]
    fn tracked_properties_respect_shadowing_of_the_lexical_owner() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&rust)?;
        fs::create_dir_all(&web)?;
        fs::write(rust.join("lib.rs"), "#[wasm_bindgen] pub fn connect() {}")?;
        fs::write(
            web.join("consumer.ts"),
            r#"import { connect } from "$app-wasm";
const tools = { connect };
function visible(connect: Other) {
  register({ renamed: (tools.connect), unrelated: tools.missing });
  const { connect: copied } = tools;
}
function other(tools: Other) {
  register({ hidden: (tools.connect) });
  const { connect: hiddenCopy } = tools;
}
{
  const tools = local;
  register({ hiddenByBlock: tools["connect"] });
  const { connect: hiddenByBlockCopy } = tools;
}
register({ stillVisible: tools.connect });"#,
        )?;
        let findings = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            findings.iter().map(|v| v.line).collect::<Vec<_>>(),
            [4, 5, 16]
        );
        Ok(())
    }

    #[test]
    fn malformed_object_names_and_factory_types_stop_a_scan_with_the_literal_cause()
    -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&web)?;
        for consumer in [
            r#"register({ action: private\u{110000} });"#,
            r#"register({ private\u{110000} });"#,
            r#"function make(): Promise<private\u{110000}> { return new Vault(); }"#,
            r#"function make(): Vault { return new private\u{110000}(); }"#,
        ] {
            fs::write(web.join("consumer.ts"), consumer)?;
            let Err(error) = (RustWasmNames { root }).rust_wasm_callable_name_overrides() else {
                anyhow::bail!("malformed source must fail admission");
            };
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert!(matches!(
                error
                    .source()
                    .and_then(<dyn Error>::downcast_ref::<JavaScriptLiteralFailure>),
                Some(JavaScriptLiteralFailure::InvalidCodePoint)
            ));
            assert!(!format!("{error:?}").contains("private"));
        }
        Ok(())
    }
}
