pub struct RustMacroInventory<'scan> {
    pub root: &'scan Path,
}
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, ItemFn, Macro};

use crate::{ScanError, Violation};

const EXCLUDED_DIRECTORIES: &[&str] = &[
    ".git",
    ".svelte-kit",
    ".wrangler",
    "coverage",
    "dist",
    "node_modules",
    "target",
    "vendor",
];

/// Finds repository-defined declarative and procedural Rust macros.
///
/// External derives, attributes, and macro invocations are deliberately not
/// violations. This check rejects the macro definitions controlled by the
/// repository while allowing required compiler and ecosystem integration.
///
/// # Errors
///
/// Returns an error when authored Rust cannot be read or parsed.
impl RustMacroInventory<'_> {
    /// # Errors
    ///
    /// Returns an error when authored Rust cannot be read or parsed.
    pub fn authored_rust_macro_definitions(self) -> io::Result<Vec<Violation>> {
        let Self { root } = self;
        let mut files = Vec::new();
        RustMacroInventory::collect_rust_files(root, &mut files)?;

        let mut violations = Vec::new();
        for path in files {
            let source = fs::read_to_string(&path)?;
            let syntax = syn::parse_file(&source).map_err(|source| ScanError::RustFile {
                path: path.clone(),
                source,
            })?;
            let mut visitor = MacroDefinitionVisitor::default();
            visitor.visit_file(&syntax);
            violations.extend(visitor.lines.into_iter().map(|line| Violation {
                path: path.strip_prefix(root).unwrap_or(&path).to_path_buf(),
                line,
            }));
        }

        violations
            .sort_by(|left, right| left.path.cmp(&right.path).then(left.line.cmp(&right.line)));
        violations.dedup();
        Ok(violations)
    }
}

impl RustMacroInventory<'_> {
    fn collect_rust_files(directory: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            if file_type.is_dir() {
                if !path
                    .file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| EXCLUDED_DIRECTORIES.contains(&name))
                {
                    RustMacroInventory::collect_rust_files(&path, files)?;
                }
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct MacroDefinitionVisitor {
    lines: Vec<usize>,
}

impl MacroDefinitionVisitor {
    fn is_procedural_macro(attributes: &[Attribute]) -> bool {
        attributes.iter().any(|attribute| {
            attribute.path().is_ident("proc_macro")
                || attribute.path().is_ident("proc_macro_attribute")
                || attribute.path().is_ident("proc_macro_derive")
        })
    }
}

impl<'ast> Visit<'ast> for MacroDefinitionVisitor {
    fn visit_macro(&mut self, value: &'ast Macro) {
        if value.path.is_ident("macro_rules") {
            self.lines.push(value.path.span().start().line);
        }
        visit::visit_macro(self, value);
    }

    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        if Self::is_procedural_macro(&item.attrs) {
            self.lines.push(item.span().start().line);
        }
        visit::visit_item_fn(self, item);
    }
}

#[cfg(test)]
mod tests {
    use super::{MacroDefinitionVisitor, RustMacroInventory};
    use std::error::Error;
    use std::{fs, io};
    use syn::visit::Visit;

    #[test]
    fn malformed_rust_keeps_the_parser_error_and_file_context() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let path = root.join("broken.rs");
        fs::write(&path, "fn broken(")?;
        let result = RustMacroInventory { root }.authored_rust_macro_definitions();
        let Err(error) = result else {
            anyhow::bail!("malformed Rust must fail the macro scan");
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let Some(cause) = error
            .source()
            .and_then(<dyn Error>::downcast_ref::<syn::Error>)
        else {
            anyhow::bail!("the macro scan lost its syntax error");
        };
        assert_eq!(
            error.to_string(),
            format!("failed to parse {}: {cause}", path.display())
        );
        Ok(())
    }

    #[test]
    fn finds_declarative_and_procedural_macro_definitions() -> anyhow::Result<()> {
        let source = [
            "\nmacro_",
            "rules! repeated_items { () => {}; }\nfn local() {\n    macro_",
            "rules! local_items { () => {}; }\n}\n#[pro",
            "c_macro_attribute]\npub fn generated(_attribute: TokenStream, item: TokenStream) -> TokenStream { item }\n",
        ]
        .concat();
        let syntax = syn::parse_file(&source)?;
        let mut visitor = MacroDefinitionVisitor::default();
        visitor.visit_file(&syntax);
        assert_eq!(visitor.lines, vec![2, 4, 6]);
        Ok(())
    }

    #[test]
    fn allows_external_macro_invocations_and_attributes() -> anyhow::Result<()> {
        let syntax = syn::parse_file(
            r"
                #[derive(Debug, serde::Serialize)]
                struct Visible;
                external_items! { struct Generated; }
                fn verify() { assert!(true); }
            ",
        )?;
        let mut visitor = MacroDefinitionVisitor::default();
        visitor.visit_file(&syntax);
        assert!(visitor.lines.is_empty());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn ignores_vendored_dependency_macro_definitions() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let vendor = root.join("vendor/arrayref/src");
        fs::create_dir_all(&vendor)?;
        fs::write(
            vendor.join("lib.rs"),
            "macro_rules! third_party { () => {}; }",
        )?;

        let violations = (RustMacroInventory { root }).authored_rust_macro_definitions()?;

        directory.close()?;
        assert!(violations.is_empty());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_symlinks_outside_the_scan_root() -> anyhow::Result<()> {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let external_directory = tempfile::tempdir()?;
        let external = external_directory.path();
        let external_source = external.join("defined.rs");
        fs::write(&external_source, "macro_rules! external { () => {}; }")?;
        symlink(external, root.join("linked-directory"))?;
        symlink(&external_source, root.join("linked.rs"))?;

        let violations = (RustMacroInventory { root }).authored_rust_macro_definitions()?;

        directory.close()?;
        external_directory.close()?;
        assert!(violations.is_empty());
        Ok(())
    }
}
