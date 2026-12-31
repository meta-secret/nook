//! Only immutable Git objects and comparisons can address these GitHub reads.
use nook_event_log::{GitObjectId, GitObjectReference, InvalidGitObjectId};
use url::Url;

pub enum GitHubObject<'a> {
    RecursiveTree(&'a GitObjectId),
    Blob(&'a GitObjectId),
    Comparison {
        base: &'a GitObjectId,
        head: &'a GitObjectId,
    },
}

impl GitHubObject<'_> {
    pub fn endpoint(self, repository: &Url) -> Result<Url, InvalidGitObjectId> {
        let mut url = repository.clone();
        match self {
            Self::RecursiveTree(id) => {
                url.set_query(Some("recursive=1"));
                let mut path = url.path_segments_mut().map_err(|()| InvalidGitObjectId)?;
                GitObjectReference::Object(id).append_to(path.extend(["git", "trees"]));
            }
            Self::Blob(id) => {
                let mut path = url.path_segments_mut().map_err(|()| InvalidGitObjectId)?;
                GitObjectReference::Object(id).append_to(path.extend(["git", "blobs"]));
            }
            Self::Comparison { base, head } => {
                let mut path = url.path_segments_mut().map_err(|()| InvalidGitObjectId)?;
                GitObjectReference::Range { base, head }.append_to(path.push("compare"));
            }
        }
        Ok(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_event_log::{EventStorageBytes, GitBlobChecksum};

    #[test]
    fn git_object_ids_count_utf8_bytes_and_include_the_header() -> anyhow::Result<()> {
        // Reference outputs from git hash-object --stdin.
        for (text, expected) in [
            ("", "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"),
            ("Nook 🦉\n", "cd344a11c9dc787dbf6f8bced2eb4a3b31280f05"),
        ] {
            let bytes = EventStorageBytes::from(text.as_bytes().to_vec());
            let id = GitObjectId::from(GitBlobChecksum::from(&bytes));
            assert!(
                id.eq(&GitObjectId::try_from(expected.to_owned())?),
                "blob ID differs from the Git reference"
            );
            let repository = Url::parse("https://api.github.com/repos/owner/events")?;
            let blob = GitHubObject::Blob(&id).endpoint(&repository)?;
            assert_eq!(
                blob.path(),
                format!("/repos/owner/events/git/blobs/{expected}")
            );
        }
        Ok(())
    }
}
