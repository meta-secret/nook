//! Update or check the complete persisted-type history against the compiled registry.
use clap::{Parser, ValueEnum};
use std::{path::PathBuf, process::ExitCode};
use thiserror::Error;

use nook_format_registry::{HistoryError, HistoryPlan, Registry, RegistryError, SourceBase};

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
    #[error("--released-prefix requires --previous")]
    MissingReleaseBase,
    #[error("{0}")]
    Inventory(#[from] RegistryError),
    #[error("{0}")]
    History(#[from] HistoryError),
}

fn main() -> ExitCode {
    match Audit::try_from(Options::parse()).and_then(Audit::run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Audit {
    root: PathBuf,
    snapshot: PathBuf,
    plan: HistoryPlan,
}

impl TryFrom<Options> for Audit {
    type Error = CliError;

    fn try_from(options: Options) -> Result<Self, Self::Error> {
        // Clap enforces --previous versus --bootstrap and requires --previous
        // on --released-prefix. Bind the chosen path to the allowed operation.
        let plan = match (options.command, options.released_prefix, options.previous) {
            (Command::Update, true, _) => return Err(CliError::ReleasedPrefixUpdate),
            (Command::Check, true, None) => return Err(CliError::MissingReleaseBase),
            (Command::Check, true, Some(previous)) => HistoryPlan::CheckRelease { previous },
            (command, false, previous) => {
                let base = match previous {
                    Some(path) => SourceBase::Previous(path),
                    None => SourceBase::Bootstrap,
                };
                match command {
                    Command::Check => HistoryPlan::Check(base),
                    Command::Update => HistoryPlan::Update(base),
                }
            }
        };
        Ok(Self {
            root: options.root,
            snapshot: options.snapshot,
            plan,
        })
    }
}

impl Audit {
    fn run(self) -> Result<(), CliError> {
        let registry = Registry::discover(&self.root)?;
        self.plan
            .synchronize(nook_format_registry::ArchiveRequest {
                registry,
                snapshot: &self.snapshot,
            })?;
        Ok(())
    }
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
        assert!(matches!(
            Audit::try_from(options),
            Err(CliError::ReleasedPrefixUpdate)
        ));
        Ok(())
    }
}
