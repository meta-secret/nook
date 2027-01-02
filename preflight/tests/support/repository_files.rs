#[path = "repository.rs"]
mod repository;

use anyhow::Context;
pub(crate) use repository::RepositoryFixture;
use std::{fs, path::Path};

pub(crate) trait RepositoryPathRead {
    fn read(&self, relative_path: &str) -> anyhow::Result<String>;
}

impl RepositoryPathRead for Path {
    fn read(&self, relative_path: &str) -> anyhow::Result<String> {
        fs::read_to_string(self.join(relative_path))
            .with_context(|| format!("failed to read {relative_path}"))
    }
}
