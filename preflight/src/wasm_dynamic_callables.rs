use crate::javascript_references::{
    CheckedSource, JavaScriptName, ModuleLoad, ModuleSpecifier, ReferenceName,
};
use crate::javascript_scopes::{BindingProvenance, ScopeAdmissionFailure, ScopedBinding};
use crate::wasm_dynamic_aliases::{
    AliasResolutionFailure, AliasSpelling, NamespaceScope, Rename,
};
use crate::wasm_module_sources::inputs::ModuleSource;
use crate::wasm_module_sources::{ExportResolutionFailure, SymbolQuery, WasmModuleSources};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

#[derive(Clone, Copy)]
pub(super) struct DynamicWasmCallables<'scan> {
    pub(super) node: Node<'scan>,
    pub(super) source: &'scan CheckedSource,
    pub(super) source_path: &'scan ModuleSource<'scan>,
    pub(super) callable_names: &'scan HashSet<JavaScriptName>,
    pub(super) wasm_namespace_bindings: &'scan HashMap<JavaScriptName, ModuleSpecifier>,
}

#[derive(Default)]
pub(super) struct ScopedCallableInventory {
    pub(super) scoped_wasm_namespaces: Vec<ScopedBinding>,
    pub(super) bindings: Vec<ScopedBinding>,
    pub(super) lines: Vec<usize>,
}

enum CallbackReceiver {
    Module(ModuleSpecifier),
    Unrelated,
    Dynamic,
    Incomplete,
    ShadowedRequire,
    Unresolved(ExportResolutionFailure),
}

impl From<DynamicWasmCallables<'_>> for CallbackReceiver {
    fn from(scan: DynamicWasmCallables<'_>) -> Self {
        let Some(function) = scan.node.child_by_field_name("function") else {
            return Self::Incomplete;
        };
        match scan.source.member_name(function) {
            ReferenceName::Static(name) if name == "then" => {}
            ReferenceName::Static(_) | ReferenceName::Unsupported => return Self::Unrelated,
            ReferenceName::Dynamic => return Self::Dynamic,
            ReferenceName::Incomplete => return Self::Incomplete,
        }
        let Some(receiver) = function.child_by_field_name("object") else {
            return Self::Incomplete;
        };
        let module = match scan.source.module_load(receiver) {
            ModuleLoad::StaticImport(module) | ModuleLoad::StaticRequire(module) => module,
            ModuleLoad::Dynamic => return Self::Dynamic,
            ModuleLoad::Incomplete => return Self::Incomplete,
            ModuleLoad::ShadowedRequire => return Self::ShadowedRequire,
            ModuleLoad::OtherCall => return Self::Unrelated,
        };
        let origin = WasmModuleSources {
            module: &module,
            source_path: scan.source_path,
        };
        match origin.resolve() {
            Ok(module) => Self::Module(module),
            Err(reason) => Self::Unresolved(reason),
        }
    }
}

impl ScopedCallableInventory {
    #[must_use]
    pub(super) fn collect(mut self, scan: DynamicWasmCallables<'_>) -> Self {
        self = match scan.node.kind() {
            "variable_declarator" | "assignment_expression" => self.collect_assigned_pattern(scan),
            "call_expression" => self.collect_import_callback(scan),
            _ => self,
        };
        let mut cursor = scan.node.walk();
        for node in scan.node.named_children(&mut cursor) {
            self = self.collect(DynamicWasmCallables { node, ..scan });
        }
        self
    }

    #[must_use]
    fn collect_assigned_pattern(self, scan: DynamicWasmCallables<'_>) -> Self {
        let node = scan.node;
        let Some(pattern) = node
            .child_by_field_name("name")
            .or_else(|| node.child_by_field_name("left"))
        else {
            return self;
        };
        let "object_pattern" = pattern.kind() else {
            return self;
        };
        let Some(value) = node
            .child_by_field_name("value")
            .or_else(|| node.child_by_field_name("right"))
        else {
            return self;
        };
        match (NamespaceScope {
            source: scan.source,
            source_path: scan.source_path,
            imported: scan.wasm_namespace_bindings,
            scoped: &self.scoped_wasm_namespaces,
        })
        .resolve(value)
        {
            Ok(module) => self.collect_pattern(ModulePattern {
                scan,
                pattern,
                module: &module,
            }),
            Err(
                AliasResolutionFailure::Export(_)
                | AliasResolutionFailure::UnresolvedBinding
                | AliasResolutionFailure::UnsupportedBinding
                | AliasResolutionFailure::MissingModuleArgument
                | AliasResolutionFailure::NotModuleLoad
                | AliasResolutionFailure::WrongBindingProvenance
                | AliasResolutionFailure::UnknownInstance
                | AliasResolutionFailure::UnsupportedConstructor
                | AliasResolutionFailure::MissingMember
                | AliasResolutionFailure::UnknownClass
                | AliasResolutionFailure::Scope(_),
            ) => self,
        }
    }

    #[must_use]
    fn collect_import_callback(self, scan: DynamicWasmCallables<'_>) -> Self {
        let module = match CallbackReceiver::from(scan) {
            CallbackReceiver::Module(module) => module,
            CallbackReceiver::Unrelated
            | CallbackReceiver::Dynamic
            | CallbackReceiver::Incomplete
            | CallbackReceiver::ShadowedRequire
            // Only a resolved namespace can bind a callback parameter.
            // Fatal dependency errors are retained by ModuleInputs::finish.
            | CallbackReceiver::Unresolved(ExportResolutionFailure::Read(_) | ExportResolutionFailure::Module(_)
                | ExportResolutionFailure::NoMatchingExport | ExportResolutionFailure::RepeatedExport | ExportResolutionFailure::NoMatchingFactory) => return self,
        };
        let Some(arguments) = scan.node.child_by_field_name("arguments") else {
            return self;
        };
        // Only the first parameter of the fulfillment handler receives the
        // module. The rejection handler receives a reason.
        let mut cursor = arguments.walk();
        let Some(callback) = arguments
            .named_children(&mut cursor)
            .find(|child| child.kind() != "comment")
        else {
            return self;
        };
        let ("arrow_function" | "function_expression" | "generator_function") = callback.kind()
        else {
            return self;
        };
        let parameter = match callback.child_by_field_name("parameter") {
            Some(parameter) => parameter,
            None => {
                let Some(parameters) = callback.child_by_field_name("parameters") else {
                    return self;
                };
                let mut cursor = parameters.walk();
                let Some(parameter) = parameters
                    .named_children(&mut cursor)
                    .find(|child| child.kind() != "comment")
                else {
                    return self;
                };
                parameter
            }
        };
        let pattern = match parameter.child_by_field_name("pattern") {
            Some(pattern) => pattern,
            None => parameter,
        };
        match pattern.kind() {
            "object_pattern" => self.collect_pattern(ModulePattern {
                scan,
                pattern,
                module: &module,
            }),
            "identifier" => self.register(ScopedBinding::from_declaration(
                pattern,
                scan.source,
                BindingProvenance::Module(module),
            )),
            _ => self,
        }
    }

    #[must_use]
    fn collect_pattern(mut self, context: ModulePattern<'_>) -> Self {
        let mut cursor = context.pattern.walk();
        for child in context.pattern.named_children(&mut cursor) {
            match PatternBinding::from(child) {
                PatternBinding::Pair { authored, binding } => {
                    self = self.record_callable(CallablePattern {
                        context,
                        authored,
                        binding,
                    });
                }
                PatternBinding::Unsupported | PatternBinding::Incomplete => {}
            }
        }
        self
    }

    #[must_use]
    fn record_callable(mut self, candidate: CallablePattern<'_>) -> Self {
        let CallablePattern {
            context,
            authored,
            binding,
        } = candidate;
        let scan = context.scan;
        let exported = match scan.source.name(authored) {
            ReferenceName::Static(name) if scan.callable_names.contains(&name) => name,
            ReferenceName::Static(_)
            | ReferenceName::Dynamic
            | ReferenceName::Unsupported
            | ReferenceName::Incomplete => return self,
        };
        let query = SymbolQuery {
            module: context.module,
            exported_name: &exported,
            source_path: scan.source_path,
        };
        let name = match query.resolve() {
            Ok(name) => name,
            // Skip this property only. The scan owner handles unreadable modules.
            Err(
                ExportResolutionFailure::Read(_)
                | ExportResolutionFailure::Module(_)
                | ExportResolutionFailure::NoMatchingExport
                | ExportResolutionFailure::RepeatedExport
                | ExportResolutionFailure::NoMatchingFactory,
            ) => return self,
        };
        let scoped =
            ScopedBinding::from_declaration(binding, scan.source, BindingProvenance::Callable)
                .inspect(|scoped| {
                    if let Rename::At(line) = Rename::from(AliasSpelling {
                        original: &name,
                        local: &scoped.name,
                        line: 1 + authored.start_position().row,
                    }) {
                        self.lines.push(line);
                    }
                });
        self.register(scoped)
    }

    #[must_use]
    fn register(mut self, admission: Result<ScopedBinding, ScopeAdmissionFailure>) -> Self {
        match admission {
            Ok(scoped) => match scoped.provenance {
                BindingProvenance::Callable => self.bindings.push(scoped),
                BindingProvenance::Module(_) => self.scoped_wasm_namespaces.push(scoped),
                BindingProvenance::Class(_) => {}
            },
            // Incomplete syntax and unsupported patterns cannot create a
            // binding outside the callback. Continue with sibling parameters.
            Err(
                ScopeAdmissionFailure::UnsupportedBinding
                | ScopeAdmissionFailure::MissingFunctionBody
                | ScopeAdmissionFailure::NoEnclosingScope
                | ScopeAdmissionFailure::MissingDeclaration,
            ) => {}
        }
        self
    }
}

#[derive(Clone, Copy)]
struct ModulePattern<'a> {
    scan: DynamicWasmCallables<'a>,
    module: &'a ModuleSpecifier,
    pattern: Node<'a>,
}

struct CallablePattern<'a> {
    context: ModulePattern<'a>,
    authored: Node<'a>,
    binding: Node<'a>,
}

enum PatternBinding<'tree> {
    Pair {
        authored: Node<'tree>,
        binding: Node<'tree>,
    },
    Unsupported,
    Incomplete,
}

impl<'tree> From<Node<'tree>> for PatternBinding<'tree> {
    fn from(child: Node<'tree>) -> Self {
        match child.kind() {
            "pair_pattern" => {
                let Some(authored) = child.child_by_field_name("key") else {
                    return Self::Incomplete;
                };
                let Some(binding) = child.child_by_field_name("value") else {
                    return Self::Incomplete;
                };
                Self::Pair { authored, binding }
            }
            "shorthand_property_identifier_pattern" => Self::Pair {
                authored: child,
                binding: child,
            },
            "object_assignment_pattern" => match child.child_by_field_name("left") {
                Some(binding) => Self::Pair {
                    authored: binding,
                    binding,
                },
                None => Self::Incomplete,
            },
            _ => Self::Unsupported,
        }
    }
}
