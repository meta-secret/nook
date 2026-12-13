//! Update or check the complete persisted-type history against the compiled registry.
use clap::{Parser, ValueEnum};
use std::{path::PathBuf, process::ExitCode};
use thiserror::Error;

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

#[derive(Debug, Error)]
enum CliError {
    #[error("--released-prefix is only available for a read-only release check")]
    ReleasedPrefixUpdate,
    #[error("{0}")]
    Inventory(#[from] nook_format_registry::RegistryError),
    #[error("{0}")]
    History(#[from] history::Error),
}

fn main() -> ExitCode {
    match run(Options::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(options: Options) -> Result<(), CliError> {
    if options.released_prefix && matches!(options.command, Command::Update) {
        return Err(CliError::ReleasedPrefixUpdate);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_prefix_cannot_authorize_a_snapshot_update() -> Result<(), clap::Error> {
        let options = Options::try_parse_from([
            "registry",
            "update",
            "--previous",
            "previous.json",
            "--released-prefix",
            "--snapshot",
            "history.json",
        ])?;
        assert!(matches!(run(options), Err(CliError::ReleasedPrefixUpdate)));
        Ok(())
    }
}
