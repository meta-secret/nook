//! Validate immutable destinations before ranking them. Each ranked row
//! keeps the exact source entry that supplied its archive evidence.
use super::build::{
    BuildCommit, BuildIdentification, CatalogBuild, InvalidBuildCommit, ReleaseActivity,
};
use super::milestones::StableArchive;
use super::{
    Catalog, Entry, InvalidSimpleReleaseTag, Release, SimpleReleaseCatalog, SimpleReleaseMigration,
    SimpleReleaseRow,
};
use crate::{VaultGenerationFormat, VaultGenerationLineage};
use serde::Deserialize;
use serde_json::Value;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::vec;

#[derive(Debug, thiserror::Error)]
pub(super) enum CatalogError {
    #[error("{0}")]
    Tag(#[from] InvalidSimpleReleaseTag),
    #[error("invalid release destination")]
    Destination,
    #[error("invalid release commit")]
    Commit(#[from] InvalidBuildCommit),
    #[error("duplicate release")]
    Duplicate,
}

/// A recognized target is needed for a reader claim, not for navigation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ArchiveFormat {
    Known(VaultGenerationFormat),
    Unverified,
}

#[derive(Clone, Copy)]
pub(super) enum DraftCount {
    Single,
    Indeterminate,
}

pub(super) struct RankedArchive<'a> {
    row: SimpleReleaseRow,
    format: ArchiveFormat,
    entry: &'a Entry,
}

pub(super) struct RankedCatalog<'a> {
    releases: Vec<RankedArchive<'a>>,
}

impl<'a> IntoIterator for RankedCatalog<'a> {
    type Item = RankedArchive<'a>;
    type IntoIter = vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.releases.into_iter()
    }
}

impl<'a> From<&'a RankedArchive<'_>> for &'a SimpleReleaseRow {
    fn from(listing: &'a RankedArchive<'_>) -> Self {
        &listing.row
    }
}

impl From<RankedArchive<'_>> for SimpleReleaseRow {
    fn from(listing: RankedArchive<'_>) -> Self {
        listing.row
    }
}

/// Only a recognized lineage can claim a reader for this exact entry.
pub(super) enum ReaderSource<'a> {
    Identified {
        entry: &'a Entry,
        target: VaultGenerationFormat,
    },
    Unverified,
}

impl<'a> From<&RankedArchive<'a>> for ReaderSource<'a> {
    fn from(listing: &RankedArchive<'a>) -> Self {
        match listing.format {
            ArchiveFormat::Known(target) => Self::Identified {
                entry: listing.entry,
                target,
            },
            ArchiveFormat::Unverified => Self::Unverified,
        }
    }
}

struct VerifiedDestinations<'a> {
    by_version: BTreeMap<Release, RankedArchive<'a>>,
    stable: Vec<StableArchive<'a>>,
}

impl Entry {
    fn format(&self, release: &Release) -> ArchiveFormat {
        use ArchiveFormat::{Known, Unverified};
        let lineage = match &self.vault_format_lineage {
            Value::Null if release.is_baseline() && self.commit == Release::BASELINE_COMMIT => {
                Known(VaultGenerationFormat::Baseline)
            }
            value => match VaultGenerationLineage::deserialize(value) {
                Ok(lineage) => match lineage.verified_target() {
                    Some(target) => Known(target),
                    None => Unverified,
                },
                Err(_) => Unverified,
            },
        };
        match lineage {
            Known(VaultGenerationFormat::Baseline) if self.commit == Release::BASELINE_COMMIT => {
                lineage
            }
            _ if release.is_baseline() => Unverified,
            Known(_) | Unverified => lineage,
        }
    }
}

impl Catalog {
    pub(super) fn validate(
        &self,
        build: &BuildIdentification,
    ) -> Result<RankedCatalog<'_>, CatalogError> {
        let draft_count = match self
            .releases
            .iter()
            .filter(|entry| matches!(entry.publication_pending, Value::Bool(true)))
            .take(2)
            .count()
        {
            1 => DraftCount::Single,
            _ => DraftCount::Indeterminate,
        };
        let mut by_version = BTreeMap::new();
        let mut stable = Vec::new();
        for entry in &self.releases {
            let release = Release::try_from(entry.tag.as_str())?;
            match &entry.path {
                path if path == &release.path() => {}
                _ => return Err(CatalogError::Destination),
            }
            let candidate = CatalogBuild {
                release: &release,
                commit: BuildCommit::try_from(Cow::Borrowed(entry.commit.as_str()))?,
            };
            let format = entry.format(&release);
            let baseline = release.is_baseline()
                && format == ArchiveFormat::Known(VaultGenerationFormat::Baseline);
            if let ReleaseChannel::Stable = release.channel() {
                stable.push(StableArchive {
                    target: format,
                    tag: &entry.tag,
                    publication: entry.publication(draft_count),
                });
            }
            let row = SimpleReleaseRow {
                tag: entry.tag.clone(),
                commit: entry.commit.clone(),
                path: entry.path.clone(),
                active: matches!(build.activity(&candidate), ReleaseActivity::Running),
                latest: false,
                baseline,
                migration: SimpleReleaseMigration::Ordinary,
            };
            let None = by_version.insert(release, RankedArchive { row, format, entry }) else {
                return Err(CatalogError::Duplicate);
            };
        }
        Ok(VerifiedDestinations { by_version, stable }.rank())
    }
}

enum ReleaseChannel {
    Stable,
    Prerelease,
}

impl Release {
    fn channel(&self) -> ReleaseChannel {
        let Self(version) = self;
        match version.pre.as_str() {
            "" => ReleaseChannel::Stable,
            _ => ReleaseChannel::Prerelease,
        }
    }

    fn precedence(&self, other: &Self) -> Ordering {
        let Self(left) = self;
        let Self(right) = other;
        left.cmp_precedence(right)
    }
}

impl<'a> VerifiedDestinations<'a> {
    fn rank(self) -> RankedCatalog<'a> {
        let mut migrations = StableArchive::first_migrations(&self.stable);
        // SemVer sorts the archive. A metadata-only difference cannot identify
        // a unique latest release, and publication time alone chooses milestones.
        let mut versions = self.by_version.keys().rev();
        let unique_max = match (versions.next(), versions.next()) {
            (Some(first), Some(second)) => first.precedence(second).is_gt(),
            _ => true,
        };
        let mut releases: Vec<_> = self.by_version.into_values().rev().collect();
        if let Some(first) = releases.first_mut() {
            first.row.latest = unique_max;
        }
        for listing in &mut releases {
            if let Some(migration) = migrations.remove(listing.entry.tag.as_str()) {
                listing.row.migration = migration;
            }
        }
        RankedCatalog { releases }
    }
}

impl From<RankedCatalog<'_>> for SimpleReleaseCatalog {
    fn from(catalog: RankedCatalog<'_>) -> Self {
        let releases: Vec<_> = catalog.into_iter().map(SimpleReleaseRow::from).collect();
        let milestones = releases
            .iter()
            .filter(|row| {
                row.baseline
                    || row.latest
                    || matches!(row.migration, SimpleReleaseMigration::Boundary { .. })
            })
            .cloned()
            .collect();
        Self::Available {
            releases,
            milestones,
        }
    }
}
