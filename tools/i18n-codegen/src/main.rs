#[path = "../../../nook-app/nook-platform/nook-i18n/catalogs.rs"]
mod catalogs;
mod check;
mod extension;
mod landing;
mod render;
mod web_surfaces;

use catalogs::{Application, Catalogs, Locale};
use render::{CATEGORY_DIR, CatalogOutputs, Output};
use std::{
    collections::BTreeSet,
    env,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
enum Action {
    Generate,
    Check,
}

impl Action {
    fn sync(self, path: &Path, expected: &str) -> Result<(), Box<dyn Error>> {
        match self {
            Self::Generate => {
                let parent = path.parent().ok_or("output path has no parent")?;
                fs::create_dir_all(parent)?;
                fs::write(path, expected)?;
            }
            Self::Check => match fs::read_to_string(path) {
                Ok(text) if text == expected => {}
                Ok(_) => return Err(format!("stale generated file {}", path.display()).into()),
                Err(e) => return Err(format!("cannot check {}: {e}", path.display()).into()),
            },
        }
        Ok(())
    }

    fn files(self, outputs: &[Output]) -> Result<BTreeSet<PathBuf>, Box<dyn Error>> {
        let mut paths = BTreeSet::new();
        for (path, expected) in outputs {
            if !paths.insert(path.clone()) {
                return Err(format!("duplicate generated output {}", path.display()).into());
            }
            self.sync(path, expected)?;
        }
        Ok(paths)
    }

    fn obsolete_categories(
        self,
        root: &Path,
        expected: &BTreeSet<PathBuf>,
    ) -> Result<(), Box<dyn Error>> {
        for entry in fs::read_dir(root.join(CATEGORY_DIR))? {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "rs") && !expected.contains(&path) {
                match self {
                    Self::Generate => fs::remove_file(&path)?,
                    Self::Check => {
                        return Err(
                            format!("obsolete generated category {}", path.display()).into()
                        );
                    }
                }
            }
        }
        Ok(())
    }
}

fn repo_root() -> io::Result<PathBuf> {
    env::current_dir()?
        .ancestors()
        .find(|path| path.join("nook-app/nook-web").is_dir())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "run inside the Nook checkout or specify its path",
            )
        })
}

fn main() -> Result<(), Box<dyn Error>> {
    execute(env::args().skip(1))
}

fn execute(mut args: impl Iterator<Item = String>) -> Result<(), Box<dyn Error>> {
    let command = args
        .next()
        .ok_or("expected generate, check, generate-selector or check-selector")?;
    let root = match args.next() {
        Some(path) => PathBuf::from(path).canonicalize()?,
        None => repo_root()?,
    };
    if args.next().is_some() {
        return Err("too many arguments".into());
    }
    let action = match command.as_str() {
        "generate" | "generate-selector" => Action::Generate,
        "check" | "check-selector" => Action::Check,
        _ => return Err(format!("unknown i18n codegen command: {command}").into()),
    };
    if command.ends_with("-selector") {
        action.files(&landing::selector_outputs(&root)?)?;
        return Ok(());
    }
    let catalogs = Catalogs::load(&root.join("nook-app"))?;
    let mut outputs = CatalogOutputs::render(&root, &catalogs)?;
    outputs.files.extend(landing::outputs(&root)?);
    outputs.files.extend(web_surfaces::outputs(&root)?);
    let extension_dir = root.join("nook-app/nook-web/nook-web-extension/src");
    let chrome_en = catalogs.compose(Application::Extension, Locale::En);
    let chrome_ru = catalogs.compose(Application::Extension, Locale::Ru);
    for (code, bundle) in [("en", &chrome_en), ("ru", &chrome_ru)] {
        outputs.files.push((
            extension_dir.join(format!("generated/_locales/{code}/messages.json")),
            extension::chrome_messages(bundle)?,
        ));
    }
    outputs.files.push((
        extension_dir.join("lib/browser-message-keys.ts"),
        extension::browser_message_keys(&chrome_en)?,
    ));
    let expected = action.files(&outputs.files)?;
    action.obsolete_categories(&root, &expected)?;
    if matches!(action, Action::Check) {
        check::source_policy(&root, &outputs.keys, &expected)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_operations_and_extraneous_arguments() -> Result<(), Box<dyn Error>> {
        let root = repo_root()?.display().to_string();
        assert!(execute(Vec::new().into_iter()).is_err());
        let error =
            execute(["typo".to_owned(), root.clone()].into_iter()).expect_err("unknown command");
        assert!(error.to_string().contains("unknown i18n codegen command"));
        let error = execute(["check".to_owned(), root, "excess".to_owned()].into_iter())
            .expect_err("extra argument");
        assert!(error.to_string().contains("too many arguments"));
        Ok(())
    }

    #[test]
    fn check_validates_the_real_checkout() -> Result<(), Box<dyn Error>> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        execute(["check".to_owned(), root.display().to_string()].into_iter())
    }

    #[test]
    fn generated_files_detect_drift_and_clean_removed_categories() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let path = root.join(CATEGORY_DIR).join("sample.rs");
        let outputs = [(path.clone(), "first".to_owned())];
        assert!(Action::Check.files(&outputs).is_err());
        let current = Action::Generate.files(&outputs)?;
        Action::Check.files(&outputs)?;
        fs::write(&path, "stale")?;
        assert!(Action::Check.files(&outputs).is_err());
        let stale = path.with_file_name("old.rs");
        fs::write(&stale, "")?;
        assert!(Action::Check.obsolete_categories(root, &current).is_err());
        Action::Generate.obsolete_categories(root, &current)?;
        assert!(!stale.try_exists()?);
        assert!(path.try_exists()?);
        assert!(
            Action::Generate
                .files(&[outputs[0].clone(), outputs[0].clone()])
                .is_err()
        );
        Ok(())
    }
}
