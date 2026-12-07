//! Update or check the complete persisted-type history against the compiled registry.
use clap::{Parser, ValueEnum};
use std::path::PathBuf;

mod history;

#[derive(Clone, Copy, ValueEnum)]
enum Command {
    Check,
    Update,
}

#[derive(Parser)]
#[command(about = "Compare compiled Versioned models with the complete persisted-format history")]
struct Options {
    command: Command,
    #[arg(
        long,
        required_unless_present = "bootstrap",
        conflicts_with = "bootstrap"
    )]
    previous: Option<PathBuf>,
    #[arg(long)]
    bootstrap: bool,
    /// Check an already-reviewed source revision against an earlier public release.
    #[arg(long, requires = "previous", conflicts_with = "bootstrap")]
    released_prefix: bool,
    #[arg(long)]
    snapshot: PathBuf,
    #[arg(long, default_value = ".")]
    root: PathBuf,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::parse();
    if options.released_prefix && matches!(options.command, Command::Update) {
        return Err("--released-prefix is only available for a read-only release check".into());
    }
    let anchor = if options.released_prefix {
        history::Anchor::Released
    } else {
        history::Anchor::Source
    };
    let registry = nook_format_registry::inventory(&options.root)?;
    history::synchronize(
        registry,
        anchor,
        options.previous.as_deref(),
        &options.snapshot,
        matches!(options.command, Command::Update),
    )?;
    Ok(())
}
