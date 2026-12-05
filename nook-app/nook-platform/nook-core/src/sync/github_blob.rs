//! Git wire compatibility only. The object identifier cannot establish
//! event identity, signature validity, authorization or graph admission.
use crate::EventStorageBytes;
use sha1::{Digest, Sha1};

pub struct GitBlobChecksum(String);

impl GitBlobChecksum {
    #[must_use]
    pub fn of(event: &EventStorageBytes) -> Self {
        let bytes = event.as_ref();
        let mut hash = Sha1::new();
        hash.update(format!("blob {}\0", bytes.len()));
        hash.update(bytes);
        Self(hex::encode(hash.finalize()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn git_object_ids_count_utf8_bytes_and_include_the_header() {
        // Reference outputs from git hash-object --stdin.
        for (text, expected) in [
            ("", "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"),
            ("Nook 🦉\n", "cd344a11c9dc787dbf6f8bced2eb4a3b31280f05"),
        ] {
            assert_eq!(
                GitBlobChecksum::of(&text.as_bytes().to_vec().into()).as_str(),
                expected
            );
        }
    }
}
