#[path = "../../../nook-app/nook-platform/nook-i18n/catalogs.rs"]
pub mod catalogs;
mod check;
mod extension;
mod landing;
mod render;
mod web_surfaces;

use catalogs::{Application, Catalogs, Locale, Selection};
use extension::ChromeMessages;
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

/// No filesystem changes are permitted until all output paths are unique.
struct CheckedOutputs {
    files: Vec<Output>,
    paths: BTreeSet<PathBuf>,
}

impl TryFrom<Vec<Output>> for CheckedOutputs {
    type Error = OutputError;

    fn try_from(files: Vec<Output>) -> Result<Self, Self::Error> {
        let mut paths = BTreeSet::new();
        for output in &files {
            if !paths.insert(output.path.clone()) {
                return Err(OutputError::Duplicate(output.path.clone()));
            }
        }
        Ok(Self { files, paths })
    }
}

struct Synchronized {
    action: Action,
    paths: BTreeSet<PathBuf>,
}

impl CheckedOutputs {
    fn sync(self, action: Action) -> Result<Synchronized, OutputError> {
        for Output { path, content } in self.files {
            match action {
                Action::Generate => {
                    let parent = path
                        .parent()
                        .ok_or_else(|| OutputError::MissingParent(path.to_owned()))?;
                    fs::create_dir_all(parent).map_err(|source| OutputError::CreateDirectory {
                        path: parent.to_owned(),
                        source,
                    })?;
                    fs::write(&path, content).map_err(|source| OutputError::Write {
                        path: path.to_owned(),
                        source,
                    })?;
                }
                Action::Check => match fs::read_to_string(&path) {
                    Ok(text) if text == content => {}
                    Ok(_) => return Err(OutputError::Stale(path.to_owned())),
                    Err(source) => {
                        return Err(OutputError::Read {
                            path: path.to_owned(),
                            source,
                        });
                    }
                },
            }
        }
        Ok(Synchronized {
            action,
            paths: self.paths,
        })
    }
}

impl Synchronized {
    fn obsolete_categories(&self, root: &Path) -> Result<(), OutputError> {
        let directory = root.join(CATEGORY_DIR);
        let list = |source| OutputError::ListCategories {
            path: directory.clone(),
            source,
        };
        for entry in fs::read_dir(&directory).map_err(list)? {
            let path = entry.map_err(list)?.path();
            if path.extension().is_some_and(|ext| ext == "rs") && !self.paths.contains(&path) {
                match self.action {
                    Action::Generate => fs::remove_file(&path)
                        .map_err(|source| OutputError::RemoveCategory { path, source })?,
                    Action::Check => {
                        return Err(OutputError::ObsoleteCategory(path));
                    }
                }
            }
        }
        Ok(())
    }
}

impl Command {
    fn repo_root() -> Result<PathBuf, CodegenError> {
        env::current_dir()
            .map_err(CodegenError::CurrentDirectory)?
            .ancestors()
            .find(|path| path.join("nook-app/nook-web").is_dir())
            .map(Path::to_path_buf)
            .ok_or(CodegenError::MissingCheckout)
    }
}

fn main() -> ExitCode {
    match Command::execute(env::args().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::FAILURE
        }
    }
}

impl Command {
    fn execute(mut args: impl Iterator<Item = String>) -> Result<(), CodegenError> {
        let command = args.next().ok_or(CodegenError::MissingCommand)?;
        let root = match args.next() {
            Some(path) => {
                let path = PathBuf::from(path);
                path.canonicalize()
                    .map_err(|source| CodegenError::ResolveCheckout { path, source })?
            }
            None => Self::repo_root()?,
        };
        if args.next().is_some() {
            return Err(CodegenError::ExtraArguments);
        }
        let action = match Self::try_from(command)? {
            Command::Generate => Action::Generate,
            Command::Check => Action::Check,
            Command::GenerateSelector => {
                CheckedOutputs::try_from(landing::selector_outputs(&root)?)?
                    .sync(Action::Generate)?;
                return Ok(());
            }
            Command::CheckSelector => {
                CheckedOutputs::try_from(landing::selector_outputs(&root)?)?.sync(Action::Check)?;
                return Ok(());
            }
        };
        let catalogs = Catalogs::load(&root.join("nook-app"))?;
        let mut outputs = CatalogOutputs::render(&root, &catalogs)?;
        outputs.files.extend(landing::outputs(&root)?);
        outputs.files.extend(web_surfaces::outputs(&root)?);
        let extension_dir = root.join("nook-app/nook-web/nook-web-extension/src");
        for locale in [Locale::En, Locale::Ru] {
            let bundle = catalogs.compose(Selection {
                application: Application::Extension,
                locale,
            });
            let messages = ChromeMessages::try_from(&bundle)?;
            let code = locale.code();
            outputs.files.push(Output {
                path: extension_dir.join(format!("generated/_locales/{code}/messages.json")),
                content: messages.chrome_messages()?,
            });
            if let Locale::En = locale {
                outputs.files.push(Output {
                    path: extension_dir.join("lib/browser-message-keys.ts"),
                    content: messages.browser_message_keys()?,
                });
            }
        }
        let synced = CheckedOutputs::try_from(outputs.files)?.sync(action)?;
        synced.obsolete_categories(&root)?;
        if let Action::Check = synced.action {
            check::source_policy(&root, &outputs.keys, &synced.paths)?;
        }
        Ok(())
    }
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
            assert!(Command::try_from(invalid.to_owned()).is_err());
        }
        Ok(())
    }

    #[test]
    fn rejects_unknown_operations_and_extraneous_arguments() -> Result<(), CodegenError> {
        let root = Command::repo_root()?.display().to_string();
        assert!(matches!(
            Command::execute(Vec::new().into_iter()),
            Err(CodegenError::MissingCommand)
        ));
        assert!(matches!(
            Command::execute(["typo".to_owned(), root.clone()].into_iter()),
            Err(CodegenError::UnknownCommand { raw, .. }) if raw == "typo"
        ));
        assert!(matches!(
            Command::execute(["check".to_owned(), root, "excess".to_owned()].into_iter()),
            Err(CodegenError::ExtraArguments)
        ));
        Ok(())
    }

    #[test]
    fn check_validates_the_real_checkout() -> Result<(), CodegenError> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        Command::execute(["check".to_owned(), root.display().to_string()].into_iter())
    }

    #[test]
    fn generated_files_detect_drift_and_clean_removed_categories() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let path = root.join(CATEGORY_DIR).join("sample.rs");
        let output = || Output {
            path: path.clone(),
            content: "first".to_owned(),
        };
        let run = |action| CheckedOutputs::try_from(vec![output()])?.sync(action);
        assert!(matches!(
            CheckedOutputs::try_from(vec![output(),output()]),
            Err(OutputError::Duplicate(file)) if file == path
        ));
        assert!(!path.try_exists()?);
        assert!(matches!(
            run(Action::Check),
            Err(OutputError::Read { path: missing, source }) if missing == path && source.kind() == io::ErrorKind::NotFound
        ));
        run(Action::Generate)?;
        let verified = run(Action::Check)?;
        fs::write(&path, "stale")?;
        assert!(matches!(
            run(Action::Check),
            Err(OutputError::Stale(file)) if file == path
        ));
        let stale = path.with_file_name("old.rs");
        fs::write(&stale, "")?;
        assert!(matches!(
            verified.obsolete_categories(root),
            Err(OutputError::ObsoleteCategory(file)) if file == stale
        ));
        run(Action::Generate)?.obsolete_categories(root)?;
        assert!(!stale.try_exists()?);
        assert!(path.try_exists()?);
        Ok(())
    }
}
