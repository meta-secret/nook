use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;

use crate::Violation;
use crate::rust_wasm_attributes::RustWasmAttributes;
use crate::wasm_dynamic_aliases::{ScriptLanguage, WasmScript};
use crate::wasm_inventory::{WasmImplContext, WasmInventory, WasmInventoryCollection};
use crate::wasm_module_sources::inputs::ModuleSource;
use crate::wasm_module_sources::projects::WebWorkspace;
use crate::wasm_svelte_sources::WasmSvelteSources;
use crate::wasm_web_sources::{NEXT_WASM_PACKAGE, WebSourceInventory};

pub struct RustWasmNames<'scan> {
    pub root: &'scan Path,
}

/// Only a complete Rust scan can supply the names for a consumer check.
/// Attribute diagnostics and the inventory belong to the same checkout.
struct IndexedExports {
    workspace: WebWorkspace,
    inventory: WasmInventory,
    violations: Vec<Violation>,
}

impl RustWasmNames<'_> {
    /// Finds renamed WASM functions and methods in Rust and their web consumers.
    /// Property accessors may still use `js_name`.
    ///
    /// # Errors
    ///
    /// Returns an error when an authored source cannot be read or parsed.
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
            let syntax = syn::parse_file(&source).map_err(io::Error::other)?;
            let relative_path = path.strip_prefix(root).unwrap_or(&path);
            let attribute_aliases =
                RustWasmAttributes::collect_wasm_bindgen_attribute_aliases(&syntax.items);
            RustWasmAttributes::collect_item_violations(
                &syntax.items,
                relative_path,
                &attribute_aliases,
                &mut violations,
            );
            match relative_path {
                path if path.starts_with("nook-app/nook-platform/nook-wasm/src")
                    || path.starts_with("nook-app/nook-platform/nook-companion-wasm/src") =>
                {
                    inventory = inventory.collect(WasmInventoryCollection {
                        items: &syntax.items,
                        enclosing_wasm_impl: WasmImplContext::Outside,
                        inherited_aliases: &HashSet::new(),
                    });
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
    fn check_consumers(self) -> io::Result<Vec<Violation>> {
        let Self {
            workspace,
            inventory,
            mut violations,
        } = self;
        let mut web_files = Vec::new();
        WebSourceInventory {
            directory: &workspace.web,
            next_wasm_package: &workspace.root.join(NEXT_WASM_PACKAGE),
            files: &mut web_files,
        }
        .collect_web_source_files()?;
        for project in workspace.collect(web_files)? {
            for path in project.files {
                let inspected = project.inputs.source(&path).inspect(&inventory)?;
                violations.extend(inspected.locations(&workspace.root));
            }
        }
        violations
            .sort_by(|left, right| left.path.cmp(&right.path).then(left.line.cmp(&right.line)));
        violations.dedup();
        Ok(violations)
    }
}

struct InspectedConsumer<'a> {
    path: &'a Path,
    lines: Vec<usize>,
}

impl<'a> ModuleSource<'a> {
    fn inspect(self, inventory: &WasmInventory) -> io::Result<InspectedConsumer<'a>> {
        let source = &fs::read_to_string(self.path)?;
        let source_path = &self;
        let lines = match self.path.extension().and_then(OsStr::to_str) {
            Some("svelte") => WasmSvelteSources {
                source,
                source_path,
                inventory,
            }
            .svelte_wasm_import_alias_lines()?,
            Some("jsx" | "tsx") => WasmScript {
                source,
                source_path,
                inventory,
                language: ScriptLanguage::Tsx,
            }
            .check()?,
            Some(_) | None => WasmScript {
                source,
                source_path,
                inventory,
                language: ScriptLanguage::TypeScript,
            }
            .check()?,
        };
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
