use crate::javascript_references::{
    CheckedSource, ImportStatement, JavaScriptName, ModuleSpecifier, NamespaceImport,
    ReferenceName, Specifier, TypeAnnotation,
};
use crate::javascript_scopes::{
    BindingProvenance, BindingQuery, BindingVisibility, ScopeAdmissionFailure, ScopedBinding,
};
use crate::typescript_runtime::{ImportUse, TypeScriptRuntimeNode};
use crate::wasm_inventory::WasmInventory;
use crate::wasm_module_sources::inputs::ModuleSource;
use crate::wasm_module_sources::{ExportResolutionFailure, SymbolQuery};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

pub(crate) mod values;
use values::{FactoryResult, FactorySite};

#[derive(Clone, Copy)]
pub(super) struct WasmInstanceFactories<'scan> {
    pub(super) node: Node<'scan>,
    pub(super) source: &'scan CheckedSource,
    pub(super) source_path: &'scan ModuleSource<'scan>,
    pub(super) wasm_class_bindings: &'scan HashMap<JavaScriptName, JavaScriptName>,
    pub(super) inventory: &'scan WasmInventory,
}

pub(super) struct FactoryBindings {
    pub(super) scoped: Vec<ScopedBinding>,
    pub(super) imported: HashMap<JavaScriptName, JavaScriptName>,
    pub(super) typed_instances: Vec<ScopedBinding>,
}

#[derive(Default)]
struct LocalBindings {
    factories: Vec<ScopedBinding>,
    instances: Vec<ScopedBinding>,
    receivers: HashSet<JavaScriptName>,
}

impl WasmInstanceFactories<'_> {
    pub(super) fn collect(self) -> FactoryBindings {
        let locals = LocalBindings::default().visit(self);
        // A call can precede the member alias that requires its return type.
        // Resolve imports only for calls observed on those receivers.
        let calls = FactoryCalls {
            receivers: &locals.receivers,
            names: HashSet::new(),
        }
        .visit(self);
        let imports = ImportedFactories {
            calls: &calls.names,
            bindings: HashMap::new(),
        }
        .visit(self);
        FactoryBindings {
            scoped: locals.factories,
            imported: imports.bindings,
            typed_instances: locals.instances,
        }
    }
}

enum FunctionShape {
    Declaration,
    Expression,
    Method,
    Other,
}

impl From<Node<'_>> for FunctionShape {
    fn from(node: Node<'_>) -> Self {
        match node.kind() {
            "function_declaration" | "generator_function_declaration" => Self::Declaration,
            "function_expression" | "generator_function" | "arrow_function" => Self::Expression,
            "method_definition" => Self::Method,
            _ => Self::Other,
        }
    }
}

enum ReturnAnnotation {
    WasmClass(JavaScriptName),
    OtherType,
    Absent,
    Incomplete,
}

enum FactoryEvidence {
    Annotated(JavaScriptName),
    Inferred(JavaScriptName),
    NoConstructedClass,
    Incomplete,
}

impl WasmInstanceFactories<'_> {
    fn return_annotation(self) -> ReturnAnnotation {
        let Some(node) = self.node.child_by_field_name("return_type") else {
            return ReturnAnnotation::Absent;
        };
        let name = match self.source.annotation(node) {
            TypeAnnotation::Plain(name) | TypeAnnotation::Promise(name) => name,
            TypeAnnotation::Other => return ReturnAnnotation::OtherType,
            TypeAnnotation::Incomplete => return ReturnAnnotation::Incomplete,
        };
        match self.wasm_class_bindings.get(&name) {
            Some(class) => ReturnAnnotation::WasmClass(class.clone()),
            None => ReturnAnnotation::OtherType,
        }
    }

    fn factory_evidence(self) -> FactoryEvidence {
        match self.return_annotation() {
            ReturnAnnotation::WasmClass(class) => return FactoryEvidence::Annotated(class),
            ReturnAnnotation::Incomplete => return FactoryEvidence::Incomplete,
            ReturnAnnotation::Absent | ReturnAnnotation::OtherType => {}
        }
        let Some(body) = self.node.child_by_field_name("body") else {
            return FactoryEvidence::Incomplete;
        };
        self.returned_class(FactorySite::Body(body))
    }

    fn returned_class(self, site: FactorySite<'_>) -> FactoryEvidence {
        match FactoryResult::from(site) {
            FactoryResult::Constructor(node) => self.constructed_class(node),
            FactoryResult::NoConstructor => FactoryEvidence::NoConstructedClass,
            FactoryResult::Incomplete => FactoryEvidence::Incomplete,
            FactoryResult::Choice(arms) => {
                self.first_class(arms.into_iter().map(FactorySite::Expression))
            }
            FactoryResult::Statements(node) => {
                let mut cursor = node.walk();
                self.first_class(node.named_children(&mut cursor).map(FactorySite::Statement))
            }
        }
    }

    fn first_class<'tree>(
        self,
        sites: impl Iterator<Item = FactorySite<'tree>>,
    ) -> FactoryEvidence {
        let mut evidence = FactoryEvidence::NoConstructedClass;
        for site in sites {
            match self.returned_class(site) {
                found @ (FactoryEvidence::Inferred(_) | FactoryEvidence::Annotated(_)) => {
                    return found;
                }
                FactoryEvidence::Incomplete => evidence = FactoryEvidence::Incomplete,
                FactoryEvidence::NoConstructedClass => {}
            }
        }
        evidence
    }

    fn constructed_class(self, node: Node<'_>) -> FactoryEvidence {
        let Some(constructor) = node.child_by_field_name("constructor") else {
            return FactoryEvidence::Incomplete;
        };
        let name = match self.source.name(constructor) {
            ReferenceName::Static(name) => name,
            ReferenceName::Dynamic | ReferenceName::Unsupported => {
                return FactoryEvidence::NoConstructedClass;
            }
            ReferenceName::Incomplete => return FactoryEvidence::Incomplete,
        };
        let Some(class) = self.wasm_class_bindings.get(&name) else {
            return FactoryEvidence::NoConstructedClass;
        };
        let query = BindingQuery {
            name: &name,
            source: self.source,
        };
        match query.root_visibility(constructor) {
            BindingVisibility::Visible => FactoryEvidence::Inferred(class.clone()),
            BindingVisibility::Shadowed | BindingVisibility::OutsideScope => {
                FactoryEvidence::NoConstructedClass
            }
        }
    }
}

impl LocalBindings {
    #[must_use]
    fn visit(mut self, site: WasmInstanceFactories<'_>) -> Self {
        self = match FunctionShape::from(site.node) {
            shape @ (FunctionShape::Declaration | FunctionShape::Expression) => {
                self.factory(FactoryFunction { site, shape })
            }
            FunctionShape::Other | FunctionShape::Method => match site.node.kind() {
                "required_parameter" | "optional_parameter" | "public_field_definition" => {
                    self.typed_instance(site)
                }
                "variable_declarator" | "assignment_expression" => self.receiver(site),
                _ => self,
            },
        };
        let mut cursor = site.node.walk();
        for node in site.node.named_children(&mut cursor) {
            self = self.visit(WasmInstanceFactories { node, ..site });
        }
        self
    }

    #[must_use]
    fn factory(mut self, function: FactoryFunction<'_>) -> Self {
        let FactoryFunction { site, shape } = function;
        let class = match site.factory_evidence() {
            FactoryEvidence::Annotated(class) | FactoryEvidence::Inferred(class) => class,
            FactoryEvidence::NoConstructedClass | FactoryEvidence::Incomplete => return self,
        };
        let binding = match site.node.child_by_field_name("name") {
            Some(binding) => binding,
            None => match site
                .node
                .parent()
                .filter(|parent| parent.kind() == "variable_declarator")
                .and_then(|parent| parent.child_by_field_name("name"))
            {
                Some(binding) => binding,
                None => return self,
            },
        };
        let mut factory = match ScopedBinding::from_declaration(
            binding,
            site.source,
            BindingProvenance::Class(class),
        ) {
            Ok(factory) => factory,
            Err(
                ScopeAdmissionFailure::MissingDeclaration
                | ScopeAdmissionFailure::MissingFunctionBody
                | ScopeAdmissionFailure::NoEnclosingScope
                | ScopeAdmissionFailure::UnsupportedBinding,
            ) => return self,
        };
        if let FunctionShape::Declaration = shape {
            let Some(scope) = site.node.parent() else {
                return self;
            };
            factory.scope_start = scope.start_byte();
            factory.scope_end = scope.end_byte();
            factory.declaration_end = factory.scope_start;
        }
        self.factories.push(factory);
        self
    }

    #[must_use]
    fn typed_instance(mut self, site: WasmInstanceFactories<'_>) -> Self {
        let node = site.node;
        let Some(binding) = node
            .child_by_field_name("name")
            .or_else(|| node.child_by_field_name("pattern"))
        else {
            return self;
        };
        let Some(annotation) = node.child_by_field_name("type") else {
            return self;
        };
        let TypeAnnotation::Plain(name) = site.source.annotation(annotation) else {
            return self;
        };
        let Some(class) = site.wasm_class_bindings.get(&name) else {
            return self;
        };
        let mut instance = match ScopedBinding::from_declaration(
            binding,
            site.source,
            BindingProvenance::Class(class.clone()),
        ) {
            Ok(instance) => instance,
            Err(
                ScopeAdmissionFailure::MissingDeclaration
                | ScopeAdmissionFailure::MissingFunctionBody
                | ScopeAdmissionFailure::NoEnclosingScope
                | ScopeAdmissionFailure::UnsupportedBinding,
            ) => return self,
        };
        if let "public_field_definition" = node.kind() {
            let Some(body) = node.parent() else {
                return self;
            };
            instance.name = JavaScriptName::from("this").qualify(&instance.name);
            instance.scope_start = body.start_byte();
            instance.scope_end = body.end_byte();
        }
        self.instances.push(instance);
        self
    }

    #[must_use]
    fn receiver(mut self, site: WasmInstanceFactories<'_>) -> Self {
        let Some(value) = site
            .node
            .child_by_field_name("value")
            .or_else(|| site.node.child_by_field_name("right"))
        else {
            return self;
        };
        let value = value.runtime_expression();
        let Some(receiver) = value
            .child_by_field_name("object")
            .filter(|node| node.kind() == "identifier")
        else {
            return self;
        };
        match site.source.member_name(value) {
            ReferenceName::Static(method) if site.inventory.callable_names.contains(&method) => {}
            ReferenceName::Static(_)
            | ReferenceName::Dynamic
            | ReferenceName::Incomplete
            | ReferenceName::Unsupported => return self,
        }
        if let ReferenceName::Static(name) = site.source.name(receiver) {
            self.receivers.insert(name);
        }
        self
    }
}

struct FactoryFunction<'scan> {
    site: WasmInstanceFactories<'scan>,
    shape: FunctionShape,
}

struct FactoryCalls<'scan> {
    receivers: &'scan HashSet<JavaScriptName>,
    names: HashSet<JavaScriptName>,
}

impl FactoryCalls<'_> {
    fn assigned_call(&self, site: WasmInstanceFactories<'_>) -> ReferenceName {
        let node = site.node;
        let Some(binding) = node
            .child_by_field_name("name")
            .or_else(|| node.child_by_field_name("left"))
        else {
            return ReferenceName::Incomplete;
        };
        match site.source.name(binding) {
            ReferenceName::Static(name) if self.receivers.contains(&name) => {}
            ReferenceName::Static(_) | ReferenceName::Unsupported => {
                return ReferenceName::Unsupported;
            }
            ReferenceName::Dynamic => return ReferenceName::Dynamic,
            ReferenceName::Incomplete => return ReferenceName::Incomplete,
        }
        match node
            .child_by_field_name("value")
            .or_else(|| node.child_by_field_name("right"))
        {
            Some(value) => site.called_identifier(value),
            None => ReferenceName::Incomplete,
        }
    }

    #[must_use]
    fn visit(mut self, site: WasmInstanceFactories<'_>) -> Self {
        let node = site.node;
        let call = match node.kind() {
            "member_expression" | "subscript_expression" => {
                match node.child_by_field_name("object") {
                    Some(value) => site.called_identifier(value),
                    None => ReferenceName::Incomplete,
                }
            }
            "variable_declarator" | "assignment_expression" => self.assigned_call(site),
            _ => ReferenceName::Unsupported,
        };
        if let ReferenceName::Static(name) = call {
            self.names.insert(name);
        }
        let mut cursor = node.walk();
        for node in node.named_children(&mut cursor) {
            self = self.visit(WasmInstanceFactories { node, ..site });
        }
        self
    }
}

impl WasmInstanceFactories<'_> {
    fn called_identifier(self, value: Node<'_>) -> ReferenceName {
        let value = value.runtime_expression();
        match value.kind() {
            "await_expression" => {
                let mut cursor = value.walk();
                let Some(child) = value
                    .named_children(&mut cursor)
                    .find(|child| !child.is_extra())
                else {
                    return ReferenceName::Incomplete;
                };
                self.called_identifier(child)
            }
            "call_expression" => match value.child_by_field_name("function") {
                Some(function) if matches!(function.kind(), "identifier" | "member_expression") => {
                    self.source.name(function)
                }
                Some(_) => ReferenceName::Unsupported,
                None => ReferenceName::Incomplete,
            },
            _ => ReferenceName::Unsupported,
        }
    }
}

struct ImportedFactories<'scan> {
    calls: &'scan HashSet<JavaScriptName>,
    bindings: HashMap<JavaScriptName, JavaScriptName>,
}

#[derive(Clone, Copy)]
struct FactoryImport<'scan> {
    site: WasmInstanceFactories<'scan>,
    module: &'scan ModuleSpecifier,
}

struct CalledExport<'scan> {
    import: FactoryImport<'scan>,
    exported: JavaScriptName,
    local: JavaScriptName,
}

impl ImportedFactories<'_> {
    #[must_use]
    fn visit(mut self, site: WasmInstanceFactories<'_>) -> Self {
        if let "import_statement" = site.node.kind() {
            return match site.source.import_statement(site.node) {
                ImportStatement::Static(import)
                    if ImportUse::from(site.node) == ImportUse::Runtime =>
                {
                    self.specifiers(FactoryImport {
                        site,
                        module: &import.into(),
                    })
                }
                ImportStatement::Static(_)
                | ImportStatement::RequireClause
                | ImportStatement::Incomplete => self,
            };
        }
        let mut cursor = site.node.walk();
        for node in site.node.named_children(&mut cursor) {
            self = self.visit(WasmInstanceFactories { node, ..site });
        }
        self
    }

    #[must_use]
    fn specifiers(mut self, import: FactoryImport<'_>) -> Self {
        let site = import.site;
        match site.node.kind() {
            "import_statement" => {
                if let ReferenceName::Static(local) = site.source.default_import(site.node) {
                    self = self.resolve(CalledExport {
                        import,
                        exported: "default".into(),
                        local,
                    });
                }
            }
            "namespace_import" => return self.namespace(import),
            "import_specifier" => return self.named(import),
            _ => {}
        }
        let mut cursor = site.node.walk();
        for node in site.node.named_children(&mut cursor) {
            self = self.specifiers(FactoryImport {
                site: WasmInstanceFactories { node, ..site },
                ..import
            });
        }
        self
    }

    #[must_use]
    fn namespace(mut self, import: FactoryImport<'_>) -> Self {
        let namespace = match import.site.source.namespace_import(import.site.node) {
            NamespaceImport::Bound(namespace) => namespace,
            NamespaceImport::Incomplete => return self,
        };
        for local in self.calls {
            if let ReferenceName::Static(exported) = local.member_of(&namespace) {
                self = self.resolve(CalledExport {
                    import,
                    exported,
                    local: local.clone(),
                });
            }
        }
        self
    }

    #[must_use]
    fn named(self, import: FactoryImport<'_>) -> Self {
        let WasmInstanceFactories { node, source, .. } = import.site;
        let Specifier::Named(specifier) = source.specifier(node) else {
            return self;
        };
        match specifier.usage {
            ImportUse::TypeOnly => self,
            ImportUse::Runtime => self.resolve(CalledExport {
                import,
                local: specifier.local().clone(),
                exported: specifier.imported,
            }),
        }
    }

    #[must_use]
    fn resolve(mut self, candidate: CalledExport<'_>) -> Self {
        let CalledExport {
            import,
            exported,
            local,
        } = candidate;
        let Some(_) = self.calls.get(&local) else {
            return self;
        };
        match (SymbolQuery {
            module: import.module,
            exported_name: &exported,
            source_path: import.site.source_path,
        })
        .factory_return_type(&import.site.inventory.type_names)
        {
            Ok(class) => {
                self.bindings.insert(local, class);
            }
            // ModuleInputs retains authored read and resolution errors. Its
            // finish step rejects the entire scan before publishing findings.
            Err(ExportResolutionFailure::Read(_) | ExportResolutionFailure::Module(_)) => {
                return self;
            }
            // A completed symbol search can also contain no matching factory.
            Err(
                ExportResolutionFailure::NoMatchingFactory
                | ExportResolutionFailure::NoMatchingExport
                | ExportResolutionFailure::RepeatedExport,
            ) => {}
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use crate::rust_wasm_names::RustWasmNames;
    use std::fs;

    #[test]
    fn explicit_factory_types_win_and_only_own_returns_infer_classes() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&rust)?;
        fs::create_dir_all(&web)?;
        fs::write(
            rust.join("lib.rs"),
            "#[wasm_bindgen] pub struct Vault;
             #[wasm_bindgen] impl Vault { pub fn open(&self) {} }
             #[wasm_bindgen] pub struct Socket;
             #[wasm_bindgen] impl Socket { pub fn connect(&self) {} }",
        )?;
        fs::write(
            web.join("consumer.ts"),
            r#"import { Vault, Socket } from "$app-wasm";
async function annotated(): Promise<V\u0061ult> { return new Socket(); }
const manager = await annotated();
const useAnnotation = manager.open;
const wrongClass = manager.connect;
const arrow = (): Other => new Vault();
const inferred = arrow().open;
function nested() { return () => new Vault(); }
const callback = nested().open;
const generator = () => function* () { return new Vault(); };
const inner = generator().open;
function object() { return { create() { return new Vault(); } }; }
const method = object().open;
function make() { function other() { return new Socket(); } if (skip) return unrelated; return new Vault(); }
const laterReturn = make().open;
function shadow(Vault) { return new Vault(); }
const parameter = shadow().open;
import * as api from "$app-wasm";
function qualified(api) { return new api.Vault(); }
const hidden = qualified().open;
const makeQualified = () => new api.Vault();
const visible = makeQualified().open;"#,
        )?;
        let findings = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            findings.iter().map(|v| v.line).collect::<Vec<_>>(),
            [4, 7, 15, 22]
        );
        Ok(())
    }

    #[test]
    fn only_runtime_imports_of_called_factories_supply_instances() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&rust)?;
        fs::create_dir_all(&web)?;
        fs::write(
            rust.join("lib.rs"),
            "#[wasm_bindgen] pub struct Vault;
             #[wasm_bindgen] impl Vault { pub fn open(&self) {} }",
        )?;
        fs::write(
            web.join("bridge.ts"),
            r#"import { Vault } from "$app-wasm";
export function create(): Vault { throw new Error(); }"#,
        )?;
        fs::write(
            web.join("consumer.ts"),
            r#"import * as /* local */ b\u0072idge from "./br\x69dge";
import type * as types from "./bridge";
import { create as build, type create as typeOnly } from "./bridge";
const direct = bridge.create().open;
const manager = build();
const named = manager.open;
const wrongNamespace = other.create().open;
const missing = bridge.missing().open;
const noRuntime = types.create().open;
const noValue = typeOnly().open;
function shadow(bridge: Other) { const hidden = bridge.create().open; }"#,
        )?;
        let findings = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(findings.iter().map(|v| v.line).collect::<Vec<_>>(), [4, 6]);
        Ok(())
    }

    struct FactoryCase<'test> {
        file: &'test str,
        header: &'test str,
    }

    #[test]
    fn local_and_imported_factories_infer_only_values_they_can_return() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&rust)?;
        fs::create_dir_all(&web)?;
        fs::write(
            rust.join("lib.rs"),
            "#[wasm_bindgen] pub struct Vault;
             #[wasm_bindgen] impl Vault { pub fn open(&self) {} }",
        )?;
        let definitions = r#"import { Vault } from "$app-wasm";
export function array() { return [new Vault()]; }
export function argument() { return run(new Vault()); }
export const object = () => ({ x: new Vault() });
export function early() { return (new Vault(), other); }
export function condition() { return new Vault() ? yes : no; }
export function compare() { return new Vault() === other; }
export function selected() { return flag ? run(new Vault()) : other; }
export function guarded() { return new Vault() && other; }
export function arithmetic() { return (cached += new Vault()); }
export function direct() { return new Vault(); }
export const wrapped = () => (new Vault() as Vault)!;
export function last() { return (other, new Vault()); }
export function choose() { return flag ? other : new Vault(); }
export function first() { return flag ? new Vault() : other; }
export function logical() { return flag && (value ?? new Vault()); }
export function assigned() { return (current = new Vault()); }
export function cachedOr() { return (cached ||= new Vault()); }
export function cachedAnd() { return (cached &&= new Vault()); }
export function cachedMissing() { return (cached ??= new Vault()); }"#;
        let imports = r#"import {
  array, argument, object, early, condition, compare, selected, guarded, arithmetic,
  direct, wrapped, last, choose, first, logical, assigned, cachedOr, cachedAnd, cachedMissing
} from "./bridge";"#;
        let calls = r#"const fromArray = array().open;
const fromArgument = argument().open;
const fromObject = object().open;
const fromEarly = early().open;
const fromCondition = condition().open;
const fromComparison = compare().open;
const fromCallInArm = selected().open;
const fromGuard = guarded().open;
const fromArithmetic = arithmetic().open;
const fromDirect = direct().open;
const fromWrapped = wrapped().open;
const fromLast = last().open;
const fromChoice = choose().open;
const fromFirst = first().open;
const fromLogical = logical().open;
const fromAssignment = assigned().open;
const fromCachedOr = cachedOr().open;
const fromCachedAnd = cachedAnd().open;
const fromCachedMissing = cachedMissing().open;"#;
        fs::write(web.join("bridge.ts"), definitions)?;
        let locals = definitions.replace("export ", "");
        let cases = [
            FactoryCase {
                file: "local.ts",
                header: &locals,
            },
            FactoryCase {
                file: "imported.ts",
                header: imports,
            },
        ];
        for FactoryCase { file, header } in &cases {
            fs::write(web.join(file), format!("{header}\n{calls}"))?;
        }
        let findings = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        for FactoryCase { file, header } in cases {
            let aliases = findings
                .iter()
                .filter(|finding| finding.path.ends_with(file))
                .map(|finding| finding.line)
                .collect::<Vec<_>>();
            let expected = (10..=19)
                .map(|line| line + header.lines().count())
                .collect::<Vec<_>>();
            assert_eq!(aliases, expected, "{file}");
        }
        Ok(())
    }
}
