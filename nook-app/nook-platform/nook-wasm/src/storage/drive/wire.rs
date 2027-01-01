//! Drive's answers, decoded by what each request asks for: a field the
//! request always gets back is required, and documented absence is a named
//! state.
use crate::NookError;
use nook_core::{ProviderInstant, ProviderVaultTime};
use serde::Deserialize;

/// Boundary conversion: Drive's optional `nextPageToken`, read here as the next page or the end.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "Option<String>")]
pub(crate) enum PageCompletion {
    Continue(String),
    Complete,
}

impl From<Option<String>> for PageCompletion {
    fn from(token: Option<String>) -> Self {
        match token {
            Some(token) => Self::Continue(token),
            None => Self::Complete,
        }
    }
}

/// Which page of a Drive listing a request asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DrivePageRequest {
    FirstPage,
    Continuation(String),
}

impl From<PageCompletion> for PageAfter {
    /// The request for the page after one with this completion; the last
    /// page has none.
    fn from(completion: PageCompletion) -> Self {
        match completion {
            PageCompletion::Continue(token) => Self::Next(DrivePageRequest::Continuation(token)),
            PageCompletion::Complete => Self::Done,
        }
    }
}

/// Whether a listing goes on to another page.
pub(crate) enum PageAfter {
    Next(DrivePageRequest),
    Done,
}

/// Drive's `createdTime` for a listed file; a listing that asks for it
/// always gets it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub(crate) struct CreatedTime(String);

impl TryFrom<&CreatedTime> for ProviderVaultTime {
    type Error = NookError;

    /// The listed creation time; a value Drive did not format as RFC 3339
    /// fails closed.
    fn try_from(CreatedTime(time): &CreatedTime) -> Result<Self, Self::Error> {
        Ok(Self::Reported {
            at: ProviderInstant::parse_rfc3339(time)?,
        })
    }
}

/// A folder Drive created: its id and name, which the request asks back.
#[derive(Debug, Deserialize)]
pub(in crate::storage) struct DriveCreatedFolder {
    pub(in crate::storage) id: String,
    pub(in crate::storage) name: String,
}
