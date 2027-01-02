//! Compare a registry against an observed history. Only a source update can
//! produce a pending write, after the comparison succeeds.
use std::{
    cmp::Ordering,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

use super::snapshot::SnapshotSource;
use super::{Comparison, HistoryError, Proposal, Registry, Snapshot, SourcePrefix};

/// A released prefix is only available to a read-only operation.
pub enum HistoryPlan {
    Check(SourceBase),
    Update(SourceBase),
    CheckRelease { previous: PathBuf },
}

pub enum SourceBase {
    Bootstrap,
    Previous(PathBuf),
}

pub struct ArchiveRequest<'a> {
    pub registry: Registry,
    pub snapshot: &'a Path,
}

impl SourceBase {
    fn read(self) -> Result<SourcePrefix, HistoryError> {
        match self {
            Self::Bootstrap => Ok(SourcePrefix::Bootstrap),
            Self::Previous(path) => Snapshot::read_previous(&path).map(SourcePrefix::Previous),
        }
    }
}

/// Only a verified history can be encoded for a comparison or a pending write.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct CanonicalSnapshot(Vec<u8>);

impl TryFrom<&Snapshot> for CanonicalSnapshot {
    type Error = HistoryError;

    fn try_from(history: &Snapshot) -> Result<Self, Self::Error> {
        let mut bytes = serde_json::to_vec_pretty(history)?;
        bytes.push(b'\n');
        Ok(Self(bytes))
    }
}

impl CanonicalSnapshot {
    fn compare(&self, stored: &StoredSnapshot) -> Ordering {
        let Self(bytes) = self;
        bytes.cmp(&stored.bytes)
    }

    fn stage(self, destination: &mut NamedTempFile) -> io::Result<()> {
        let Self(bytes) = self;
        destination.write_all(&bytes)?;
        destination.as_file().sync_all()
    }
}

struct StoredSnapshot {
    bytes: Vec<u8>,
    history: Snapshot,
}

impl StoredSnapshot {
    fn read(path: &Path) -> Result<Self, HistoryError> {
        let bytes = fs::read(path).map_err(|e| HistoryError::ReadSnapshot {
            path: path.to_owned(),
            source: e,
        })?;
        let history = Snapshot::try_from(SnapshotSource {
            bytes: &bytes,
            path,
        })?;
        Ok(Self { bytes, history })
    }

    fn verify(self, expected: ExpectedSnapshot<'_>) -> Result<(), HistoryError> {
        match CanonicalSnapshot::try_from(&expected.history)?.compare(&self) {
            Ordering::Equal => Ok(()),
            Ordering::Less | Ordering::Greater => Err(HistoryError::StaleSnapshot(
                expected.destination.display().to_string(),
            )),
        }
    }
}

struct ExpectedSnapshot<'a> {
    history: Snapshot,
    destination: &'a Path,
}

struct PendingUpdate<'a> {
    snapshot: &'a Path,
    canonical: CanonicalSnapshot,
}

enum Update<'a> {
    Current,
    Publish(PendingUpdate<'a>),
}

impl<'a> ArchiveRequest<'a> {
    fn prepare_update(self, prefix: SourcePrefix) -> Result<Update<'a>, HistoryError> {
        let Self { registry, snapshot } = self;
        let stored = match StoredSnapshot::read(snapshot) {
            Ok(existing) => existing,
            Err(HistoryError::ReadSnapshot { source, .. })
                if source.kind() == io::ErrorKind::NotFound =>
            {
                let history = registry.compare(Comparison::Source {
                    prefix: &prefix,
                    proposed: Proposal::Unwritten,
                })?;
                return Ok(Update::Publish(PendingUpdate {
                    snapshot,
                    canonical: CanonicalSnapshot::try_from(&history)?,
                }));
            }
            Err(error) => return Err(error),
        };
        let expected = registry.compare(Comparison::Source {
            prefix: &prefix,
            proposed: Proposal::Stored(&stored.history),
        })?;
        let canonical = CanonicalSnapshot::try_from(&expected)?;
        match canonical.compare(&stored) {
            Ordering::Equal => Ok(Update::Current),
            Ordering::Less | Ordering::Greater => Ok(Update::Publish(PendingUpdate {
                snapshot,
                canonical,
            })),
        }
    }
}

impl HistoryPlan {
    /// # Errors
    /// Rejects malformed declarations and snapshots before publication.
    pub fn synchronize(self, request: ArchiveRequest<'_>) -> Result<(), HistoryError> {
        match self {
            Self::Update(base) => match request.prepare_update(base.read()?)? {
                Update::Current => Ok(()),
                Update::Publish(update) => update.publish(),
            },
            Self::Check(base) => {
                let prefix = base.read()?;
                let stored = StoredSnapshot::read(request.snapshot)?;
                let history = request.registry.compare(Comparison::Source {
                    prefix: &prefix,
                    proposed: Proposal::Stored(&stored.history),
                })?;
                stored.verify(ExpectedSnapshot {
                    history,
                    destination: request.snapshot,
                })
            }
            Self::CheckRelease { previous } => {
                let previous = Snapshot::read_previous(&previous)?;
                let stored = StoredSnapshot::read(request.snapshot)?;
                let history = request.registry.compare(Comparison::Release {
                    previous: &previous,
                    proposed: &stored.history,
                })?;
                stored.verify(ExpectedSnapshot {
                    history,
                    destination: request.snapshot,
                })
            }
        }
    }
}

impl PendingUpdate<'_> {
    fn publish(self) -> Result<(), HistoryError> {
        let Self {
            snapshot,
            canonical,
        } = self;
        let directory = snapshot
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temporary = NamedTempFile::new_in(directory).map_err(|e| HistoryError::Stage {
            path: snapshot.to_owned(),
            source: e,
        })?;
        canonical
            .stage(&mut temporary)
            .map_err(|e| HistoryError::Stage {
                path: snapshot.to_owned(),
                source: e,
            })?;
        temporary
            .persist(snapshot)
            .map_err(|source| HistoryError::Publish {
                path: snapshot.to_owned(),
                source,
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::RegistryTestError;
    use std::error::Error;

    #[test]
    fn publication_failure_retains_the_persist_and_io_errors() -> Result<(), RegistryTestError> {
        let directory = tempfile::tempdir()?;
        let destination = directory.path().join("occupied");
        fs::create_dir(&destination)?;
        let history =
            Snapshot::read_previous(&Path::new(env!("CARGO_MANIFEST_DIR")).join("history.json"))?;
        let pending = PendingUpdate {
            snapshot: &destination,
            canonical: CanonicalSnapshot::try_from(&history)?,
        };
        assert!(matches!(
            pending.publish(),
            Err(error @ HistoryError::Publish { .. }) if error
                .source()
                .and_then(|cause| cause.downcast_ref::<tempfile::PersistError>())
                .and_then(Error::source)
                .is_some_and(|cause| cause.is::<io::Error>())
        ));
        Ok(())
    }
}
