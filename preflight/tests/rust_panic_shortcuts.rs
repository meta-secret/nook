use std::path::{Path, PathBuf};
use std::{env, fs, ops::Deref};

use anyhow::{Context, Result, bail};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Attribute, ItemFn, ItemMod, ItemUse, Macro, Meta, Token, UseTree, punctuated::Punctuated,
};

struct RepositoryFixture {
    path: PathBuf,
}
impl RepositoryFixture {
    fn repository_root() -> Self {
        Self {
            path: env::var_os("NOOK_REPO_ROOT").map_or_else(
                || {
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .parent()
                        .map_or_else(
                            || PathBuf::from(env!("CARGO_MANIFEST_DIR")),
                            Path::to_path_buf,
                        )
                },
                PathBuf::from,
            ),
        }
    }
}
impl Deref for RepositoryFixture {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.path
    }
}
impl AsRef<Path> for RepositoryFixture {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

fn collect_rust_files(directory: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(directory)
        .with_context(|| format!("read directory {}", directory.display()))?
    {
        let path = entry?.path();
        if path.is_dir() {
            if !matches!(
                path.file_name().and_then(|name| name.to_str()),
                Some(".git" | "target")
            ) {
                collect_rust_files(&path, files)?;
            }
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
            files.push(path);
        }
    }
    Ok(())
}

fn is_rust_test_source(path: &Path) -> bool {
    path.components()
        .any(|component| component.as_os_str() == "tests")
        || path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| {
                stem == "test" || stem.ends_with("_test") || stem.ends_with("_tests")
            })
}

#[test]
fn rust_test_sources_are_classified_without_exempting_production_modules() {
    assert!(is_rust_test_source(Path::new(
        "crate/src/manager/event_log_browser_tests.rs"
    )));
    assert!(is_rust_test_source(Path::new(
        "crate/tests/event_log_browser.rs"
    )));
    assert!(!is_rust_test_source(Path::new(
        "crate/src/manager/event_log_browser.rs"
    )));
}

#[test]
fn every_rust_workspace_denies_panic_shortcut_lints() -> Result<()> {
    let root = RepositoryFixture::repository_root();
    for relative in [
        "nook-app/nook-platform/Cargo.toml",
        "preflight/Cargo.toml",
        "nook-app/nook-platform/fuzz/Cargo.toml",
    ] {
        let manifest =
            fs::read_to_string(root.join(relative)).with_context(|| format!("read {relative}"))?;
        for lint in ["expect_used = \"deny\"", "unwrap_used = \"deny\""] {
            if !manifest.contains(lint) {
                bail!("{relative} must configure {lint}");
            }
        }
    }
    Ok(())
}

#[test]
fn every_rust_workspace_keeps_panic_shortcuts_denied_in_tests() -> Result<()> {
    let root = RepositoryFixture::repository_root();
    for relative in [
        "nook-app/nook-platform/clippy.toml",
        "preflight/clippy.toml",
        "nook-app/nook-platform/fuzz/clippy.toml",
    ] {
        let config =
            fs::read_to_string(root.join(relative)).with_context(|| format!("read {relative}"))?;
        for setting in [
            "allow-expect-in-tests = false",
            "allow-unwrap-in-tests = false",
        ] {
            if !config.contains(setting) {
                bail!("{relative} must configure {setting}");
            }
        }
    }
    Ok(())
}

#[test]
fn anyhow_exemption_requires_a_test_only_configuration() -> Result<()> {
    for (source, allowed) in [
        ("#[cfg(test)] use anyhow as failures;", true),
        (
            "#[cfg(all(test, unix))] mod tests { use anyhow::Result; }",
            true,
        ),
        ("#[cfg(not(test))] use anyhow as failures;", false),
        (
            "#[cfg(any(test, unix))] mod production { use anyhow::Result; }",
            false,
        ),
        (
            r#"#[cfg(feature = "test-data")] fn run() -> anyhow::Result<()> {}"#,
            false,
        ),
        ("use anyhow;", false),
    ] {
        let mut visitor = RustPolicyVisitor::default();
        visitor.visit_file(&syn::parse_file(source)?);
        assert_eq!(visitor.production_anyhow.is_empty(), allowed, "{source}");
    }
    Ok(())
}

#[test]
fn anyhow_is_available_only_to_rust_tests() -> Result<()> {
    let root = RepositoryFixture::repository_root();
    let mut files = Vec::new();
    collect_rust_files(&root, &mut files)?;

    let mut violations = Vec::new();
    for path in files {
        if is_rust_test_source(&path) {
            continue;
        }
        let source =
            fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        let syntax = syn::parse_file(&source)
            .with_context(|| format!("parse authored Rust {}", path.display()))?;
        let mut visitor = RustPolicyVisitor::default();
        visitor.visit_file(&syntax);
        for line in visitor.production_anyhow {
            violations.push(format!(
                "{}:{line}",
                path.strip_prefix(&root).unwrap_or(&path).display()
            ));
        }
    }

    let mut manifests = Vec::new();
    collect_named_files(&root, "Cargo.toml", &mut manifests)?;
    for manifest_path in manifests {
        let manifest = fs::read_to_string(&manifest_path)
            .with_context(|| format!("read {}", manifest_path.display()))?;
        let mut section = "";
        for (index, line) in manifest.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                section = trimmed;
            } else if trimmed.starts_with("anyhow")
                && section.ends_with("dependencies]")
                && !section.ends_with("dev-dependencies]")
                && section != "[workspace.dependencies]"
            {
                violations.push(format!(
                    "{}:{}",
                    manifest_path
                        .strip_prefix(&root)
                        .unwrap_or(&manifest_path)
                        .display(),
                    index + 1
                ));
            }
        }
    }

    if !violations.is_empty() {
        bail!(
            "anyhow is test-only; production Rust must expose concrete typed errors: {}",
            violations.join(", ")
        );
    }
    Ok(())
}

fn collect_named_files(directory: &Path, name: &str, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(directory)
        .with_context(|| format!("read directory {}", directory.display()))?
    {
        let path = entry?.path();
        if path.is_dir() {
            if !matches!(
                path.file_name().and_then(|value| value.to_str()),
                Some(".git" | "target")
            ) {
                collect_named_files(&path, name, files)?;
            }
        } else if path.file_name().and_then(|value| value.to_str()) == Some(name) {
            files.push(path);
        }
    }
    Ok(())
}

#[derive(Default)]
struct RustPolicyVisitor {
    production_anyhow: Vec<usize>,
    in_test: bool,
}

impl RustPolicyVisitor {
    fn cfg_test(attributes: &[Attribute]) -> bool {
        attributes.iter().any(|attribute| {
            attribute.path().is_ident("cfg")
                && attribute
                    .parse_args::<Meta>()
                    .is_ok_and(|condition| Self::requires_test(&condition))
        })
    }

    // Only a condition that requires `test` excludes the item from production.
    fn requires_test(condition: &Meta) -> bool {
        match condition {
            Meta::Path(path) => path.is_ident("test"),
            Meta::List(list) if list.path.is_ident("all") => list
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .is_ok_and(|terms| terms.iter().any(Self::requires_test)),
            Meta::List(list) if list.path.is_ident("any") => list
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .is_ok_and(|terms| terms.iter().all(Self::requires_test)),
            Meta::NameValue(_) | Meta::List(_) => false,
        }
    }

    fn inspect_use_tree(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(path) if path.ident == "anyhow" => {
                self.production_anyhow.push(path.ident.span().start().line);
            }
            UseTree::Path(path) => self.inspect_use_tree(&path.tree),
            UseTree::Group(group) => {
                for item in &group.items {
                    self.inspect_use_tree(item);
                }
            }
            UseTree::Name(name) if name.ident == "anyhow" => {
                self.production_anyhow.push(name.ident.span().start().line);
            }
            UseTree::Rename(rename) if rename.ident == "anyhow" => {
                self.production_anyhow
                    .push(rename.ident.span().start().line);
            }
            UseTree::Name(_) | UseTree::Rename(_) | UseTree::Glob(_) => {}
        }
    }
}

impl<'ast> Visit<'ast> for RustPolicyVisitor {
    fn visit_item_fn(&mut self, function: &'ast ItemFn) {
        let was_in_test = self.in_test;
        self.in_test |= Self::cfg_test(&function.attrs);
        visit::visit_item_fn(self, function);
        self.in_test = was_in_test;
    }

    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        let was_in_test = self.in_test;
        self.in_test |= Self::cfg_test(&module.attrs);
        visit::visit_item_mod(self, module);
        self.in_test = was_in_test;
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        if !self.in_test && !Self::cfg_test(&item.attrs) {
            self.inspect_use_tree(&item.tree);
        }
        visit::visit_item_use(self, item);
    }

    fn visit_macro(&mut self, value: &'ast Macro) {
        if !self.in_test
            && value
                .path
                .segments
                .first()
                .is_some_and(|segment| segment.ident == "anyhow")
        {
            self.production_anyhow.push(value.path.span().start().line);
        }
        visit::visit_macro(self, value);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        if !self.in_test
            && path
                .segments
                .first()
                .is_some_and(|segment| segment.ident == "anyhow")
        {
            self.production_anyhow.push(path.span().start().line);
        }
        visit::visit_path(self, path);
    }
}
