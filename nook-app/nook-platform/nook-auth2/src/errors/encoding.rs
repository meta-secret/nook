//! Payload-independent reasons for parsing and writing protected records.
use serde_json::error::Category;
use std::collections::TryReserveError;
use thiserror::Error;

/// A serde diagnostic can contain the rejected field, text or key material.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum JsonFailure {
    #[error("JSON I/O failure.")]
    Io,
    #[error("Unexpected JSON data.")]
    Data,
}

#[derive(Debug, Error)]
pub enum PayloadWriteError {
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("Failed to reserve the protected payload buffer.")]
    Allocation(#[from] TryReserveError),
    #[error("Protected payload is too large.")]
    TooLarge,
}

#[derive(Debug, Error)]
pub enum DirectoryEncodingError {
    #[error("{0}")]
    Validation(#[from] super::ValidationError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
}

/// Structured syntax errors carry only a parser reason and location. Data
/// errors can contain the input and I/O errors can expose caller context.
#[derive(Debug, Error)]
pub enum JsonInputError {
    #[non_exhaustive]
    #[error("{0}")]
    Syntax(#[source] serde_json::Error),
    #[error("{0}")]
    Rejected(#[source] JsonFailure),
}

impl From<serde_json::Error> for JsonInputError {
    fn from(error: serde_json::Error) -> Self {
        match error.classify() {
            Category::Syntax | Category::Eof => Self::Syntax(error),
            Category::Data => Self::Rejected(JsonFailure::Data),
            Category::Io => Self::Rejected(JsonFailure::Io),
        }
    }
}
