#[path = "../../../nook-app/nook-platform/nook-i18n/catalogs.rs"]
mod catalogs;
mod check;
mod extension;
mod landing;
mod render;
mod web_surfaces;

use catalogs::{Application, Catalogs, Locale};
use render::{CATEGORY_DIR, CatalogOutputs, Output};
use serde::{
    Deserialize,
    de::value::{Error as DecodeError, StrDeserializer},
};
use std::{
    collections::BTreeSet,
    env, fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Debug, thiserror::Error)]
enum CodegenError {
    #[error("expected generate, check, generate-selector or check-selector")]
    MissingCommand,
    #[error("unknown i18n codegen command: {raw}")]
    UnknownCommand { raw: String, source: DecodeError },
    #[error("too many arguments")]
    ExtraArguments,
    #[error("cannot locate current directory: {0}")]
    CurrentDirectory(#[source] io::Error),
    #[error("cannot resolve checkout {}: {source}", .path.display())]
    ResolveCheckout { path: PathBuf, source: io::Error },
    #[error("run inside the Nook checkout or specify its path")]
    MissingCheckout,
    #[error(transparent)]
    Output(#[from] OutputError),
    #[error(transparent)]
    Catalog(#[from] catalogs::CatalogError),
    #[error(transparent)]
    Render(#[from] render::RenderError),
    #[error(transparent)]
    Landing(#[from] landing::LandingError),
    #[error(transparent)]
    Selector(#[from] landing::SelectorError),
    #[error(transparent)]
    Web(#[from] web_surfaces::WebSurfaceError),
    #[error(transparent)]
    Extension(#[from] extension::ExtensionError),
    #[error(transparent)]
    Check(#[from] check::CheckError),
}

#[derive(Debug, thiserror::Error)]
enum OutputError {
    #[error("output path has no parent: {}", .0.display())]
    MissingParent(PathBuf),
    #[error("cannot create {}: {source}", .path.display())]
    CreateDirectory { path: PathBuf, source: io::Error },
    #[error("cannot write {}: {source}", .path.display())]
    Write { path: PathBuf, source: io::Error },
    #[error("cannot check {}: {source}", .path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("stale generated file {}", .0.display())]
    Stale(PathBuf),
    #[error("duplicate generated output {}", .0.display())]
    Duplicate(PathBuf),
    #[error("cannot list generated categories in {}: {source}", .path.display())]
    ListCategories { path: PathBuf, source: io::Error },
    #[error("obsolete generated category {}", .0.display())]
    ObsoleteCategory(PathBuf),
    #[error("cannot remove obsolete generated category {}: {source}", .path.display())]
    RemoveCategory { path: PathBuf, source: io::Error },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Command {
    Generate,
    Check,
    GenerateSelector,
    CheckSelector,
}

impl TryFrom<String> for Command {
    type Error = CodegenError;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        Self::deserialize(StrDeserializer::<DecodeError>::new(&raw))
            .map_err(|source| CodegenError::UnknownCommand { raw, source })
    }
}

#[derive(Clone, Copy)]
enum Action {
    Generate,
    Check,
}

impl Action {
    fn sync(self, path: &Path, expected: &str) -> Result<(), OutputError> {
        match self {
            Self::Generate => {
                let parent = path
                    .parent()
                    .ok_or_else(|| OutputError::MissingParent(path.to_owned()))?;
                fs::create_dir_all(parent).map_err(|source| OutputError::CreateDirectory {
                    path: parent.to_owned(),
                    source,
                })?;
                fs::write(path, expected).map_err(|source| OutputError::Write {
                    path: path.to_owned(),
                    source,
                })?;
            }
            Self::Check => match fs::read_to_string(path) {
                Ok(text) if text == expected => {}
                Ok(_) => return Err(OutputError::Stale(path.to_owned())),
                Err(source) => {
                    return Err(OutputError::Read {
                        path: path.to_owned(),
                        source,
                    });
                }
            },
        }
        Ok(())
    }

    fn files(self, outputs: &[Output]) -> Result<BTreeSet<PathBuf>, OutputError> {
        let mut paths = BTreeSet::new();
        for (path, expected) in outputs {
            if !paths.insert(path.clone()) {
                return Err(OutputError::Duplicate(path.clone()));
            }
            self.sync(path, expected)?;
        }
        Ok(paths)
    }

    fn obsolete_categories(
        self,
        root: &Path,
        expected: &BTreeSet<PathBuf>,
    ) -> Result<(), OutputError> {
        let directory = root.join(CATEGORY_DIR);
        let list = |source| OutputError::ListCategories {
            path: directory.clone(),
            source,
        };
        for entry in fs::read_dir(&directory).map_err(list)? {
            let path = entry.map_err(list)?.path();
            if path.extension().is_some_and(|ext| ext == "rs") && !expected.contains(&path) {
                match self {
                    Self::Generate => fs::remove_file(&path)
                        .map_err(|source| OutputError::RemoveCategory { path, source })?,
                    Self::Check => {
                        return Err(OutputError::ObsoleteCategory(path));
                    }
                }
            }
        }
        Ok(())
    }
}

fn repo_root() -> Result<PathBuf, CodegenError> {
    env::current_dir()
        .map_err(CodegenError::CurrentDirectory)?
        .ancestors()
        .find(|path| path.join("nook-app/nook-web").is_dir())
        .map(Path::to_path_buf)
        .ok_or(CodegenError::MissingCheckout)
}

fn main() -> ExitCode {
    match execute(env::args().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn execute(mut args: impl Iterator<Item = String>) -> Result<(), CodegenError> {
    let command = args.next().ok_or(CodegenError::MissingCommand)?;
    let root = match args.next() {
        Some(path) => {
            let path = PathBuf::from(path);
            path.canonicalize()
                .map_err(|source| CodegenError::ResolveCheckout { path, source })?
        }
        None => repo_root()?,
    };
    if args.next().is_some() {
        return Err(CodegenError::ExtraArguments);
    }
    let action = match Command::try_from(command)? {
        Command::Generate => Action::Generate,
        Command::Check => Action::Check,
        Command::GenerateSelector => {
            Action::Generate.files(&landing::selector_outputs(&root)?)?;
            return Ok(());
        }
        Command::CheckSelector => {
            Action::Check.files(&landing::selector_outputs(&root)?)?;
            return Ok(());
        }
    };
    let catalogs = Catalogs::load(&root.join("nook-app"))?;
    let mut outputs = CatalogOutputs::render(&root, &catalogs)?;
    outputs.files.extend(landing::outputs(&root)?);
    outputs.files.extend(web_surfaces::outputs(&root)?);
    let extension_dir = root.join("nook-app/nook-web/nook-web-extension/src");
    let chrome_en = catalogs.compose(Application::Extension, Locale::En);
    let chrome_ru = catalogs.compose(Application::Extension, Locale::Ru);
    for (locale, bundle) in [(Locale::En, &chrome_en), (Locale::Ru, &chrome_ru)] {
        let code = <&str>::from(locale);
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
    fn commands_decode_exactly_at_the_cli_boundary() -> Result<(), CodegenError> {
        assert_eq!(Command::try_from("generate".to_owned())?, Command::Generate);
        assert_eq!(Command::try_from("check".to_owned())?, Command::Check);
        assert_eq!(
            Command::try_from("generate-selector".to_owned())?,
            Command::GenerateSelector
        );
        assert_eq!(
            Command::try_from("check-selector".to_owned())?,
            Command::CheckSelector
        );
        for invalid in ["generate_selector", "anything-selector", "check "] {
            assert!(matches!(
                Command::try_from(invalid.to_owned()),
                Err(CodegenError::UnknownCommand { raw, .. }) if raw == invalid
            ));
        }
        Ok(())
    }

    #[test]
    fn rejects_unknown_operations_and_extraneous_arguments() -> Result<(), CodegenError> {
        let root = repo_root()?.display().to_string();
        assert!(matches!(
            execute(Vec::new().into_iter()),
            Err(CodegenError::MissingCommand)
        ));
        assert!(matches!(
            execute(["typo".to_owned(), root.clone()].into_iter()),
            Err(CodegenError::UnknownCommand { raw, .. }) if raw == "typo"
        ));
        assert!(matches!(
            execute(["check".to_owned(), root, "excess".to_owned()].into_iter()),
            Err(CodegenError::ExtraArguments)
        ));
        Ok(())
    }

    #[test]
    fn check_validates_the_real_checkout() -> Result<(), CodegenError> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        execute(["check".to_owned(), root.display().to_string()].into_iter())
    }

    #[test]
    fn generated_files_detect_drift_and_clean_removed_categories() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let path = root.join(CATEGORY_DIR).join("sample.rs");
        let outputs = [(path.clone(), "first".to_owned())];
        assert!(matches!(
            Action::Check.files(&outputs),
            Err(OutputError::Read { path: missing, source }) if missing == path && source.kind() == io::ErrorKind::NotFound
        ));
        let current = Action::Generate.files(&outputs)?;
        Action::Check.files(&outputs)?;
        fs::write(&path, "stale")?;
        assert!(matches!(
            Action::Check.files(&outputs),
            Err(OutputError::Stale(file)) if file == path
        ));
        let stale = path.with_file_name("old.rs");
        fs::write(&stale, "")?;
        assert!(matches!(
            Action::Check.obsolete_categories(root, &current),
            Err(OutputError::ObsoleteCategory(file)) if file == stale
        ));
        Action::Generate.obsolete_categories(root, &current)?;
        assert!(!stale.try_exists()?);
        assert!(path.try_exists()?);
        assert!(matches!(
            Action::Generate.files(&[outputs[0].clone(), outputs[0].clone()]),
            Err(OutputError::Duplicate(file)) if file == path
        ));
        Ok(())
    }
}
