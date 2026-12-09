use regex::Regex;
use std::{
    collections::BTreeSet,
    error::Error,
    fs,
    path::{Path, PathBuf},
};

const BROWSER_KEYS: &str = "nook-app/nook-web/nook-web-extension/src/lib/browser-message-keys.ts";

struct Checks {
    literals: Regex,
    lookup: Regex,
}

impl Checks {
    fn new() -> Result<Self, regex::Error> {
        Ok(Self {
            literals: Regex::new(r#"'(?:\\.|[^'\\\r\n])*'|"(?:\\.|[^"\\\r\n])*""#)?,
            lookup: Regex::new(
                r#"(?:\b(?:t|translatedMessage|translatedMessageWithSubstitution|translateFromCatalog|translateWithReplacements|translate_from_catalog|translate_with_replacements)\s*\(|\.t\s*\(|chrome\.i18n\.getMessage\s*\()\s*["'`]"#,
            )?,
        })
    }

    fn literals<'a>(&self, source: &'a str) -> impl Iterator<Item = &'a str> {
        self.literals.find_iter(source).filter_map(|matched| {
            let text = matched.as_str();
            let literal = text.get(1..text.len() - 1)?;
            (!literal.is_empty() && !literal.contains('\\')).then_some(literal)
        })
    }

    fn is_source_directory(name: &str) -> bool {
        !matches!(
            name,
            ".git"
                | ".svelte-kit"
                | "coverage"
                | "dist"
                | "node_modules"
                | "nook-wasm-next"
                | "target"
        ) && !name.starts_with("__compile-contracts-")
    }

    fn source_files(directory: &Path, result: &mut Vec<PathBuf>) -> Result<(), Box<dyn Error>> {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if Self::is_source_directory(&name) {
                    Self::source_files(&path, result)?;
                }
            } else if kind.is_file()
                && matches!(
                    path.extension().and_then(|s| s.to_str()),
                    Some("js" | "mjs" | "rs" | "svelte" | "ts" | "tsx")
                )
            {
                result.push(path);
            }
        }
        Ok(())
    }
}

pub(crate) fn source_policy(
    root: &Path,
    canonical: &BTreeSet<String>,
    generated: &BTreeSet<PathBuf>,
) -> Result<(), Box<dyn Error>> {
    let checks = Checks::new()?;
    let browser_keys = root.join(BROWSER_KEYS);
    let source = fs::read_to_string(&browser_keys)?;
    let browser: BTreeSet<_> = checks.literals(&source).collect();
    let extension = root.join("nook-app/nook-web/nook-web-extension/src");
    let mut findings = Vec::new();
    for obsolete in ["nook-app-common", "nook-core", "nook-auth2"] {
        let file = root
            .join("nook-app/nook-platform")
            .join(obsolete)
            .join("src/generated/i18n_keys.rs");
        if file.try_exists()? {
            findings.push(format!("obsolete Rust key registry: {}", file.display()));
        }
    }
    let mut files = Vec::new();
    Checks::source_files(&root.join("nook-app"), &mut files)?;
    files.sort();
    for file in files {
        if generated.contains(&file) {
            continue;
        }
        let source = fs::read_to_string(&file)?;
        let path = file.strip_prefix(root)?;
        let is_extension = file.starts_with(&extension) && file != browser_keys;
        for literal in checks.literals(&source).collect::<BTreeSet<_>>() {
            if canonical.contains(literal) || (is_extension && browser.contains(literal)) {
                findings.push(format!("{}: raw translation key {literal}", path.display()));
            }
        }
        for hit in checks.lookup.find_iter(&source) {
            let line = source[..hit.start()]
                .bytes()
                .filter(|&b| b == b'\n')
                .count()
                + 1;
            findings.push(format!(
                "{}:{line}: literal translation lookup",
                path.display()
            ));
        }
    }
    if findings.is_empty() {
        Ok(())
    } else {
        Err(findings.join("\n").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_reports_authored_literals_and_ignores_generated_and_transient_sources()
    -> Result<(), Box<dyn Error>> {
        let temporary = tempfile::tempdir()?;
        let root = temporary.path();
        let registry = root.join(BROWSER_KEYS);
        let parent = registry.parent().ok_or("registry parent")?;
        fs::create_dir_all(parent)?;
        fs::write(
            &registry,
            "export const KEYS = { Title: 'personalPickerTitle' }",
        )?;
        let canonical = BTreeSet::from(["example.label".to_owned()]);
        let generated = BTreeSet::from([registry.clone()]);
        let transient = parent.join("__compile-contracts-test");
        fs::create_dir(&transient)?;
        fs::write(transient.join("test.ts"), "t('example.label')")?;
        source_policy(root, &canonical, &generated)?;
        fs::write(
            parent.join("bad.ts"),
            "const title = 'personalPickerTitle'\nt('example.label')",
        )?;
        let obsolete = root.join("nook-app/nook-platform/nook-core/src/generated/i18n_keys.rs");
        fs::create_dir_all(obsolete.parent().ok_or("registry parent")?)?;
        fs::write(&obsolete, "")?;
        let result =
            source_policy(root, &canonical, &generated).expect_err("invalid authored keys");
        let diagnostic = result.to_string();
        assert!(diagnostic.contains("obsolete Rust key registry"));
        assert!(diagnostic.contains("raw translation key personalPickerTitle"));
        assert!(diagnostic.contains("raw translation key example.label"));
        assert!(diagnostic.contains("bad.ts:2: literal translation lookup"));
        Ok(())
    }

    #[test]
    fn scan_includes_authored_sources_and_skips_compile_contract_fixtures() {
        assert!(Checks::is_source_directory("src"));
        assert!(!Checks::is_source_directory(
            "__compile-contracts-lint-contract"
        ));
        assert!(!Checks::is_source_directory("node_modules"));
    }

    #[test]
    fn recognizes_literal_keys_and_multiline_lookups() -> Result<(), Box<dyn Error>> {
        let checks = Checks::new()?;
        let input = r#""first.leaf" 'second.leaf' 'escaped\'quote' `dynamic`"#;
        assert_eq!(
            checks.literals(input).collect::<Vec<_>>(),
            ["first.leaf", "second.leaf"]
        );
        assert!(
            checks
                .lookup
                .is_match("translateFromCatalog(\n  'login.title')")
        );
        assert!(
            !checks
                .lookup
                .is_match("translateFromCatalog(keys.LoginTitle)")
        );
        Ok(())
    }
}
