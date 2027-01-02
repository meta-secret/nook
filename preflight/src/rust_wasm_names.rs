use crate::ScanError;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use crate::Violation;
use crate::rust_wasm_attributes::{CallableAttributeScan, RustWasmAttributes};
use crate::wasm_inventory::{WasmImplContext, WasmInventory, WasmInventoryCollection};
use crate::wasm_module_sources::inputs::ModuleSource;
use crate::wasm_module_sources::projects::{WebProject, WebWorkspace};
use crate::wasm_web_sources::{NEXT_WASM_PACKAGE, WebSourceInventory};

pub struct RustWasmNames<'scan> {
    pub root: &'scan Path,
}

/// Only the Rust indexing pass can construct this evidence. Consumers
/// borrow it from that scan, including its original workspace.
pub(super) struct IndexedExports {
    workspace: WebWorkspace,
    pub(super) inventory: WasmInventory,
    violations: Vec<Violation>,
}

impl RustWasmNames<'_> {
    /// Finds renamed WASM functions and methods in Rust and their web consumers.
    /// Property accessors may still use `js_name`.
    ///
    /// # Errors
    ///
    /// Returns an error for unreadable authored sources, invalid Rust syntax
    /// or a missing web syntax tree. Web checks use the grammar's recovery
    /// nodes for incomplete snippets, including Svelte template expressions.
    pub fn rust_wasm_callable_name_overrides(self) -> io::Result<Vec<Violation>> {
        self.index_exports()?.check_consumers()
    }

    fn index_exports(self) -> io::Result<IndexedExports> {
        let workspace = WebWorkspace::at(self.root)?;
        let root = &workspace.root;
        let mut files = Vec::new();
        RustWasmAttributes::collect_rust_files(&root.join("nook-app"), &mut files)?;

        let mut violations = Vec::new();
        let mut inventory = WasmInventory::default();
        for path in files {
            let source = fs::read_to_string(&path)?;
            let syntax = syn::parse_file(&source).map_err(ScanError::BoundarySyntax)?;
            let relative_path = path.strip_prefix(root).unwrap_or(&path);
            let attribute_aliases =
                RustWasmAttributes::collect_wasm_bindgen_attribute_aliases(&syntax.items);
            CallableAttributeScan {
                path: relative_path,
                aliases: &attribute_aliases,
                violations: &mut violations,
            }
            .collect(&syntax.items)
            .map_err(ScanError::BoundarySyntax)?;
            match relative_path {
                path if path.starts_with("nook-app/nook-platform/nook-wasm/src")
                    || path.starts_with("nook-app/nook-platform/nook-companion-wasm/src") =>
                {
                    inventory = inventory
                        .collect(WasmInventoryCollection {
                            items: &syntax.items,
                            enclosing_wasm_impl: WasmImplContext::Outside,
                            inherited_aliases: &HashSet::new(),
                        })
                        .map_err(ScanError::BoundarySyntax)?;
                }
                _ => {}
            }
        }
        Ok(IndexedExports {
            workspace,
            inventory,
            violations,
        })
    }
}

impl IndexedExports {
    fn check_consumers(mut self) -> io::Result<Vec<Violation>> {
        let mut web_files = Vec::new();
        WebSourceInventory {
            directory: &self.workspace.web,
            next_wasm_package: &self.workspace.root.join(NEXT_WASM_PACKAGE),
            files: &mut web_files,
        }
        .collect_web_source_files()?;
        for project in self.workspace.collect(web_files)? {
            let findings = self.inspect_project(project)?;
            self.violations.extend(findings);
        }
        self.violations
            .sort_by(|left, right| left.path.cmp(&right.path).then(left.line.cmp(&right.line)));
        self.violations.dedup();
        Ok(self.violations)
    }

    fn inspect_project(&self, project: WebProject) -> io::Result<Vec<Violation>> {
        let mut findings = Vec::new();
        for path in project.files {
            let inspected = project.inputs.source(&path).inspect(self)?;
            findings.extend(inspected.locations(&self.workspace.root));
        }
        project
            .inputs
            .finish()
            .map_err(|cause| io::Error::new(io::ErrorKind::from(&*cause), cause))?;
        Ok(findings)
    }
}

struct InspectedConsumer<'a> {
    path: &'a Path,
    lines: Vec<usize>,
}

impl<'a> ModuleSource<'a> {
    fn inspect(self, exports: &IndexedExports) -> io::Result<InspectedConsumer<'a>> {
        let lines = self.check_script(exports)?;
        Ok(InspectedConsumer {
            path: self.path,
            lines,
        })
    }
}

impl InspectedConsumer<'_> {
    fn locations(self, root: &Path) -> impl Iterator<Item = Violation> + use<> {
        let path = self
            .path
            .strip_prefix(root)
            .unwrap_or(self.path)
            .to_path_buf();
        self.lines.into_iter().map(move |line| Violation {
            path: path.clone(),
            line,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::RustWasmNames;
    use crate::javascript_literals::JavaScriptLiteralFailure;
    use oxc_resolver::ResolveError;
    use std::error::Error;
    use std::{fs, io};

    #[test]
    fn deferred_aliases_require_a_visible_identifier_call() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&web)?;
        fs::create_dir_all(&rust)?;
        fs::write(rust.join("lib.rs"), "#[wasm_bindgen] pub fn connect() {}")?;
        fs::write(
            web.join("consumer.ts"),
            r#"let api = socket;
async function l\u006fad() { api = await import("$app-wasm"); }
"load"(); object.load(); other(); const shadowed = load => load();
function shadow(l\u006fad: Call) { load(); }
class C { static { var load = other; load(); } }
const before = api.connect;
load();
const after = api.connect;
load();
"#,
        )?;
        let violations = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(violations.iter().map(|v| v.line).collect::<Vec<_>>(), [8]);
        Ok(())
    }

    #[test]
    fn a_deferred_call_must_resolve_in_the_functions_declaring_scope() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&web)?;
        fs::create_dir_all(&rust)?;
        fs::write(rust.join("lib.rs"), "#[wasm_bindgen] pub fn connect() {}")?;
        fs::write(
            web.join("consumer.ts"),
            r#"async function outer() {
  let api = socket;
  async function load() { api = await import("$app-wasm"); }
  function shadow(load: Callback) { load(); }
  const before = api.connect;
  await load();
  const renamed = api.connect;
}
let another = socket;
{ async function load() { another = await import("$app-wasm"); } }
function load() {}
load();
const unrelated = another.connect;
const api = await (/* comment */ import("$app-wasm"));
const wrapped = api.connect;"#,
        )?;
        let violations = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations
                .iter()
                .map(|finding| finding.line)
                .collect::<Vec<_>>(),
            [7, 15]
        );
        Ok(())
    }

    #[test]
    fn named_expressions_are_invoked_through_their_outer_binding() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&web)?;
        fs::create_dir_all(&rust)?;
        fs::write(rust.join("lib.rs"), "#[wasm_bindgen] pub fn connect() {}")?;
        fs::write(
            web.join("consumer.ts"),
            r#"async function outer() {
  let api = socket;
  const keep = async function load() { api = await import("$app-wasm"); };
  function load() {}
  load();
  const unrelated = api.connect;
  await keep();
  const renamed = api.connect;
  let later = socket;
  register(async function load() { later = await import("$app-wasm"); });
  load();
  const privateName = later.connect;
  let assigned = socket;
  let refresh;
  refresh = (async function start() { assigned = await import("$app-wasm"); });
  await refresh();
  const after = assigned.connect;
}"#,
        )?;
        let violations = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations
                .iter()
                .map(|finding| finding.line)
                .collect::<Vec<_>>(),
            [8, 17]
        );
        Ok(())
    }

    #[test]
    fn callbacks_called_after_a_block_use_the_actual_target_declaration() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&web)?;
        fs::create_dir_all(&rust)?;
        fs::write(rust.join("lib.rs"), "#[wasm_bindgen] pub fn connect() {}")?;
        fs::write(
            web.join("consumer.ts"),
            r#"let first = socket;
{ var load = async function load() { first = await import("$app-wasm"); }; }
await load();
const hoisted = first.connect;
let second = socket;
let refresh;
{ refresh = async function start() { second = await import("$app-wasm"); }; }
{ let refresh = other; refresh(); }
const before = second.connect;
await refresh();
const assigned = second.connect;
let third = socket;
let hidden = other;
{ let hidden = async function load() { third = await import("$app-wasm"); }; }
await hidden();
const outside = third.connect;
async function enclosing() {
  let fourth = socket;
  { var prepare = async function start() { fourth = await import("$app-wasm"); }; await prepare(); }
  const inside = fourth.connect;
}
let fifth = socket;
for (var setup = async function start() { fifth = await import("$app-wasm"); }; false;) {}
await setup();
const afterLoop = fifth.connect;
let sixth = socket;
let run = other;
for (let run = async function start() { sixth = await import("$app-wasm"); }; false;) {}
await run();
const unrelated = sixth.connect;"#,
        )?;
        let violations = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations
                .iter()
                .map(|finding| finding.line)
                .collect::<Vec<_>>(),
            [4, 11, 20, 25]
        );
        Ok(())
    }

    #[test]
    fn only_complete_runtime_specifiers_bind_imported_factories() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&web)?;
        fs::create_dir_all(&rust)?;
        fs::write(
            rust.join("lib.rs"),
            "#[wasm_bindgen] pub struct Manager; #[wasm_bindgen] impl Manager { pub fn connect(&self) {} }",
        )?;
        fs::write(
            web.join("factory.ts"),
            r#"import { Manager } from "$app-wasm";
export function create(): Manager { throw new Error(); }
export function make(): Manager { throw new Error(); }"#,
        )?;
        fs::write(
            web.join("consumer.ts"),
            r#"import { create as build, type make as Typed, make /* alias */ as } from "./factory";
const ignored = make().connect;
const typeOnly = Typed().connect;
const renamed = build().connect;"#,
        )?;
        let violations = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations
                .iter()
                .map(|finding| finding.line)
                .collect::<Vec<_>>(),
            [4]
        );
        Ok(())
    }

    #[test]
    fn only_static_visible_module_arguments_are_admitted() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&web)?;
        fs::write(
            web.join("consumer.ts"),
            r#"function local(r\u0065quire: Loader) { require("private-module\uD800"); }
const nested = require => require("private-module\uD800");
function later() { require("private-module\uD800"); const require = helper; }
import(target, "private-options\uD800");
const unrelated = "private-value\uD800";"#,
        )?;
        fs::write(
            web.join("loop.ts"),
            r#"for (var require of loaders) {} require("private-module\uD800");"#,
        )?;
        assert!(
            (RustWasmNames { root })
                .rust_wasm_callable_name_overrides()?
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn only_runtime_bindings_can_shadow_the_commonjs_loader() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&web)?;
        fs::create_dir_all(&rust)?;
        fs::write(rust.join("lib.rs"), "#[wasm_bindgen] pub fn connect() {}")?;
        for (file, binding) in [
            ("ambient.ts", ""),
            ("bare.cjs", "var require;"),
            ("typed-wrapper.cts", "var require;"),
            ("bare.ts", "var require;"),
            (
                "block.cjs",
                r#"{ var r\u0065quire; } function inner() { var require; require("private-module\uD800"); }"#,
            ),
            ("initialized.cjs", "var require = local;"),
            ("typed-initialized.cts", "var require: Loader = local;"),
            (
                "class-static.ts",
                r#"class C { static { for (var require of loaders) { require("private-module\uD800"); } } }"#,
            ),
            ("default-use.ts", "const [load = require] = [];"),
            ("hoisted-var.ts", "{ var require = local; }"),
            ("hoisted-loop.ts", "for (var require of loaders) {}"),
            (
                "namespace-body.ts",
                "namespace Library { var require = local; }",
            ),
            ("local.ts", r#"const r\u0065quire = local;"#),
            ("function.ts", "function require() { return local; }"),
            ("exported.ts", "export const require = local;"),
            (
                "alias.ts",
                r#"import { custom as require } from "third-party";"#,
            ),
            ("namespace.ts", r#"import * as require from "third-party";"#),
            ("default.ts", r#"import require from "third-party";"#),
            (
                "renamed.ts",
                r#"import { require as custom } from "third-party";"#,
            ),
            ("type.ts", r#"import type { require } from "third-party";"#),
            (
                "type-specifier.ts",
                r#"import { type require } from "third-party";"#,
            ),
        ] {
            fs::write(
                web.join(file),
                format!(
                    "{binding}\nconst api = require(\"nook-wasm\");\nconst renamed = api.connect;"
                ),
            )?;
        }
        let violations = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations,
            [
                "ambient.ts",
                "bare.cjs",
                "block.cjs",
                "class-static.ts",
                "default-use.ts",
                "namespace-body.ts",
                "renamed.ts",
                "type-specifier.ts",
                "type.ts",
                "typed-wrapper.cts"
            ]
            .map(|file| {
                crate::Violation {
                    path: std::path::Path::new("nook-app/nook-web").join(file),
                    line: 3,
                }
            })
        );
        Ok(())
    }

    #[test]
    fn default_binding_targets_and_quoted_fields_keep_callable_ownership() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&web)?;
        fs::create_dir_all(&rust)?;
        fs::write(
            rust.join("lib.rs"),
            r"#[wasm_bindgen] pub fn connect() {}
            #[wasm_bindgen] pub struct NookVaultManager;
            #[wasm_bindgen] impl NookVaultManager { pub fn connect(&self) {} }",
        )?;
        fs::write(
            web.join("consumer.ts"),
            r#"import type { NookVaultManager } from "$app-wasm";
import * as wasm from "$app-wasm";
class Api { "manager": NookVaultManager; run() { const open = this.manager.connect; } }
const { connect: renamed = fallback } = require("nook-wasm");
const [alias = fallback] = [wasm.connect];
const { connect: connect = fallback } = require("nook-wasm");"#,
        )?;
        let violations = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations
                .iter()
                .map(|finding| finding.line)
                .collect::<Vec<_>>(),
            [3, 4, 5]
        );
        Ok(())
    }

    #[test]
    fn shared_svelte_snapshots_keep_per_project_resolution() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&rust)?;
        fs::write(rust.join("lib.rs"), "#[wasm_bindgen] pub fn connect() {}")?;
        for directory in ["nook-web-app", "nook-web-shared", "nook-vault-sentinel"] {
            let config = web.join(directory).join("config");
            fs::create_dir_all(&config)?;
            fs::write(config.join("tsconfig.paths.json"), "{}")?;
        }
        let index = (RustWasmNames { root }).index_exports()?;
        let directory = index.workspace.web.join("nook-web-shared/src/vault-app");
        fs::create_dir_all(&directory)?;
        let component = directory.join("Panel.svelte");
        fs::write(
            &component,
            r#"<script lang="ts">
import { connect as appOnly } from "nook-wasm";
</script>
<script module lang="ts">
import { connect as allVaults } from "$app-wasm";
</script>"#,
        )?;
        let projects = index.workspace.collect(vec![component.clone()])?;
        fs::remove_file(&component)?;
        let mut lines = Vec::new();
        for project in projects {
            lines.push(
                index
                    .inspect_project(project)?
                    .into_iter()
                    .map(|finding| finding.line)
                    .collect::<Vec<_>>(),
            );
        }
        assert_eq!(lines, [vec![2, 5], vec![5], vec![5]]);
        Ok(())
    }

    #[test]
    fn svelte_imports_only_forward_the_module_script() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&web)?;
        fs::create_dir_all(&rust)?;
        fs::write(
            rust.join("lib.rs"),
            "#[wasm_bindgen] pub fn connect() {}\n#[wasm_bindgen] pub fn hidden() {}",
        )?;
        fs::write(
            web.join("Bridge.svelte"),
            r#"<script context="module">export { connect } from "$app-wasm";</script>
<script data-label="module">export { hidden } from "$app-wasm";</script>"#,
        )?;
        fs::write(
            web.join("consumer.ts"),
            r#"import { connect as renamed } from "./Bridge.svelte";
import { hidden as internal } from "./Bridge.svelte";"#,
        )?;
        let violations = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations,
            [crate::Violation {
                path: "nook-app/nook-web/consumer.ts".into(),
                line: 1
            }]
        );
        Ok(())
    }

    #[test]
    fn javascript_escapes_cannot_hide_wasm_callable_renames() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&rust)?;
        fs::create_dir_all(&web)?;
        fs::write(
            rust.join("lib.rs"),
            "#[wasm_bindgen] pub fn generate_secret_id() {}",
        )?;
        fs::write(
            web.join("bridge.ts"),
            r#"export { generate_secret_id } from "$app\x2dwasm";"#,
        )?;
        fs::write(
            web.join("consumer.ts"),
            r#"import { generate_secret_id as direct } from "$app\x2dwasm";
import { generate_secret_id as forwarded } from "./bridge";
const wasm = await import("$app\u{2d}wasm");
const renamed = wasm["generate_\x73ecret_id"];
import legacy = require("nook\x2dwasm");
const legacyAlias = legacy.generate_secret_id;
import n\u006fok = require("nook\x2dwasm");
const escapedAlias = n\u006fok.generate_secret_id;
export {
  direct as
    published,
  forwarded as forw\u0061rded
};
export { direct as missing } from ;"#,
        )?;
        let violations = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(
            violations.iter().map(|v| v.line).collect::<Vec<_>>(),
            [1, 2, 4, 6, 8, 10]
        );
        Ok(())
    }

    #[test]
    fn import_equals_distinguishes_runtime_type_from_a_modifier() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&rust)?;
        fs::create_dir_all(&web)?;
        fs::write(
            rust.join("lib.rs"),
            "#[wasm_bindgen] pub fn generate_secret_id() {}",
        )?;
        let source = r#"import type = require("nook-wasm");
const renamed = type.generate_secret_id;
import type/* modifier */ OnlyTypes = require("nook-wasm");
const ignored = OnlyTypes.generate_secret_id;"#;
        fs::write(web.join("consumer.ts"), source)?;
        let violations = (RustWasmNames { root }).rust_wasm_callable_name_overrides()?;
        assert_eq!(violations.iter().map(|v| v.line).collect::<Vec<_>>(), [2]);
        Ok(())
    }

    impl RustWasmNames<'_> {
        fn assert_invalid_code_points(self, sources: &[&str]) -> anyhow::Result<()> {
            let root = self.root;
            let consumer = root.join("nook-app/nook-web/consumer.ts");
            let mut missed = Vec::new();
            for (index, source) in sources.iter().enumerate() {
                fs::write(&consumer, source)?;
                let error = match (Self { root }).rust_wasm_callable_name_overrides() {
                    Err(error) => error,
                    Ok(findings) => {
                        missed.push(format!(
                            "fixture {} published {} findings",
                            index + 1,
                            findings.len()
                        ));
                        continue;
                    }
                };
                assert_eq!(error.kind(), io::ErrorKind::InvalidData);
                assert!(matches!(
                    error
                        .source()
                        .and_then(<dyn Error>::downcast_ref::<JavaScriptLiteralFailure>),
                    Some(JavaScriptLiteralFailure::InvalidCodePoint)
                ));
                let diagnostic = format!("{error:?}");
                assert!(!diagnostic.contains("110000"));
                assert!(!diagnostic.contains("private"));
            }
            assert!(
                missed.is_empty(),
                "a failed binding must not publish findings\n{}",
                missed.join("\n")
            );
            Ok(())
        }
    }

    #[test]
    fn malformed_static_references_reach_the_public_scanner() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&web)?;
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&rust)?;
        fs::write(
            rust.join("lib.rs"),
            r"#[wasm_bindgen] pub fn generate_secret_id() {}
#[wasm_bindgen] pub fn first() {}
#[wasm_bindgen] pub fn second() {}",
        )?;
        fs::write(
            root.join("nook-app/bridge.ts"),
            r#"export * from "private-module\uD800"; export * from "$app-wasm";"#,
        )?;
        fs::write(
            root.join("nook-app/later.ts"),
            r#"export * from "$app-wasm"; await (import("private-module\uD800"));"#,
        )?;
        for (file, source) in [
            r#"const [load = require] = []; require("private-module\uD800");"#,
            r#"import { require /* alias */ as } from "external"; require("private-module\uD800");"#,
            r#"namespace Library { var require = local; } require("private-module\uD800");"#,
            r#"for (require of loaders) { require("private-module\uD800"); }"#,
            r#"class Api { "private-module\uD800": Manager; }"#,
            r#"import * as api from "../later";"#,
            r#"import { generate_secret_id as renamed } from "$app-wasm"; await (import("private-module\uD800"));"#,
            r#"import { first as renamed } from "$app-wasm";
import("private-module\uD800").then(({ second: alias }) => alias());"#,
            r#"import * as api from "private-module\uD800";"#,
            r#"export * from "private-module\uD800";"#,
            r#"import * as api from "../bridge";"#,
            r#"const api = await import("private-module\uD800");"#,
            r#"import * as api from "$app-wasm"; const renamed = api["private-module\uD800"];"#,
            r#"import * as api from "$app-wasm"; const exports = { "private-module\uD800": api.generate_secret_id };"#,
            r#"const { "private-module\uD800": alias } = await import("$app-wasm");"#,
        ]
        .into_iter()
        .map(|source| ("consumer.ts", source))
        .chain(["consumer.cjs", "typed.cts"].map(|file| (file, r#"var require; require("private-module\uD800");"#)))
        {
            let consumer = web.join(file);
            fs::write(&consumer, source)?;
            let Err(error) = (RustWasmNames { root }).rust_wasm_callable_name_overrides() else {
                anyhow::bail!("a failed static reference must not publish findings");
            };
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert!(matches!(
                error
                    .source()
                    .and_then(<dyn Error>::downcast_ref::<JavaScriptLiteralFailure>),
                Some(JavaScriptLiteralFailure::QuotedLiteral(_))
            ));
            assert!(
                error
                    .source()
                    .and_then(Error::source)
                    .is_some_and(<dyn Error>::is::<serde_json::Error>)
            );
            assert!(!format!("{error:?}").contains("private-module"));
            fs::remove_file(consumer)?;
        }
        let component = web.join("Consumer.svelte");
        fs::write(
            &component,
            r#"<script lang="ts">const wasm = await import("private-module\uD800");</script>"#,
        )?;
        let Err(error) = (RustWasmNames { root }).rust_wasm_callable_name_overrides() else {
            anyhow::bail!("an invalid Svelte reference must abort the scan");
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(matches!(
            error
                .get_ref()
                .and_then(|cause| cause.downcast_ref::<crate::ScanError>()),
            Some(crate::ScanError::StaticReference(
                JavaScriptLiteralFailure::QuotedLiteral(_)
            ))
        ));
        assert!(!format!("{error:?}").contains("private-module"));
        fs::remove_file(component)?;
        RustWasmNames { root }.assert_invalid_code_points(&[
            r#"import * as wasm from "$app-wasm"; const bad\u{110000} = wasm.generate_secret_id;"#,
            r#"import * as wasm from "$app-wasm"; function run(bad\u{110000} = wasm.generate_secret_id) {}"#,
            r#"import * as wasm from "$app-wasm"; function run(bad\u{110000}?: Callable = wasm.generate_secret_id) {}"#,
            r#"import * as wasm from "$app-wasm"; bad\u{110000} ||= wasm.generate_secret_id;"#,
            r#"import * as wasm from "$app-wasm"; (bad\u{110000}) = wasm.generate_secret_id;"#,
            r#"export const factory = function bad\u{110000}() {};"#,
            r#"export const factory = function* bad\u{110000}() {};"#,
            r#"const { generate_secret_id: bad\u{110000} } = await import("$app-wasm");"#,
            r#"function load() { } bad\u{110000}();"#,
            r#"import * as bad\u{110000} from "$app-wasm";"#,
            r#"register({ action: private\u{110000} });"#,
            r#"register({ private\u{110000} });"#,
            r#"function make(): Promise<private\u{110000}> { return new Vault(); }"#,
            r#"function make(): Vault { return new private\u{110000}(); }"#,
        ])
    }

    #[test]
    fn bad_local_package_is_fatal_but_external_resolution_misses_are_expected() -> anyhow::Result<()>
    {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(web.join("local"))?;
        let consumer = web.join("consumer.ts");
        fs::write(
            &consumer,
            r#"import * as socket from "third-party"; const other = import(name); const display = { value: "not-a-reference\uD800" }; export default "not-a-reference\uD800";"#,
        )?;
        assert!(
            (RustWasmNames { root })
                .rust_wasm_callable_name_overrides()?
                .is_empty()
        );
        fs::write(web.join("local/package.json"), r#"{"private-package":"#)?;
        fs::write(
            &consumer,
            "import * as api from './local'; import * as wasm from '$app-wasm';",
        )?;
        let Err(error) = (RustWasmNames { root }).rust_wasm_callable_name_overrides() else {
            anyhow::bail!("the malformed package must abort the scan");
        };
        assert!(error.source().is_some_and(<dyn Error>::is::<ResolveError>));
        assert!(!format!("{error:?}").contains("private-package"));
        Ok(())
    }

    #[test]
    fn invalid_wasm_metadata_retains_syn_errors_and_unrelated_macros_are_ignored()
    -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let rust = root.join("nook-app/nook-platform/nook-wasm/src");
        fs::create_dir_all(&rust)?;
        let module = rust.join("lib.rs");
        fs::write(
            &module,
            "#[other(key => expr)] #[wasm_bindgen] pub fn run() {}",
        )?;
        assert!(
            (RustWasmNames { root })
                .rust_wasm_callable_name_overrides()?
                .is_empty()
        );
        for attr in [
            "wasm_bindgen(js_name =)",
            "cfg_attr(test, wasm_bindgen(js_name =))",
        ] {
            fs::write(&module, format!("#[{attr}] pub fn run() {{}}"))?;
            let Err(error) = (RustWasmNames { root }).rust_wasm_callable_name_overrides() else {
                anyhow::bail!("malformed wasm metadata must fail");
            };
            assert!(error.source().is_some_and(<dyn Error>::is::<syn::Error>));
        }
        Ok(())
    }

    #[test]
    fn rejects_an_unreadable_resolved_bridge_outside_the_web_tree() -> io::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path();
        let web = root.join("nook-app/nook-web");
        fs::create_dir_all(&web)?;
        fs::write(
            web.join("consumer.ts"),
            "import * as bridge from '../bridge';",
        )?;
        fs::write(root.join("nook-app/bridge.ts"), [0xff])?;
        let result = RustWasmNames { root }.rust_wasm_callable_name_overrides();
        assert!(matches!(result, Err(error)
            if error.kind() == io::ErrorKind::InvalidData
                && error.to_string().contains("bridge.ts")
                && error.get_ref()
                    .and_then(Error::source)
                    .and_then(<dyn Error>::downcast_ref::<io::Error>)
                    .is_some_and(|source| source.kind() == io::ErrorKind::InvalidData)));
        Ok(())
    }
}
