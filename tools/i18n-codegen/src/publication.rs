//! Only successful synchronization of a complete catalog permits removal of
//! obsolete categories. Selector generation has no access to that transition.
#[path = "check.rs"]
mod check;
pub(super) use check::CheckError;

use crate::{
    CodegenError,
    catalogs::{Application, Catalogs, Locale, Selection},
    extension::ChromeMessages,
    landing::{LandingCatalog, Selector},
    render::{CATEGORY_DIR, CatalogOutputs, Identifiers, Output},
    web_surfaces::WebSurfaces,
};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub(super) enum OutputError {
    #[error("catalog generation produced no Rust categories")]
    MissingCategories,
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

#[derive(Clone, Copy)]
pub(super) enum Action {
    Generate,
    Check,
}

impl Action {
    pub(super) fn selector(self, root: &Path) -> Result<(), CodegenError> {
        Selector::compile(root)?.sync(self)?;
        Ok(())
    }

    pub(super) fn catalog(self, root: &Path) -> Result<(), CodegenError> {
        let draft = CatalogDraft::render(root)?;
        CheckedCatalog::try_from(draft)?.sync(self)?.finish()
    }
}

struct CatalogDraft<'a> {
    root: &'a Path,
    outputs: CatalogOutputs,
}

impl<'a> CatalogDraft<'a> {
    fn render(root: &'a Path) -> Result<Self, CodegenError> {
        let catalogs = Catalogs::load(&root.join("nook-app"))?;
        let mut outputs = catalogs.render(root)?;
        outputs.files.extend(LandingCatalog::outputs(root)?);
        outputs.files.extend(WebSurfaces { root }.render()?);
        let extension_dir = root.join("nook-app/nook-web/nook-web-extension/src");
        for locale in [Locale::En, Locale::Ru] {
            let bundle = catalogs.compose(Selection {
                application: Application::Extension,
                locale,
            });
            let messages = ChromeMessages::try_from(&bundle)?;
            outputs.files.push(Output {
                path: extension_dir.join(match locale {
                    Locale::En => "generated/_locales/en/messages.json",
                    Locale::Ru => "generated/_locales/ru/messages.json",
                }),
                content: messages.chrome_messages()?,
            });
            if let Locale::En = locale {
                outputs.files.push(Output {
                    path: extension_dir.join("lib/browser-message-keys.ts"),
                    content: messages.browser_message_keys()?,
                });
            }
        }

        Ok(Self { root, outputs })
    }
}

struct CheckedCatalog<'a> {
    draft: CatalogDraft<'a>,
    paths: BTreeSet<PathBuf>,
}

impl<'a> TryFrom<CatalogDraft<'a>> for CheckedCatalog<'a> {
    type Error = OutputError;

    fn try_from(draft: CatalogDraft<'a>) -> Result<Self, Self::Error> {
        let mut paths = BTreeSet::new();
        for output in &draft.outputs.files {
            if !paths.insert(output.path.clone()) {
                return Err(OutputError::Duplicate(output.path.clone()));
            }
        }
        let directory = draft.root.join(CATEGORY_DIR);
        match paths.iter().find(|path| {
            path.parent() == Some(directory.as_path())
                && path.extension() == Some(std::ffi::OsStr::new("rs"))
        }) {
            Some(_) => Ok(Self { draft, paths }),
            None => Err(OutputError::MissingCategories),
        }
    }
}

impl Output {
    fn sync(self, action: Action) -> Result<(), OutputError> {
        let Self { path, content } = self;
        match action {
            Action::Generate => {
                let parent = path
                    .parent()
                    .ok_or_else(|| OutputError::MissingParent(path.to_owned()))?;
                fs::create_dir_all(parent).map_err(|source| OutputError::CreateDirectory {
                    path: parent.to_owned(),
                    source,
                })?;
                fs::write(&path, content).map_err(|source| OutputError::Write { path, source })?;
            }
            Action::Check => match fs::read_to_string(&path) {
                Ok(text) if text == content => {}
                Ok(_) => return Err(OutputError::Stale(path)),
                Err(source) => {
                    return Err(OutputError::Read { path, source });
                }
            },
        }
        Ok(())
    }
}

struct SynchronizedCatalog<'a> {
    action: Action,
    root: &'a Path,
    keys: Identifiers,
    paths: BTreeSet<PathBuf>,
}

impl<'a> CheckedCatalog<'a> {
    fn sync(self, action: Action) -> Result<SynchronizedCatalog<'a>, OutputError> {
        let CatalogDraft { root, outputs } = self.draft;
        for output in outputs.files {
            output.sync(action)?;
        }
        Ok(SynchronizedCatalog {
            action,
            root,
            keys: outputs.keys,
            paths: self.paths,
        })
    }
}

struct ObsoleteCategory(PathBuf);

impl ObsoleteCategory {
    fn remove(self) -> Result<(), OutputError> {
        let Self(path) = self;
        fs::remove_file(&path).map_err(|source| OutputError::RemoveCategory { path, source })
    }
}

impl SynchronizedCatalog<'_> {
    fn finish(self) -> Result<(), CodegenError> {
        let directory = self.root.join(CATEGORY_DIR);
        let list = |source| OutputError::ListCategories {
            path: directory.clone(),
            source,
        };
        for entry in fs::read_dir(&directory).map_err(list)? {
            let path = entry.map_err(list)?.path();
            if path.extension().is_none_or(|ext| ext != "rs") || self.paths.contains(&path) {
                continue;
            }
            match self.action {
                Action::Generate => ObsoleteCategory(path).remove()?,
                Action::Check => return Err(OutputError::ObsoleteCategory(path).into()),
            }
        }
        if let Action::Check = self.action {
            self.check_sources()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_files_detect_drift_and_clean_removed_categories() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let path = root.join(CATEGORY_DIR).join("sample.rs");
        let output = || Output {
            path: path.clone(),
            content: "first".to_owned(),
        };
        let keys = Identifiers::try_from(BTreeSet::from(["sample.title".to_owned()]))?;
        let draft = |files| CatalogDraft {
            root,
            outputs: CatalogOutputs {
                files,
                keys: keys.clone(),
            },
        };
        let run = |action| CheckedCatalog::try_from(draft(vec![output()]))?.sync(action);
        assert!(matches!(
            CheckedCatalog::try_from(draft(Vec::new())),
            Err(OutputError::MissingCategories)
        ));
        assert!(matches!(
            CheckedCatalog::try_from(draft(vec![output(),output()])),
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
            verified.finish(),
            Err(CodegenError::Output(OutputError::ObsoleteCategory(file))) if file == stale
        ));
        run(Action::Generate)?.finish()?;
        assert!(!stale.try_exists()?);
        assert!(path.try_exists()?);
        Ok(())
    }
}
