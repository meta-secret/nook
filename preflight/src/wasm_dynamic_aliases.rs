use crate::javascript_references::{CheckedSource, JavaScriptName, ModuleSpecifier, ReferenceName};
use crate::javascript_scopes::{Assignment, BindingInvalidation, ScopeAdmissionFailure};
use crate::typescript_runtime::TypeScriptRuntimeNode;
mod classes;
mod factory_members;
mod resolution;
pub(crate) use classes::ClassScope;
use factory_members::{FactoryMember, RuntimeReceivers};
use resolution::DefaultCallable;
pub(crate) use resolution::NamespaceScope;

#[derive(Clone, Copy)]
pub(super) struct DynamicWasmAliases<'scan> {
    pub(super) site: DirectWasmAliases<'scan>,
    pub(super) module: &'scan ModuleSpecifier,
    pub(super) origin: ImportOrigin,
}
use crate::wasm_module_sources::inputs::ModuleSource;
use std::collections::{HashMap, HashSet};

use crate::javascript_scopes::ScopedBinding;
use crate::rust_wasm_names::IndexedExports;
use crate::wasm_direct_aliases::{DirectAliasInventory, DirectWasmAliases, ImportOrigin};
use crate::wasm_dynamic_callables::{DynamicWasmCallables, ScopedCallableInventory};
use crate::wasm_factories::{FactoryBindings, WasmInstanceFactories};
use crate::wasm_inventory::WasmTypeInventory;
use crate::wasm_local_reexports::LocalWasmReexports;
use crate::wasm_member_aliases::{
    AliasDescent, CallableAliasInventory, MemberBinding, PatternAliases, WasmMemberAliases,
};
use crate::wasm_module_sources::{ExportResolutionFailure, ModuleResolutionFailure};
use tree_sitter::Tree;

mod imports;

pub(super) struct WasmScript<'a> {
    pub(super) source: &'a CheckedSource,
    pub(super) source_path: &'a ModuleSource<'a>,
    pub(super) exports: &'a IndexedExports,
    pub(super) tree: &'a Tree,
}

struct ImportedScript<'a> {
    parsed: WasmScript<'a>,
    imports: DirectAliasInventory,
}

struct ResolvedScript<'a> {
    source: &'a CheckedSource,
    tree: &'a Tree,
    imported_callable_bindings: HashSet<JavaScriptName>,
    lines: Vec<usize>,
}

impl WasmScript<'_> {
    pub(super) fn check(self) -> Vec<usize> {
        self.imports().resolve().check_reexports()
    }
}

impl<'a> WasmScript<'a> {
    fn imports(self) -> ImportedScript<'a> {
        let imports = DirectAliasInventory::default().collect(DirectWasmAliases {
            node: self.tree.root_node(),
            source: self.source,
            source_path: self.source_path,
            inventory: &self.exports.inventory,
        });
        ImportedScript {
            parsed: self,
            imports,
        }
    }
}

impl<'a> ImportedScript<'a> {
    fn resolve(self) -> ResolvedScript<'a> {
        let WasmScript {
            source,
            source_path,
            exports,
            tree,
        } = self.parsed;
        let inventory = &exports.inventory;
        let DirectAliasInventory {
            wasm_namespace_bindings,
            wasm_class_bindings,
            imported_callable_bindings,
            lines,
        } = self.imports;
        let node = tree.root_node();
        let FactoryBindings {
            scoped: scoped_wasm_factories,
            imported: imported_wasm_factories,
            typed_instances: scoped_wasm_instances,
        } = WasmInstanceFactories {
            node,
            source,
            source_path,
            wasm_class_bindings: &wasm_class_bindings,
            inventory,
        }
        .collect();
        let scoped_wasm_runtime_receivers = RuntimeReceivers::default().collect(Assignment {
            reference: node,
            source,
        });
        let scoped_callables = ScopedCallableInventory {
            lines,
            ..Default::default()
        }
        .collect(DynamicWasmCallables {
            node,
            source,
            source_path,
            callable_names: &inventory.callable_names,
            wasm_namespace_bindings: &wasm_namespace_bindings,
        });
        let scope = DynamicScopeInventory {
            namespaces: scoped_callables.scoped_wasm_namespaces,
            instances: scoped_wasm_instances,
            callable: CallableAliasInventory {
                callables: scoped_callables.bindings,
                imported: imported_callable_bindings,
                lines: scoped_callables.lines,
            },
        };
        let traversal = DynamicAliasTraversal {
            node,
            source,
            source_path,
            first_line: 1,
            callable_names: &inventory.callable_names,
            wasm_type_names: &inventory.type_names,
            wasm_types: &inventory.types,
            wasm_namespace_bindings: &wasm_namespace_bindings,
            wasm_class_bindings: &wasm_class_bindings,
            wasm_instance_bindings: &HashMap::new(),
            wasm_instance_factories: &imported_wasm_factories,
            scoped_wasm_factories: &scoped_wasm_factories,
            scoped_wasm_runtime_receivers: &scoped_wasm_runtime_receivers,
        };
        let resolved = scope
            .collect(traversal)
            .resolve_object_aliases(traversal)
            .collect(traversal);
        ResolvedScript {
            source,
            tree,
            imported_callable_bindings: resolved.callable.imported,
            lines: resolved.callable.lines,
        }
    }
}

impl DynamicScopeInventory {
    #[must_use]
    fn resolve_object_aliases(mut self, traversal: DynamicAliasTraversal<'_>) -> Self {
        self.callable = self
            .callable
            .collect_object_literal_aliases_in_tree(WasmMemberAliases {
                value: traversal.node,
                source: traversal.source,
                source_path: traversal.source_path,
                first_line: traversal.first_line,
                callable_names: traversal.callable_names,
                wasm_type_names: traversal.wasm_type_names,
                wasm_types: traversal.wasm_types,
                wasm_namespace_bindings: traversal.wasm_namespace_bindings,
                wasm_class_bindings: traversal.wasm_class_bindings,
                wasm_instance_bindings: traversal.wasm_instance_bindings,
                scoped_wasm_namespaces: &self.namespaces,
                scoped_wasm_instances: &self.instances,
            });
        self
    }
}

impl ResolvedScript<'_> {
    fn check_reexports(self) -> Vec<usize> {
        let mut lines = LocalWasmReexports {
            node: self.tree.root_node(),
            source: self.source,
            first_line: 1,
            imported_callable_bindings: &self.imported_callable_bindings,
            lines: self.lines,
        }
        .collect_local_wasm_reexport_aliases();
        lines.sort_unstable();
        lines.dedup();
        lines
    }
}

pub(super) struct AliasSpelling<'a> {
    pub(super) original: &'a JavaScriptName,
    pub(super) local: &'a JavaScriptName,
    pub(super) line: usize,
}

pub(super) enum Rename {
    Original,
    At(usize),
}

impl From<AliasSpelling<'_>> for Rename {
    fn from(spelling: AliasSpelling<'_>) -> Self {
        let AliasSpelling {
            original,
            local,
            line,
        } = spelling;
        match local == original {
            true => Self::Original,
            false => Self::At(line),
        }
    }
}

#[derive(Default)]
struct DynamicScopeInventory {
    namespaces: Vec<ScopedBinding>,
    instances: Vec<ScopedBinding>,
    callable: CallableAliasInventory,
}
impl DynamicScopeInventory {
    fn collect(mut self, request: DynamicAliasTraversal<'_>) -> Self {
        let DynamicAliasTraversal {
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
            wasm_instance_factories,
            scoped_wasm_factories,
            scoped_wasm_runtime_receivers,
        } = request;
        if matches!(
            node.kind(),
            "assignment_expression" | "augmented_assignment_expression"
        ) && let (Some(binding), Some(value)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) {
            if !node
                .children(&mut node.walk())
                .any(|child| matches!(child.kind(), "||=" | "??="))
            {
                self = self.invalidate(binding, source);
            }
            (self, _) = self.observe(BindingAliasObservation {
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
                wasm_instance_factories,
                scoped_wasm_factories,
                scoped_wasm_runtime_receivers,
            });
        }
        if matches!(
            node.kind(),
            "variable_declarator"
                | "public_field_definition"
                | "required_parameter"
                | "optional_parameter"
        ) && let (Some(binding), Some(value)) = (
            node.child_by_field_name("name")
                .or_else(|| node.child_by_field_name("pattern")),
            node.child_by_field_name("value"),
        ) {
            let descent;
            (self, descent) = self.observe(BindingAliasObservation {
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
                wasm_instance_factories,
                scoped_wasm_factories,
                scoped_wasm_runtime_receivers,
            });
            if matches!(descent, AliasDescent::Complete) {
                return self;
            }
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self = self.collect(DynamicAliasTraversal {
                node: child,
                ..request
            });
        }
        self
    }
    fn invalidate(mut self, binding: tree_sitter::Node<'_>, source: &CheckedSource) -> Self {
        let binding = binding.runtime_expression();
        if !matches!(
            binding.kind(),
            "identifier" | "member_expression" | "subscript_expression"
        ) {
            return self;
        }
        let ReferenceName::Static(ref name) = source.name(binding) else {
            return self;
        };
        (self.namespaces, _) = ScopedBinding::invalidate_visible_scoped_binding(
            binding,
            name,
            source,
            self.namespaces,
        );
        (self.instances, _) =
            ScopedBinding::invalidate_visible_scoped_binding(binding, name, source, self.instances);
        let invalidated;
        (self.callable.callables, invalidated) = ScopedBinding::invalidate_visible_scoped_binding(
            binding,
            name,
            source,
            self.callable.callables,
        );
        if matches!(invalidated, BindingInvalidation::Invalidated) && binding.kind() == "identifier"
        {
            self.callable.imported.remove(name);
        }
        self
    }
    fn observe(mut self, request: BindingAliasObservation<'_>) -> (Self, AliasDescent) {
        let request = BindingAliasObservation {
            binding: request.binding.runtime_expression(),
            value: request.value.runtime_expression(),
            ..request
        };
        let BindingAliasObservation {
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
            ..
        } = request;
        match request.default_callable() {
            DefaultCallable::Bound(scoped) => {
                self.callable
                    .lines
                    .push(first_line + binding.start_position().row);
                self.callable.callables.push(scoped);
                return (self, AliasDescent::Complete);
            }
            // ModuleInputs retains unreadable dependencies for the enclosing scan.
            DefaultCallable::UnresolvedExport(
                ExportResolutionFailure::Read(_)
                | ExportResolutionFailure::Module(
                    ModuleResolutionFailure::Unreadable(_)
                    | ModuleResolutionFailure::ParentlessSource
                    | ModuleResolutionFailure::OutsideRepository,
                ),
            ) => return (self, AliasDescent::Descend),
            // The default can point at an external package while the same
            // facade still forwards individual WASM members.
            DefaultCallable::UnresolvedExport(
                ExportResolutionFailure::Module(ModuleResolutionFailure::Resolve(_))
                | ExportResolutionFailure::RepeatedExport
                | ExportResolutionFailure::NoMatchingExport
                | ExportResolutionFailure::NoMatchingFactory,
            )
            | DefaultCallable::OtherCall
            | DefaultCallable::OtherPattern
            | DefaultCallable::Dynamic
            | DefaultCallable::ShadowedRequire
            | DefaultCallable::Incomplete => {}
        }
        self = self.collect_bindings(request);
        let descent;
        let member = MemberBinding {
            binding,
            aliases: WasmMemberAliases {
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
                scoped_wasm_namespaces: &self.namespaces,
                scoped_wasm_instances: &self.instances,
            },
        };
        PatternAliases {
            inventory: self.callable,
            descent,
        } = self.callable.collect_destructuring_aliases(member);
        if let AliasDescent::Complete = descent {
            return (self, descent);
        }
        match request.factory_member() {
            FactoryMember::Known(alias) => {
                self.callable = self.callable.register_factory_method(alias);
                return (self, AliasDescent::Complete);
            }
            FactoryMember::Unknown
            | FactoryMember::Dynamic
            | FactoryMember::Incomplete
            | FactoryMember::Unrelated
            | FactoryMember::OutsideScope
            | FactoryMember::DifferentBinding => {}
        }
        self.callable = self.callable.collect_namespace_member_alias(member);
        self.callable = self.callable.collect_named_callable_copy_alias(member);
        (self, AliasDescent::Descend)
    }
}
#[derive(Clone, Copy)]
struct DynamicAliasTraversal<'a> {
    node: tree_sitter::Node<'a>,
    source: &'a CheckedSource,
    source_path: &'a ModuleSource<'a>,
    first_line: usize,
    callable_names: &'a HashSet<JavaScriptName>,
    wasm_type_names: &'a HashSet<JavaScriptName>,
    wasm_types: &'a WasmTypeInventory,
    wasm_namespace_bindings: &'a HashMap<JavaScriptName, ModuleSpecifier>,
    wasm_class_bindings: &'a HashMap<JavaScriptName, JavaScriptName>,
    wasm_instance_bindings: &'a HashMap<JavaScriptName, JavaScriptName>,
    wasm_instance_factories: &'a HashMap<JavaScriptName, JavaScriptName>,
    scoped_wasm_factories: &'a [ScopedBinding],
    scoped_wasm_runtime_receivers: &'a RuntimeReceivers,
}

#[derive(Clone, Copy)]
struct BindingAliasObservation<'a> {
    binding: tree_sitter::Node<'a>,
    value: tree_sitter::Node<'a>,
    source: &'a CheckedSource,
    source_path: &'a ModuleSource<'a>,
    first_line: usize,
    callable_names: &'a HashSet<JavaScriptName>,
    wasm_type_names: &'a HashSet<JavaScriptName>,
    wasm_types: &'a WasmTypeInventory,
    wasm_namespace_bindings: &'a HashMap<JavaScriptName, ModuleSpecifier>,
    wasm_class_bindings: &'a HashMap<JavaScriptName, JavaScriptName>,
    wasm_instance_bindings: &'a HashMap<JavaScriptName, JavaScriptName>,
    wasm_instance_factories: &'a HashMap<JavaScriptName, JavaScriptName>,
    scoped_wasm_factories: &'a [ScopedBinding],
    scoped_wasm_runtime_receivers: &'a RuntimeReceivers,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum AliasResolutionFailure {
    #[error("could not resolve WASM export")]
    Export(#[from] ExportResolutionFailure),
    #[error("unsupported binding")]
    UnsupportedBinding,
    #[error("unresolved binding")]
    UnresolvedBinding,
    #[error("unknown WASM instance")]
    UnknownInstance,
    #[error("unsupported constructor")]
    UnsupportedConstructor,
    #[error("missing member")]
    MissingMember,
    #[error("unknown WASM class")]
    UnknownClass,
    #[error("missing module argument")]
    MissingModuleArgument,
    #[error("not a module load")]
    NotModuleLoad,
    #[error("unexpected binding provenance")]
    WrongBindingProvenance,
    #[error("{0}")]
    Scope(#[from] ScopeAdmissionFailure),
}

#[cfg(test)]
mod tests {
    use crate::RustWasmNames;
    use std::{fs, io};
    use tempfile::TempDir;

    struct AliasScript<'a>(&'a str);

    impl AliasScript<'_> {
        fn prepare(&self) -> io::Result<TempDir> {
            let Self(script) = self;
            let checkout = tempfile::tempdir()?;
            let root = checkout.path();
            let web = root.join("nook-app/nook-web");
            let rust = root.join("nook-app/nook-platform/nook-wasm/src");
            fs::create_dir_all(&rust)?;
            fs::create_dir_all(&web)?;
            fs::write(
                rust.join("lib.rs"),
                r"#[wasm_bindgen] pub fn first() {}
#[wasm_bindgen] pub fn second() {}
#[wasm_bindgen] pub fn third() {}
#[wasm_bindgen] pub struct NookVaultManager;
#[wasm_bindgen] impl NookVaultManager { pub fn connect(&self) {} }
#[wasm_bindgen] pub struct Other;
#[wasm_bindgen] pub fn create() -> Other { Other }
#[wasm_bindgen] impl Other { pub fn inspect(&self) {} }",
            )?;
            fs::write(web.join("consumer.ts"), script)?;
            Ok(checkout)
        }

        fn assert_lines(&self, expected: &[usize]) -> io::Result<()> {
            let checkout = self.prepare()?;
            let violations = RustWasmNames {
                root: checkout.path(),
            }
            .rust_wasm_callable_name_overrides()?;
            let lines = violations.iter().map(|v| v.line).collect::<Vec<_>>();
            assert_eq!(lines, expected);
            Ok(())
        }
    }

    #[test]
    fn named_specifiers_register_original_repeated_and_renamed_locals() -> io::Result<()> {
        AliasScript(
            r#"import { first,
    second as s\u0065cond,
    third as local } from "$app-wasm";
const a = first;
const b = second;
const c = local;
const noBinding = third;
export { first as exported } from "$app-wasm";
const noImport = exported;"#,
        )
        .assert_lines(&[3, 4, 5, 6, 8])
    }

    #[test]
    fn an_incomplete_alias_does_not_register_the_imported_name() -> io::Result<()> {
        AliasScript(
            r#"import { first /* alias */ as } from "$app-wasm";
const ignored = first;
import { second as valid } from "$app-wasm";
const copied = valid;"#,
        )
        .assert_lines(&[3, 4])
    }

    #[test]
    fn copied_classes_respect_the_declaration_and_assignment_ranges() -> io::Result<()> {
        AliasScript(
            r#"import * as wasm from "$app-wasm";
import { NookVaultManager as Original } from "$app-wasm";
const tooEarly = new Inside().connect;
{
  const { unrelated, [key]: Dynamic, Other: { nested }, NookVaultManager: Inside } = wasm;
  const valid = new Inside().connect;
  const unknown = new Dynamic().connect;
}
const outside = new Inside().connect;
let Assigned;
const before = new Assigned().connect;
Assigned = Original;
const after = new Assigned().connect;
function local(Original: Foreign) {
  const Copied = Original;
  const hidden = new Copied().connect;
}
const Qualified = wasm.NookVaultManager;
const visible = new Qualified().connect;
function localNamespace(wasm: Foreign) {
  const Shadowed = wasm.NookVaultManager;
  const hidden = new Shadowed().connect;
}"#,
        )
        .assert_lines(&[6, 13, 19])
    }

    #[test]
    fn factory_aliases_require_a_known_method_and_a_static_target() -> io::Result<()> {
        AliasScript(
            r#"import type * /* name */ as api from "$app-wasm";
function make(): api.NookVaultManager { throw new Error(); }
const direct = make().connect;
const wrongClass = make().inspect;
const unknown = make()[key];
target[key] = make().connect;
target["visible"] = make()["con\u006eect"];
const connect = make().connect;
const copy = connect;
function local(make: OtherFactory) { const hidden = make().connect; }"#,
        )
        .assert_lines(&[3, 7, 9])
    }

    #[test]
    fn namespace_factory_takes_precedence_over_a_local_factory_with_the_same_name() -> io::Result<()>
    {
        let checkout = AliasScript(
            r#"import * as factory from "./factory";
import type { Other } from "$app-wasm";
function create(): Other { throw new Error(); }
const fromImport = factory.create().connect;
const wrongClass = factory.create().inspect;
const fromScope = create().inspect;"#,
        )
        .prepare()?;
        let root = checkout.path();
        fs::write(
            root.join("nook-app/nook-web/factory.ts"),
            r#"import { NookVaultManager } from "$app-wasm";
export function create(): NookVaultManager { throw new Error(); }"#,
        )?;
        let violations = RustWasmNames { root }.rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations.iter().map(|v| v.line).collect::<Vec<_>>(),
            [4, 6]
        );
        Ok(())
    }

    #[test]
    fn runtime_receivers_require_a_checked_global_property() -> io::Result<()> {
        AliasScript(
            r#"const runtime = window["__nook\u0056ault"];
const firstManager = runtime.requireManager();
const connected = firstManager.connect;
const secondManager = globalThis.__nookVault.requireManager();
const copied = secondManager.connect;
const dynamic = window[__nookVault].requireManager();
const ignored = dynamic.connect;
const foreign = sdk.__nookVault.requireManager();
const unrelated = foreign.connect;"#,
        )
        .assert_lines(&[3, 5])
    }

    #[test]
    fn callback_bindings_only_follow_visible_static_wasm_loads() -> io::Result<()> {
        AliasScript(
            r#"import("$app-wasm").then(({ first: a }) => a());
require("nook-wasm")["then"](({ second: b }) => b());
import(path).then(({ first: c }) => c());
import().then(({ first: d }) => d());
other("$app-wasm").then(({ first: e }) => e());
function local(require: Loader) { require("nook-wasm").then(({ first: f }) => f()); }
import("third-party").then(({ first: g }) => g());
import("$app-wasm")[then](({ first: h }) => h());
import("$app-wasm").then((api) => { const actual = api.first; });
const unrelated = api.first;"#,
        )
        .assert_lines(&[1, 2, 9])
    }

    #[test]
    fn factory_owners_do_not_cross_qualified_or_independent_bindings() -> io::Result<()> {
        AliasScript(
            r#"import type { NookVaultManager } from "$app-wasm";
function make(): NookVaultManager { throw new Error(); }
const valid = make().connect;
const unrelated = sdk.make().connect;
const foreign = sdk.make();
const wrong = foreign.connect;
target.connect = make().connect;
const detached = connect;
const actual = make();
const good = actual.connect;"#,
        )
        .assert_lines(&[3, 10])
    }

    #[test]
    fn assigned_classes_follow_outer_declarations_and_invocation_boundaries() -> io::Result<()> {
        AliasScript(
            r#"import { NookVaultManager as Original, Other } from "$app-wasm";
let Assigned;
const early = new Assigned().connect;
{ Assigned = Original; }
const valid = new Assigned().connect;
Assigned = Other;
const stale = new Assigned().connect;
const current = new Assigned().inspect;
{ let Assigned; Assigned = Foreign; }
const preserved = new Assigned().inspect;
Assigned = Foreign;
const replaced = new Assigned().inspect;
let Shadowed;
{ let Shadowed; Shadowed = Original; }
const unrelated = new Shadowed().connect;
let Deferred;
function activate() { Deferred = Original; }
const pending = new Deferred().connect;
activate();
const observed = new Deferred().connect;
let Idle;
function uncalled() { Idle = Original; }
const never = new Idle().connect;"#,
        )
        .assert_lines(&[5, 8, 10, 20])
    }

    #[test]
    fn class_assignment_reads_the_previous_value_before_replacing_it() -> io::Result<()> {
        AliasScript(
            r#"import { NookVaultManager as Original } from "$app-wasm";
let Assigned;
{ Assigned = Original; }
Assigned = new Assigned().connect;
const stale = new Assigned().connect;"#,
        )
        .assert_lines(&[4])
    }

    #[test]
    fn external_misses_preserve_sibling_namespaces_class_copies_and_factories() -> io::Result<()> {
        let checkout = AliasScript(
            r#"import { NookVaultManager } from "./barrel";
const alias = NookVaultManager.first;
const unrelated = new NookVaultManager().connect;
import * as barrel from "./barrel";
import * as wasm from "$app-wasm";
function ignored() { const { NookVaultManager: Copy } = barrel; }
const { NookVaultManager: Copy } = wasm;
const visible = new Copy().connect;
const manager = barrel.create();
const actual = manager.connect;
const wrong = manager.inspect;"#,
        )
        .prepare()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        fs::write(
            web.join("bridge.ts"),
            r#"export * as NookVaultManager from "$app-wasm";
import { NookVaultManager as Vault } from "$app-wasm";
export function create(): Vault { throw new Error(); }"#,
        )?;
        fs::write(
            web.join("barrel.ts"),
            r#"export * from "third-party"; export * from "./bridge";"#,
        )?;
        let violations = RustWasmNames { root }.rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations.iter().map(|v| v.line).collect::<Vec<_>>(),
            [2, 8, 10]
        );
        Ok(())
    }

    #[test]
    fn namespace_classes_must_be_forwarded_by_the_selected_source() -> io::Result<()> {
        let checkout = AliasScript(
            r#"import * as facade from "./facade";
import * as real from "$app-wasm";
const foreign = new facade.NookVaultManager().connect;
const { NookVaultManager: Shadow } = facade;
const local = new Shadow().connect;
const direct = new real.NookVaultManager().connect;
const { NookVaultManager: Checked } = real;
const actual = new Checked().connect;
const scoped = require("./facade");
const loaded = new scoped.NookVaultManager().connect;
const { NookVaultManager: Scoped } = scoped;
const nested = new Scoped().connect;
const preserved = facade.first;"#,
        )
        .prepare()?;
        let root = checkout.path();
        fs::write(
            root.join("nook-app/nook-web/facade.ts"),
            r#"export { first } from "$app-wasm";
export class NookVaultManager { connect() {} }"#,
        )?;
        let violations = RustWasmNames { root }.rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations.iter().map(|v| v.line).collect::<Vec<_>>(),
            [6, 8, 13]
        );
        Ok(())
    }

    #[test]
    fn callback_module_belongs_to_the_fulfillment_value() -> io::Result<()> {
        AliasScript(
            r#"import("$app-wasm").then(api => { const single = api.first; });
import("$app-wasm").then(({ first: resolved },
    { second: extra }) => {},
    ({ third: rejected }) => {});
import("$app-wasm").then(handle, ({ first: fail }) => {});
import("$app-wasm").then(/* fulfilled */ ({ second: kept }) => {});"#,
        )
        .assert_lines(&[1, 2, 6])
    }
}
