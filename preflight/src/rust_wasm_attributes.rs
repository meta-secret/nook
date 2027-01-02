pub(super) struct RustWasmAttributes<'scan> {
    pub(super) aliases: &'scan HashSet<String>,
    pub(super) rule: WasmAttributeRule,
}

pub(super) enum WasmAttributeRule {
    Binding,
    Accessor,
    CallableRename,
}
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use syn::spanned::Spanned;
use syn::{Attribute, ImplItem, Item, Meta, Token, UseTree, punctuated::Punctuated};

use crate::Violation;

impl RustWasmAttributes<'_> {
    pub(super) fn matches(&self, attributes: &[Attribute]) -> syn::Result<bool> {
        for attribute in attributes {
            if self.matches_meta(&attribute.meta)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn matches_meta(&self, meta: &Meta) -> syn::Result<bool> {
        let binding = meta.path().segments.last().is_some_and(|segment| {
            segment.ident == "wasm_bindgen" || self.aliases.contains(&segment.ident.to_string())
        });
        if binding {
            return self.matches_binding(meta);
        }
        if !meta.path().is_ident("cfg_attr") {
            return Ok(false);
        }
        let Meta::List(list) = meta else {
            return Ok(false);
        };
        let nested = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?;
        for attribute in &nested {
            if self.matches_meta(attribute)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn matches_binding(&self, meta: &Meta) -> syn::Result<bool> {
        let Meta::List(list) = meta else {
            return Ok(matches!(self.rule, WasmAttributeRule::Binding));
        };
        let options = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?;
        let accessor = options
            .iter()
            .any(|option| option.path().is_ident("getter") || option.path().is_ident("setter"));
        Ok(match self.rule {
            WasmAttributeRule::Binding => true,
            WasmAttributeRule::Accessor => accessor,
            WasmAttributeRule::CallableRename => {
                !accessor
                    && options
                        .iter()
                        .any(|option| option.path().is_ident("js_name"))
            }
        })
    }
}

impl RustWasmAttributes<'_> {
    pub(super) fn collect_rust_files(directory: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
        if !directory.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();
            if path.is_dir() {
                if !path
                    .file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| matches!(name, "target" | "node_modules"))
                {
                    RustWasmAttributes::collect_rust_files(&path, files)?;
                }
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
        Ok(())
    }
}

impl RustWasmAttributes<'_> {
    pub(super) fn collect_item_violations(
        items: &[Item],
        path: &Path,
        inherited_aliases: &HashSet<String>,
        violations: &mut Vec<Violation>,
    ) -> syn::Result<()> {
        let mut aliases = inherited_aliases.clone();
        aliases.extend(RustWasmAttributes::collect_wasm_bindgen_attribute_aliases(
            items,
        ));
        for item in items {
            match item {
                Item::Fn(function) => {
                    RustWasmAttributes::collect_callable_attributes(
                        &function.attrs,
                        path,
                        &aliases,
                        violations,
                    )?;
                }
                Item::Impl(implementation) => {
                    for item in &implementation.items {
                        if let ImplItem::Fn(function) = item {
                            RustWasmAttributes::collect_callable_attributes(
                                &function.attrs,
                                path,
                                &aliases,
                                violations,
                            )?;
                        }
                    }
                }
                Item::Mod(module) => {
                    if let Some((_, nested)) = &module.content {
                        RustWasmAttributes::collect_item_violations(
                            nested, path, &aliases, violations,
                        )?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl RustWasmAttributes<'_> {
    fn collect_callable_attributes(
        attributes: &[Attribute],
        path: &Path,
        wasm_bindgen_aliases: &HashSet<String>,
        violations: &mut Vec<Violation>,
    ) -> syn::Result<()> {
        let callable_rename = RustWasmAttributes {
            aliases: wasm_bindgen_aliases,
            rule: WasmAttributeRule::CallableRename,
        };
        for attribute in attributes {
            if callable_rename.matches_meta(&attribute.meta)? {
                violations.push(Violation {
                    path: path.to_path_buf(),
                    line: attribute.span().start().line,
                });
            }
        }
        Ok(())
    }
}

impl RustWasmAttributes<'_> {
    pub(super) fn collect_wasm_bindgen_attribute_aliases(items: &[Item]) -> HashSet<String> {
        let mut aliases = HashSet::new();
        for item in items {
            if let Item::Use(import) = item {
                RustWasmAttributes::collect_wasm_bindgen_use_alias(
                    &import.tree,
                    &mut Vec::new(),
                    &mut aliases,
                );
            }
        }
        aliases
    }
}

impl RustWasmAttributes<'_> {
    fn collect_wasm_bindgen_use_alias(
        tree: &UseTree,
        path: &mut Vec<String>,
        aliases: &mut HashSet<String>,
    ) {
        match tree {
            UseTree::Path(segment) => {
                path.push(segment.ident.to_string());
                RustWasmAttributes::collect_wasm_bindgen_use_alias(&segment.tree, path, aliases);
                path.pop();
            }
            UseTree::Rename(rename) => {
                path.push(rename.ident.to_string());
                if path.first().is_some_and(|root| root == "wasm_bindgen")
                    && path.last().is_some_and(|name| name == "wasm_bindgen")
                {
                    aliases.insert(rename.rename.to_string());
                }
                path.pop();
            }
            UseTree::Group(group) => {
                for nested in &group.items {
                    RustWasmAttributes::collect_wasm_bindgen_use_alias(nested, path, aliases);
                }
            }
            UseTree::Name(_) | UseTree::Glob(_) => {}
        }
    }
}
