use std::collections::{HashMap, HashSet};

use super::rust_wasm_attributes;
use syn::{Attribute, ImplItem, Item};

#[derive(Default)]
pub(super) struct WasmTypeInventory {
    pub(super) methods: HashMap<String, HashSet<String>>,
    pub(super) returns: HashMap<(String, String), String>,
    pub(super) free_returns: HashMap<String, String>,
}

impl WasmTypeInventory {
    fn has_wasm_bindgen(attributes: &[Attribute], aliases: &HashSet<String>) -> bool {
        attributes.iter().any(|attribute| {
            rust_wasm_attributes::RustWasmAttributes { attribute, aliases }
                .attribute_has_wasm_bindgen_with_aliases()
        })
    }
}

impl WasmTypeInventory {
    fn is_wasm_accessor(attributes: &[Attribute], aliases: &HashSet<String>) -> bool {
        attributes.iter().any(|attribute| {
            rust_wasm_attributes::RustWasmAttributes::attribute_is_wasm_accessor_with_aliases(
                attribute, aliases,
            )
        })
    }
}

impl WasmInventory {
    pub(super) fn collect(mut self, request: WasmInventoryCollection<'_>) -> Self {
        let WasmInventoryCollection {
            items,
            enclosing_wasm_impl,
            inherited_aliases,
        } = request;

        let mut aliases = inherited_aliases.clone();
        aliases.extend(
            rust_wasm_attributes::RustWasmAttributes::collect_wasm_bindgen_attribute_aliases(items),
        );
        for item in items {
            match item {
                Item::Fn(function) => {
                    if matches!(function.vis, syn::Visibility::Public(_))
                        && WasmTypeInventory::has_wasm_bindgen(&function.attrs, &aliases)
                        && !WasmTypeInventory::is_wasm_accessor(&function.attrs, &aliases)
                    {
                        let name = function.sig.ident.to_string();
                        self.callable_names.insert(name.clone());
                        if let WasmReturnType::Named(returned) =
                            WasmReturnType::from(&function.sig.output)
                        {
                            self.types.free_returns.insert(name, returned);
                        }
                    }
                }
                Item::Struct(item)
                    if WasmTypeInventory::has_wasm_bindgen(&item.attrs, &aliases) =>
                {
                    self.type_names.insert(item.ident.to_string());
                }
                Item::Enum(item) if WasmTypeInventory::has_wasm_bindgen(&item.attrs, &aliases) => {
                    self.type_names.insert(item.ident.to_string());
                }
                Item::Impl(implementation) => {
                    let wasm_impl = if matches!(enclosing_wasm_impl, WasmImplContext::Inside)
                        || WasmTypeInventory::has_wasm_bindgen(&implementation.attrs, &aliases)
                    {
                        WasmImplContext::Inside
                    } else {
                        WasmImplContext::Outside
                    };
                    let owner = ImplementationType::from(implementation.self_ty.as_ref());
                    for item in &implementation.items {
                        if let ImplItem::Fn(function) = item
                            && matches!(function.vis, syn::Visibility::Public(_))
                            && (matches!(wasm_impl, WasmImplContext::Inside)
                                || WasmTypeInventory::has_wasm_bindgen(&function.attrs, &aliases))
                            && !WasmTypeInventory::is_wasm_accessor(&function.attrs, &aliases)
                        {
                            let name = function.sig.ident.to_string();
                            self.callable_names.insert(name.clone());
                            if let ImplementationType::Named(owner) = &owner {
                                self.types
                                    .methods
                                    .entry(owner.clone())
                                    .or_default()
                                    .insert(name.clone());
                                if let WasmReturnType::Named(returned) =
                                    WasmReturnType::from(&function.sig.output)
                                {
                                    self.types.returns.insert((owner.clone(), name), returned);
                                }
                            }
                        }
                    }
                }
                Item::Mod(module) => {
                    if let Some((_, nested)) = &module.content {
                        self = self.collect(WasmInventoryCollection {
                            items: nested,
                            enclosing_wasm_impl,
                            inherited_aliases: &aliases,
                        });
                    }
                }
                _ => {}
            }
        }
        self
    }
}

impl From<&syn::ReturnType> for WasmReturnType {
    fn from(output: &syn::ReturnType) -> Self {
        match output {
            syn::ReturnType::Default => Self::Unit,
            syn::ReturnType::Type(_, ty) => Self::from(ty.as_ref()),
        }
    }
}

impl From<&syn::Type> for WasmReturnType {
    fn from(ty: &syn::Type) -> Self {
        let syn::Type::Path(path) = ty else {
            return Self::Unsupported;
        };
        let Some(segment) = path.path.segments.last() else {
            return Self::Unsupported;
        };
        let name = segment.ident.to_string();
        let arguments = match &segment.arguments {
            syn::PathArguments::AngleBracketed(arguments)
                if matches!(name.as_str(), "Result" | "Option" | "Promise") =>
            {
                arguments
            }
            _ => return Self::Named(name),
        };
        for argument in &arguments.args {
            let syn::GenericArgument::Type(ty) = argument else {
                continue;
            };
            if let resolved @ Self::Named(_) = Self::from(ty) {
                return resolved;
            }
        }
        Self::Unsupported
    }
}

impl From<&syn::Type> for ImplementationType {
    fn from(ty: &syn::Type) -> Self {
        let syn::Type::Path(path) = ty else {
            return Self::Unsupported;
        };
        match path.path.segments.last() {
            Some(segment) => Self::Named(segment.ident.to_string()),
            None => Self::Unsupported,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{WasmImplContext, WasmInventory, WasmInventoryCollection};

    #[test]
    fn nested_return_types_link_to_the_first_named_payload() -> Result<(), syn::Error> {
        let syntax = syn::parse_file(
            r"
#[wasm_bindgen]
pub fn connect() -> Result<Option<api::Vault>, Failure> { todo!() }

#[wasm_bindgen]
impl api::Vault {
    pub fn page(&self) -> Promise<Result<Page, Failure>> { todo!() }
    pub fn empty(&self) {}
    pub fn unnamed(&self) -> Option<&str> { todo!() }
}
",
        )?;
        let inventory = WasmInventory::default().collect(WasmInventoryCollection {
            items: &syntax.items,
            enclosing_wasm_impl: WasmImplContext::Outside,
            inherited_aliases: &HashSet::new(),
        });
        assert_eq!(
            inventory
                .types
                .free_returns
                .get("connect")
                .map(String::as_str),
            Some("Vault")
        );
        assert_eq!(inventory.types.returns.len(), 1);
        assert_eq!(
            inventory
                .types
                .returns
                .get(&("Vault".into(), "page".into()))
                .map(String::as_str),
            Some("Page")
        );
        Ok(())
    }

    #[test]
    fn inventories_callables_but_excludes_accessors() -> Result<(), syn::Error> {
        let syntax = syn::parse_file(
            r"
#[wasm_bindgen]
pub fn connect() {}

#[wasm_bindgen]
impl VaultManager {
    pub fn generate_secret_id(&self) {}
    #[wasm_bindgen(getter)]
    pub fn storage_mode(&self) {}
    fn private_helper(&self) {}
}
",
        )?;
        let inventory = WasmInventory::default().collect(WasmInventoryCollection {
            items: &syntax.items,
            enclosing_wasm_impl: WasmImplContext::Outside,
            inherited_aliases: &HashSet::new(),
        });
        assert_eq!(
            inventory.callable_names,
            HashSet::from(["connect".to_owned(), "generate_secret_id".to_owned()])
        );
        assert_eq!(
            inventory.types.methods.get("VaultManager"),
            Some(&HashSet::from(["generate_secret_id".to_owned()]))
        );
        Ok(())
    }

    #[test]
    fn inventories_callables_exported_through_aliased_attributes() -> Result<(), syn::Error> {
        let syntax = syn::parse_file(
            r"
use wasm_bindgen::prelude::wasm_bindgen as export_wasm;

#[export_wasm]
pub fn generate_secret_id() {}
",
        )?;
        let inventory = WasmInventory::default().collect(WasmInventoryCollection {
            items: &syntax.items,
            enclosing_wasm_impl: WasmImplContext::Outside,
            inherited_aliases: &HashSet::new(),
        });
        assert_eq!(
            inventory.callable_names,
            HashSet::from(["generate_secret_id".to_owned()])
        );
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WasmImplContext {
    Outside,
    Inside,
}

#[derive(Clone, Copy)]
pub(crate) struct WasmInventoryCollection<'a> {
    pub(crate) items: &'a [Item],
    pub(crate) enclosing_wasm_impl: WasmImplContext,
    pub(crate) inherited_aliases: &'a HashSet<String>,
}

#[derive(Default)]
pub(crate) struct WasmInventory {
    pub(crate) callable_names: HashSet<String>,
    pub(crate) type_names: HashSet<String>,
    pub(crate) types: WasmTypeInventory,
}

enum WasmReturnType {
    Unit,
    Named(String),
    Unsupported,
}
enum ImplementationType {
    Named(String),
    Unsupported,
}
