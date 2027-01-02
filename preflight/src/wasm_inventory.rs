use crate::javascript_references::JavaScriptName;
use std::collections::{HashMap, HashSet};

use super::rust_wasm_attributes::{RustWasmAttributes, WasmAttributeRule};
use syn::{ImplItem, Item};

#[derive(Default)]
pub(super) struct WasmTypeInventory {
    pub(super) methods: HashMap<JavaScriptName, HashSet<JavaScriptName>>,
    pub(super) returns: HashMap<(JavaScriptName, JavaScriptName), JavaScriptName>,
    pub(super) free_returns: HashMap<JavaScriptName, JavaScriptName>,
}

impl WasmInventory {
    pub(super) fn collect(mut self, request: WasmInventoryCollection<'_>) -> syn::Result<Self> {
        let WasmInventoryCollection {
            items,
            enclosing_wasm_impl,
            inherited_aliases,
        } = request;

        let mut aliases = inherited_aliases.clone();
        aliases.extend(RustWasmAttributes::collect_wasm_bindgen_attribute_aliases(
            items,
        ));
        let binding = RustWasmAttributes {
            aliases: &aliases,
            rule: WasmAttributeRule::Binding,
        };
        let accessor = RustWasmAttributes {
            aliases: &aliases,
            rule: WasmAttributeRule::Accessor,
        };
        for item in items {
            match item {
                Item::Fn(function)
                    if matches!(function.vis, syn::Visibility::Public(_))
                        && binding.matches(&function.attrs)?
                        && !accessor.matches(&function.attrs)? =>
                {
                    self.record_function(&function.sig);
                }
                Item::Struct(item) if binding.matches(&item.attrs)? => {
                    self.type_names.insert(item.ident.to_string().into());
                }
                Item::Enum(item) if binding.matches(&item.attrs)? => {
                    self.type_names.insert(item.ident.to_string().into());
                }
                Item::Impl(implementation) => {
                    WasmMethodScan {
                        binding: &binding,
                        accessor: &accessor,
                        enclosing_wasm_impl,
                        inventory: &mut self,
                    }
                    .collect(implementation)?;
                }
                Item::Mod(syn::ItemMod {
                    content: Some((_, nested)),
                    ..
                }) => {
                    self = self.collect(WasmInventoryCollection {
                        items: nested,
                        enclosing_wasm_impl,
                        inherited_aliases: &aliases,
                    })?;
                }
                _ => {}
            }
        }
        Ok(self)
    }

    fn record_function(&mut self, signature: &syn::Signature) {
        let name = JavaScriptName::from(signature.ident.to_string());
        self.callable_names.insert(name.clone());
        if let WasmReturnType::Named(returned) = WasmReturnType::from(&signature.output) {
            self.types.free_returns.insert(name, returned);
        }
    }
}

struct WasmMethodScan<'a> {
    binding: &'a RustWasmAttributes<'a>,
    accessor: &'a RustWasmAttributes<'a>,
    enclosing_wasm_impl: WasmImplContext,
    inventory: &'a mut WasmInventory,
}

impl WasmMethodScan<'_> {
    fn collect(self, implementation: &syn::ItemImpl) -> syn::Result<()> {
        let wasm_impl = if matches!(self.enclosing_wasm_impl, WasmImplContext::Inside)
            || self.binding.matches(&implementation.attrs)?
        {
            WasmImplContext::Inside
        } else {
            WasmImplContext::Outside
        };
        let owner = ImplementationType::from(implementation.self_ty.as_ref());
        for member in &implementation.items {
            let ImplItem::Fn(function) = member else {
                continue;
            };
            if matches!(function.vis, syn::Visibility::Public(_))
                && (matches!(wasm_impl, WasmImplContext::Inside)
                    || self.binding.matches(&function.attrs)?)
                && !self.accessor.matches(&function.attrs)?
            {
                WasmMethod {
                    owner: &owner,
                    signature: &function.sig,
                }
                .record(self.inventory);
            }
        }
        Ok(())
    }
}

struct WasmMethod<'a> {
    owner: &'a ImplementationType,
    signature: &'a syn::Signature,
}

impl WasmMethod<'_> {
    fn record(self, inventory: &mut WasmInventory) {
        let name = JavaScriptName::from(self.signature.ident.to_string());
        inventory.callable_names.insert(name.clone());
        let ImplementationType::Named(owner) = self.owner else {
            return;
        };
        inventory
            .types
            .methods
            .entry(owner.clone())
            .or_default()
            .insert(name.clone());
        if let WasmReturnType::Named(returned) = WasmReturnType::from(&self.signature.output) {
            inventory
                .types
                .returns
                .insert((owner.clone(), name), returned);
        }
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
            _ => return Self::Named(name.into()),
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
            Some(segment) => Self::Named(segment.ident.to_string().into()),
            None => Self::Unsupported,
        }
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
    pub(crate) callable_names: HashSet<JavaScriptName>,
    pub(crate) type_names: HashSet<JavaScriptName>,
    pub(crate) types: WasmTypeInventory,
}

enum WasmReturnType {
    Unit,
    Named(JavaScriptName),
    Unsupported,
}
enum ImplementationType {
    Named(JavaScriptName),
    Unsupported,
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
        })?;
        assert_eq!(
            inventory.types.free_returns.get(&"connect".into()),
            Some(&"Vault".into())
        );
        assert_eq!(inventory.types.returns.len(), 1);
        assert_eq!(
            inventory
                .types
                .returns
                .get(&("Vault".into(), "page".into())),
            Some(&"Page".into())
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
        })?;
        assert_eq!(
            inventory.callable_names,
            HashSet::from(["connect".into(), "generate_secret_id".into()])
        );
        assert_eq!(
            inventory.types.methods.get(&"VaultManager".into()),
            Some(&HashSet::from(["generate_secret_id".into()]))
        );
        Ok(())
    }
}
