pub struct WebSourceInventory<'scan> {
    pub directory: &'scan Path,
    pub next_wasm_package: &'scan Path,
    pub files: &'scan mut Vec<PathBuf>,
}
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) const NEXT_WASM_PACKAGE: &str =
    "nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm-next";

impl WebSourceInventory<'_> {
    pub fn collect_web_source_files(self) -> io::Result<()> {
        let Self {
            directory,
            next_wasm_package,
            files,
        } = self;
        if !directory.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();
            if path.is_dir() {
                if path != next_wasm_package
                    && !path
                        .file_name()
                        .and_then(OsStr::to_str)
                        .is_some_and(|name| {
                            matches!(
                                name,
                                "build"
                                    | "dist"
                                    | "node_modules"
                                    | "nook-companion-wasm"
                                    | "nook-wasm"
                                    | "target"
                            )
                        })
                {
                    (WebSourceInventory {
                        directory: &path,
                        next_wasm_package,
                        files,
                    })
                    .collect_web_source_files()?;
                }
            } else if path
                .extension()
                .and_then(OsStr::to_str)
                .is_some_and(WebSourceInventory::is_supported_web_source_extension)
            {
                files.push(path);
            }
        }
        Ok(())
    }
}

impl WebSourceInventory<'_> {
    pub(super) fn is_supported_web_source_extension(extension: &str) -> bool {
        matches!(
            extension,
            "cjs" | "cts" | "js" | "jsx" | "mjs" | "mts" | "svelte" | "ts" | "tsx"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TypeScriptApplicationState, Violation};

    #[test]
    fn scans_same_named_authored_directory_beside_generated_next_wasm() -> anyhow::Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        let generated = root.join(NEXT_WASM_PACKAGE);
        let authored = root
            .join("nook-app/nook-web/nook-web-shared/src/vault-app/experimental/nook-wasm-next");
        for directory in [&generated, &authored] {
            fs::create_dir_all(directory)?;
            fs::write(directory.join("binding.js"), "const value = null;\n")?;
        }

        let mut files = Vec::new();
        WebSourceInventory {
            directory: &root.join("nook-app/nook-web"),
            next_wasm_package: &generated,
            files: &mut files,
        }
        .collect_web_source_files()?;
        assert_eq!(files, vec![authored.join("binding.js")]);
        assert_eq!(
            TypeScriptApplicationState::typescript_null_absence_sentinels(root)?,
            vec![Violation {
                path: authored.strip_prefix(root)?.join("binding.js"),
                line: 1,
            }]
        );
        Ok(())
    }
}
