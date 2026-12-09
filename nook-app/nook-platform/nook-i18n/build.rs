mod catalogs;

use catalogs::{Application, Catalogs, Locale};
use std::env;
use std::error::Error;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let app_root = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("../..");
    let out = PathBuf::from(env::var("OUT_DIR")?);
    println!("cargo:rerun-if-changed=catalogs.rs");
    println!("cargo:rerun-if-changed=build.rs");
    for path in Catalogs::source_files(&app_root).flatten() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let catalogs = Catalogs::load(&app_root)?;
    for (application, stem) in [
        (Application::Complete, "complete"),
        (Application::Simple, "simple"),
        (Application::Sentinel, "sentinel"),
        (Application::Extension, "extension"),
    ] {
        for locale in [Locale::En, Locale::Ru] {
            let destination = out.join(format!("{stem}-{}.json", locale.code()));
            fs::write(
                destination,
                serde_json::to_vec(&catalogs.compose(application, locale))?,
            )?;
        }
    }
    Ok(())
}
