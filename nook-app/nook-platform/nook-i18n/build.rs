pub mod catalogs;

use catalogs::{Application, CatalogError, Catalogs, Locale, Selection};
use flate2::{Compression, write::ZlibEncoder};
use std::collections::BTreeMap;
use std::env;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
enum BuildError {
    #[error("cannot read CARGO_MANIFEST_DIR")]
    ManifestDirectory(#[source] env::VarError),
    #[error("cannot read OUT_DIR")]
    OutputDirectory(#[source] env::VarError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error("cannot serialize translation catalog")]
    Serialize(#[from] serde_json::Error),
    #[error("cannot write compressed translation catalog")]
    Write(#[from] io::Error),
    #[error("cannot write typed catalog message conversions")]
    MessageKeys(#[source] io::Error),
}

fn main() -> Result<(), BuildError> {
    CatalogBuild::from_environment()?.compile()
}

struct CatalogBuild {
    app_root: PathBuf,
    out: PathBuf,
}

impl CatalogBuild {
    fn from_environment() -> Result<Self, BuildError> {
        let app_root =
            PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(BuildError::ManifestDirectory)?)
                .join("../..");
        let out = PathBuf::from(env::var("OUT_DIR").map_err(BuildError::OutputDirectory)?);
        Ok(Self { app_root, out })
    }

    fn compile(self) -> Result<(), BuildError> {
        let Self { app_root, out } = self;
        println!("cargo:rerun-if-changed=catalogs.rs");
        println!("cargo:rerun-if-changed=build.rs");
        for path in Catalogs::source_files(&app_root).flatten() {
            println!("cargo:rerun-if-changed={}", path.display());
        }

        let catalogs = Catalogs::load(&app_root)?;
        catalogs
            .write_message_keys(&out)
            .map_err(BuildError::MessageKeys)?;
        let mut sharing = VaultBundles::Shared;
        for locale in [Locale::En, Locale::Ru] {
            let compose = |application| {
                catalogs.compose(Selection {
                    application,
                    locale,
                })
            };
            let simple = compose(Application::Simple);
            let sentinel = compose(Application::Sentinel);
            sharing = match sharing {
                VaultBundles::Shared if simple != sentinel => VaultBundles::Separate,
                current => current,
            };
            let suffix = match locale {
                Locale::En => "en.json.zlib",
                Locale::Ru => "ru.json.zlib",
            };
            for (stem, document) in [
                ("simple", simple),
                ("sentinel", sentinel),
                ("extension", compose(Application::Extension)),
                ("complete", compose(Application::Complete)),
            ] {
                let path = out.join(format!("{stem}-{suffix}"));
                let mut encoder = ZlibEncoder::new(File::create(path)?, Compression::best());
                serde_json::to_writer(&mut encoder, &document)?;
                encoder.finish()?;
            }
        }

        println!("cargo:rustc-check-cfg=cfg(nook_shared_vault_catalogs)");
        if let VaultBundles::Shared = sharing {
            println!("cargo:rustc-cfg=nook_shared_vault_catalogs");
        }
        Ok(())
    }
}

impl Catalogs {
    // Bind the exact checked enum variants to the bilingual catalog at build time.
    // Neither a caller-provided string nor an implementation of TranslationKey
    // can use these infallible conversions.
    fn write_message_keys(&self, output: &Path) -> io::Result<()> {
        let paths = self.generated_paths();
        let mut categories = BTreeMap::<_, Vec<_>>::new();
        for path in &paths {
            let (category, leaf) = path.split_once('.').ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "missing translation key category",
                )
            })?;
            categories.entry(category).or_default().push((leaf, path));
        }
        let mut file = BufWriter::new(File::create(output.join("message_keys.rs"))?);
        for (category, entries) in categories {
            let key = format!("{}Key", Self::pascal_case(category));
            let projection = format!("FROM_{}", category.to_ascii_uppercase());
            writeln!(file, "impl CatalogMessage {{")?;
            writeln!(
                file,
                "    const {projection}: fn(keys::{key}) -> Self = |key| match key {{"
            )?;
            for (leaf, path) in entries {
                let variant = Self::pascal_case(leaf);
                writeln!(
                    file,
                    "        keys::{key}::{variant} => Self(Cow::Borrowed({path:?})),"
                )?;
            }
            writeln!(file, "    }};\n}}")?;
            writeln!(file, "impl From<keys::{key}> for CatalogMessage {{")?;
            writeln!(file, "    fn from(key: keys::{key}) -> Self {{")?;
            writeln!(file, "        Self::{projection}(key)\n    }}\n}}")?;
        }
        file.flush()
    }
}

enum VaultBundles {
    Shared,
    Separate,
}
