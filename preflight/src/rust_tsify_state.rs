use crate::ScanError;
pub struct RustBoundaryState<'scan> {
    pub root: &'scan Path,
}
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, Expr, FnArg, LitStr, ReturnType, Signature, Token, Type, Visibility};

use crate::Violation;

/// Finds Rust-owned WASM contracts that generate implicit JavaScript absence.
///
/// `undefined`, `null`, and `void` are not domain states. A Rust boundary DTO
/// must expose a named enum when a field or function parameter distinguishes
/// states such as configured/not-applicable. `Option<T>` remains idiomatic
/// inside Rust, but a `Tsify` field or `wasm_bindgen` function signature would
/// compile that unnamed absence into the generated TypeScript contract.
///
/// # Errors
///
/// Returns an error when the Rust source tree cannot be read or parsed.
impl RustBoundaryState<'_> {
    /// # Errors
    ///
    /// Returns an error when the Rust source tree cannot be read or parsed.
    pub fn rust_tsify_implicit_absence_overrides(self) -> io::Result<Vec<Violation>> {
        let Self { root } = self;
        let source_root = root.join("nook-app");
        let mut files = Vec::new();
        RustBoundaryState::collect_rust_files(&source_root, &mut files)?;

        let mut violations = Vec::new();
        for path in files {
            let source = fs::read_to_string(&path)?;
            let syntax = syn::parse_file(&source).map_err(ScanError::BoundarySyntax)?;
            let relative_path = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            BoundaryInspection {
                path: &relative_path,
                violations: &mut violations,
            }
            .collect_item_violations(&syntax.items)
            .map_err(ScanError::BoundarySyntax)?;
        }

        violations
            .sort_by(|left, right| left.path.cmp(&right.path).then(left.line.cmp(&right.line)));
        violations.dedup();
        Ok(violations)
    }
}

impl RustBoundaryState<'_> {
    fn collect_rust_files(directory: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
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
                    RustBoundaryState::collect_rust_files(&path, files)?;
                }
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
        Ok(())
    }
}

struct BoundaryInspection<'scan> {
    path: &'scan Path,
    violations: &'scan mut Vec<Violation>,
}

impl BoundaryInspection<'_> {
    fn collect_item_violations(&mut self, items: &[syn::Item]) -> syn::Result<()> {
        for item in items {
            self.inspect_item(item)?;
        }
        Ok(())
    }

    fn inspect_item(&mut self, item: &syn::Item) -> syn::Result<()> {
        match item {
            syn::Item::Const(item) => self.collect_attribute_violations(&item.attrs)?,
            syn::Item::Enum(item) => self.inspect_enum(item)?,
            syn::Item::Fn(item) => {
                self.collect_attribute_violations(&item.attrs)?;
                if RustBoundaryState::has_wasm_bindgen(&item.attrs) {
                    self.inspect_signature(&item.sig);
                }
            }
            syn::Item::Impl(item) => self.inspect_impl(item)?,
            syn::Item::Mod(item) => {
                self.collect_attribute_violations(&item.attrs)?;
                if let Some((_, nested)) = &item.content {
                    self.collect_item_violations(nested)?;
                }
            }
            syn::Item::Static(item) => self.collect_attribute_violations(&item.attrs)?,
            syn::Item::Struct(item) => {
                self.collect_attribute_violations(&item.attrs)?;
                let exported = Self::derives_tsify(&item.attrs)?;
                self.inspect_field_attributes(&item.fields)?;
                if exported {
                    self.inspect_exported_fields(&item.fields);
                }
            }
            syn::Item::Trait(item) => self.inspect_trait(item)?,
            syn::Item::Type(item) => self.collect_attribute_violations(&item.attrs)?,
            _ => {}
        }
        Ok(())
    }

    fn inspect_enum(&mut self, item: &syn::ItemEnum) -> syn::Result<()> {
        self.collect_attribute_violations(&item.attrs)?;
        let exported = Self::derives_tsify(&item.attrs)?;
        for variant in &item.variants {
            self.collect_attribute_violations(&variant.attrs)?;
            self.inspect_field_attributes(&variant.fields)?;
            if exported {
                self.inspect_exported_fields(&variant.fields);
            }
        }
        Ok(())
    }

    fn inspect_field_attributes(&mut self, fields: &syn::Fields) -> syn::Result<()> {
        for field in fields {
            self.collect_attribute_violations(&field.attrs)?;
        }
        Ok(())
    }

    fn inspect_exported_fields(&mut self, fields: &syn::Fields) {
        for field in fields {
            self.inspect_exported_type(&field.ty);
        }
    }

    fn inspect_impl(&mut self, item: &syn::ItemImpl) -> syn::Result<()> {
        self.collect_attribute_violations(&item.attrs)?;
        let exported = RustBoundaryState::has_wasm_bindgen(&item.attrs);
        for member in &item.items {
            let syn::ImplItem::Fn(function) = member else {
                continue;
            };
            self.collect_attribute_violations(&function.attrs)?;
            if (exported || RustBoundaryState::has_wasm_bindgen(&function.attrs))
                && matches!(function.vis, Visibility::Public(_))
            {
                self.inspect_signature(&function.sig);
            }
        }
        Ok(())
    }

    fn inspect_trait(&mut self, item: &syn::ItemTrait) -> syn::Result<()> {
        self.collect_attribute_violations(&item.attrs)?;
        for member in &item.items {
            if let syn::TraitItem::Fn(function) = member {
                self.collect_attribute_violations(&function.attrs)?;
            }
        }
        Ok(())
    }

    fn inspect_signature(&mut self, signature: &Signature) {
        for input in &signature.inputs {
            if let FnArg::Typed(argument) = input {
                self.inspect_exported_type(&argument.ty);
            }
        }
        if let ReturnType::Type(_, output) = &signature.output {
            self.inspect_exported_type(output);
        }
    }

    fn inspect_exported_type(&mut self, value: &Type) {
        if RustBoundaryState::type_contains_option(value) {
            self.violations.push(Violation {
                path: self.path.to_path_buf(),
                line: value.span().start().line,
            });
        }
    }

    fn derives_tsify(attributes: &[Attribute]) -> syn::Result<bool> {
        let mut derives_tsify = false;
        for attribute in attributes
            .iter()
            .filter(|attribute| attribute.path().is_ident("derive"))
        {
            attribute.parse_nested_meta(|meta| {
                if meta
                    .path
                    .segments
                    .last()
                    .is_some_and(|segment| segment.ident == "Tsify")
                {
                    derives_tsify = true;
                }
                Ok(())
            })?;
        }
        Ok(derives_tsify)
    }
}

impl RustBoundaryState<'_> {
    fn has_wasm_bindgen(attributes: &[Attribute]) -> bool {
        attributes
            .iter()
            .any(|attribute| attribute.path().is_ident("wasm_bindgen"))
    }
}

impl RustBoundaryState<'_> {
    fn type_contains_option(value: &Type) -> bool {
        struct OptionVisitor {
            found: bool,
        }

        impl<'ast> Visit<'ast> for OptionVisitor {
            fn visit_type_path(&mut self, path: &'ast syn::TypePath) {
                if path
                    .path
                    .segments
                    .iter()
                    .any(|segment| segment.ident == "Option")
                {
                    self.found = true;
                    return;
                }
                visit::visit_type_path(self, path);
            }
        }

        let mut visitor = OptionVisitor { found: false };
        visitor.visit_type(value);
        visitor.found
    }
}

impl BoundaryInspection<'_> {
    fn collect_attribute_violations(&mut self, attributes: &[Attribute]) -> syn::Result<()> {
        for attribute in attributes {
            if let TsifyOverride::Explicit(value) = TsifyOverride::try_from(attribute)?
                && RustBoundaryState::contains_absence_sentinel(&value)
            {
                self.violations.push(Violation {
                    path: self.path.to_path_buf(),
                    line: attribute.span().start().line,
                });
            }
        }
        Ok(())
    }
}

impl TryFrom<&Attribute> for TsifyOverride {
    type Error = syn::Error;

    fn try_from(attribute: &Attribute) -> Result<Self, Self::Error> {
        let mut type_override = match attribute.path().get_ident() {
            Some(name) if name == "tsify" => Self::NotDeclared,
            _ => return Ok(Self::NotDeclared),
        };
        attribute.parse_nested_meta(|meta| {
            match &meta.path {
                path if path.is_ident("type") => {
                    type_override = Self::Explicit(meta.value()?.parse::<LitStr>()?.value());
                }
                _ if meta.input.peek(Token![=]) => {
                    let _ = meta.value()?.parse::<Expr>()?;
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(type_override)
    }
}

impl RustBoundaryState<'_> {
    fn contains_absence_sentinel(value: &str) -> bool {
        value
            .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
            .any(|token| matches!(token, "undefined" | "null" | "void"))
    }
}

enum TsifyOverride {
    NotDeclared,
    Explicit(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn malformed_override_returns_the_parser_error_instead_of_partial_findings()
    -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let source_root = root.join("nook-app");
        fs::create_dir(&source_root)?;
        let file = source_root.join("boundary.rs");
        let supported = r#"
#[tsify(rename = "Entry", hashmap_as_object)]
struct Boundary {
    #[tsify(optional)]
    marker: String,
    #[tsify(optional, type = "string | null")]
    value: String,
}"#;
        fs::write(&file, supported)?;
        let violations = (RustBoundaryState { root }).rust_tsify_implicit_absence_overrides()?;
        assert_eq!(violations.len(), 1);
        for attribute in ["tsify(type = 123)", "derive(Tsify, =)"] {
            fs::write(&file, format!("{supported}\n#[{attribute}] struct Broken;"))?;
            let Err(error) = (RustBoundaryState { root }).rust_tsify_implicit_absence_overrides()
            else {
                anyhow::bail!("malformed type metadata must fail the scan");
            };
            assert_eq!(error.kind(), io::ErrorKind::Other);
            assert!(error.source().is_some_and(<dyn Error>::is::<syn::Error>));
        }
        Ok(())
    }

    #[test]
    fn reports_implicit_boundary_absence_but_allows_named_types() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let source_root = root.join("nook-app/nook-platform/nook-core/src");
        fs::create_dir_all(&source_root)?;
        fs::write(
            source_root.join("boundary.rs"),
            r#"
pub struct Boundary {
#[tsify(type = "OAuthFilePreset | undefined")]
pub oauth_preset: Option<String>,
#[tsify(type = "string | null")]
pub account_email: Option<String>,
#[tsify(type = "StorageProviderType")]
pub provider_type: String,
}

#[derive(Tsify)]
pub struct ExportedState {
pub lifecycle: Option<String>,
}

#[wasm_bindgen]
pub fn optional_input(value: Option<String>) -> Result<Option<String>, String> {
Ok(value)
}

#[wasm_bindgen]
impl Boundary {
pub fn optional_method(&self, value: Option<String>) -> Option<String> {
value
}
pub fn named_method(&self, value: LifecycleState) -> LifecycleState {
value
}
}
"#,
        )?;

        let violations = (RustBoundaryState { root }).rust_tsify_implicit_absence_overrides()?;
        assert_eq!(
            violations,
            vec![
                Violation {
                    path: PathBuf::from("nook-app/nook-platform/nook-core/src/boundary.rs"),
                    line: 3,
                },
                Violation {
                    path: PathBuf::from("nook-app/nook-platform/nook-core/src/boundary.rs"),
                    line: 5,
                },
                Violation {
                    path: PathBuf::from("nook-app/nook-platform/nook-core/src/boundary.rs"),
                    line: 13,
                },
                Violation {
                    path: PathBuf::from("nook-app/nook-platform/nook-core/src/boundary.rs"),
                    line: 17,
                },
                Violation {
                    path: PathBuf::from("nook-app/nook-platform/nook-core/src/boundary.rs"),
                    line: 23,
                },
            ]
        );
        directory.close()?;
        Ok(())
    }
}
