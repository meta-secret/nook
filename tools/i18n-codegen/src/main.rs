#[path = "../../../nook-app/nook-platform/nook-i18n/catalogs.rs"]
pub mod catalogs;
mod extension;
mod landing;
mod publication;
mod render;
mod web_surfaces;

use publication::{Action, OutputError};
use serde::{
    Deserialize,
    de::value::{Error as DecodeError, StrDeserializer},
};
use std::{
    env, io,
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
    #[error("{0}")]
    Output(#[from] OutputError),
    #[error("{0}")]
    Catalog(#[from] catalogs::CatalogError),
    #[error("{0}")]
    Render(#[from] render::RenderError),
    #[error("{0}")]
    Landing(#[from] landing::LandingError),
    #[error("{0}")]
    Selector(#[from] landing::SelectorError),
    #[error("{0}")]
    Web(#[from] web_surfaces::WebSurfaceError),
    #[error("{0}")]
    Extension(#[from] extension::ExtensionError),
    #[error("{0}")]
    Check(#[from] publication::CheckError),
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
        match Self::try_from(command)? {
            Self::Generate => Action::Generate.catalog(&root),
            Self::Check => Action::Check.catalog(&root),
            Self::GenerateSelector => Action::Generate.selector(&root),
            Self::CheckSelector => Action::Check.selector(&root),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn missing_catalog_reports_both_catalog_and_io_causes() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let Err(error) = Action::Check.catalog(checkout.path()) else {
            anyhow::bail!("expected a missing catalog");
        };
        let Some(catalog) = error
            .source()
            .and_then(|cause| cause.downcast_ref::<catalogs::CatalogError>())
        else {
            return Err(error.into());
        };
        assert_eq!(error.to_string(), catalog.to_string());
        assert!(matches!(
            catalog.source().and_then(|cause| cause.downcast_ref::<io::Error>()),
            Some(source) if source.kind() == io::ErrorKind::NotFound
        ));
        Ok(())
    }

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
}
