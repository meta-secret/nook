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

pub(super) struct CallableAttributeScan<'scan> {
    pub(super) path: &'scan Path,
    pub(super) aliases: &'scan HashSet<String>,
    pub(super) violations: &'scan mut Vec<Violation>,
}

impl CallableAttributeScan<'_> {
    pub(super) fn collect(&mut self, items: &[Item]) -> syn::Result<()> {
        for item in items {
            match item {
                Item::Fn(function) => self.collect_callable_attributes(&function.attrs)?,
                Item::Impl(implementation) => self.collect_methods(&implementation.items)?,
                Item::Mod(syn::ItemMod {
                    content: Some((_, nested)),
                    ..
                }) => self.collect_module(nested)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn collect_module(&mut self, nested: &[Item]) -> syn::Result<()> {
        let mut aliases = self.aliases.clone();
        aliases.extend(RustWasmAttributes::collect_wasm_bindgen_attribute_aliases(
            nested,
        ));
        CallableAttributeScan {
            path: self.path,
            aliases: &aliases,
            violations: self.violations,
        }
        .collect(nested)
    }

    fn collect_methods(&mut self, members: &[ImplItem]) -> syn::Result<()> {
        for member in members {
            if let ImplItem::Fn(function) = member {
                self.collect_callable_attributes(&function.attrs)?;
            }
        }
        Ok(())
    }

    fn collect_callable_attributes(&mut self, attributes: &[Attribute]) -> syn::Result<()> {
        let callable_rename = RustWasmAttributes {
            aliases: self.aliases,
            rule: WasmAttributeRule::CallableRename,
        };
        for attribute in attributes {
            if callable_rename.matches_meta(&attribute.meta)? {
                self.violations.push(Violation {
                    path: self.path.to_path_buf(),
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
