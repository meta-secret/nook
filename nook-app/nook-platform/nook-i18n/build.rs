mod catalogs;

use catalogs::{Application, CatalogError, Catalogs, Locale};
use flate2::{Compression, write::ZlibEncoder};
use std::env;
use std::fs::File;
use std::io;
use std::path::PathBuf;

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
}

fn main() -> Result<(), BuildError> {
    let app_root =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(BuildError::ManifestDirectory)?)
            .join("../..");
    let out = PathBuf::from(env::var("OUT_DIR").map_err(BuildError::OutputDirectory)?);
    println!("cargo:rerun-if-changed=catalogs.rs");
    println!("cargo:rerun-if-changed=build.rs");
    for path in Catalogs::source_files(&app_root).flatten() {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let catalogs = Catalogs::load(&app_root)?;
    let mut same_vault_composition = true;
    for locale in [Locale::En, Locale::Ru] {
        let simple = catalogs.compose(Application::Simple, locale);
        let sentinel = catalogs.compose(Application::Sentinel, locale);
        same_vault_composition &= simple == sentinel;
        for (stem, document) in [
            ("simple", simple),
            ("sentinel", sentinel),
            (
                "extension",
                catalogs.compose(Application::Extension, locale),
            ),
            ("complete", catalogs.compose(Application::Complete, locale)),
        ] {
            let path = out.join(format!("{stem}-{}.json.zlib", <&str>::from(locale)));
            let mut encoder = ZlibEncoder::new(File::create(path)?, Compression::best());
            serde_json::to_writer(&mut encoder, &document)?;
            encoder.finish()?;
        }
    }

    println!("cargo:rustc-check-cfg=cfg(nook_shared_vault_catalogs)");
    if same_vault_composition {
        println!("cargo:rustc-cfg=nook_shared_vault_catalogs");
    }
    Ok(())
}
