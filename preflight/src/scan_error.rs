use crate::javascript_literals::JavaScriptLiteralFailure;
use oxc_resolver::ResolveError;
use std::error::Error as StdError;
use std::io;
use std::path::{PathBuf, StripPrefixError};
use std::str::Utf8Error;
use thiserror::Error;
use tree_sitter::LanguageError;

/// Syntax searches inspect unrelated siblings. A successful alternative wins,
/// but a failed search must not hide a concrete cause behind a shape mismatch.
pub(crate) trait SyntaxSearch: StdError + Sized {
    #[must_use]
    fn retain_cause(self, next: Self) -> Self {
        match (self.source(), next.source()) {
            (None, Some(_)) => next,
            _ => self,
        }
    }

    fn first_match<T>(
        mut self,
        candidates: impl IntoIterator<Item = Result<T, Self>>,
    ) -> Result<T, Self> {
        for candidate in candidates {
            match candidate {
                Ok(found) => return Ok(found),
                Err(reason) => self = self.retain_cause(reason),
            }
        }
        Err(self)
    }
}

// The public scans return io::Result. io::Error delegates source() to its
// payload, so the payload must expose the parser or path error as its source.
#[derive(Debug, Error)]
pub(super) enum ScanError {
    #[error("failed to parse {}: {source}", .path.display())]
    RustFile { path: PathBuf, source: syn::Error },
    #[error("failed to parse authored Rust {}: {source}", .path.display())]
    AuthoredRust { path: PathBuf, source: syn::Error },
    #[error("{0}")]
    UnitTestSyntax(#[source] syn::Error),
    #[error("{0}")]
    BoundarySyntax(#[source] syn::Error),
    #[error("{0}")]
    RelativePath(#[source] StripPrefixError),
    #[error("{0}")]
    Language(#[source] LanguageError),
    #[error("{0}")]
    ScriptText(#[source] Utf8Error),
    #[error("invalid static module reference")]
    StaticReference(#[source] JavaScriptLiteralFailure),
    #[error("{}: {source}", .path.display())]
    TypeScriptProject { path: PathBuf, source: ResolveError },
}

impl From<ScanError> for io::Error {
    fn from(error: ScanError) -> Self {
        match error {
            ScanError::RustFile { .. }
            | ScanError::AuthoredRust { .. }
            | ScanError::StaticReference(_)
            | ScanError::UnitTestSyntax(_) => Self::new(io::ErrorKind::InvalidData, error),
            ScanError::BoundarySyntax(_)
            | ScanError::RelativePath(_)
            | ScanError::Language(_)
            | ScanError::ScriptText(_)
            | ScanError::TypeScriptProject { .. } => Self::other(error),
        }
    }
}
