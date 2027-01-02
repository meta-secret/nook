//! Per-copy navigation choices. A migration link only requests a fresh check
//! by the destination build. It is never authority to admit or write a vault.
use super::review::{CopyReview, ReaderCatalog, ReaderVerdict};
use super::{
    SimpleCompatibilityReport, SimpleCompatibilityStatus, SimpleKeyringHeader,
    SimpleKeyringStorage, SimpleLocalContents, SimpleLocalInventory, SimpleLocalState,
    SimpleVaultStorage,
};
use crate::VaultGenerationFormat;
use crate::simple_release::{
    BuildDocument, BuildIdentification, SimpleReleaseBuild, SimpleReleaseRow,
};
use semver::Version;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimpleMigrationTarget {
    Available { version: String },
    Unavailable,
}

#[derive(Clone, Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct SimpleCompatibilityRow {
    pub tag: String,
    pub commit: String,
    pub path: String,
    pub status: SimpleCompatibilityStatus,
    pub migration_target: SimpleMigrationTarget,
    pub baseline_reader: bool,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimpleDirectReader {
    Available { release: SimpleCompatibilityRow },
    NoVerifiedMatch,
    CatalogUnavailable,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimpleLatestReader {
    Available { release: SimpleCompatibilityRow },
    Unavailable,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind")]
pub enum SimpleMigrationChoice {
    Archive {
        release: SimpleCompatibilityRow,
    },
    Current {
        #[tsify(type = "string")]
        version: Version,
    },
    Unavailable,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct SimpleReleaseGuidance {
    pub direct_reader: SimpleDirectReader,
    pub latest: SimpleLatestReader,
    pub migration: SimpleMigrationChoice,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct SimpleCompatibilityGroup {
    pub guidance: SimpleReleaseGuidance,
    pub vault_storage: SimpleVaultStorage,
    pub keyring_storage: SimpleKeyringStorage,
    pub format: VaultGenerationFormat,
    pub state: SimpleLocalState,
    pub contents: SimpleLocalContents,
    pub keyring: SimpleKeyringHeader,
    pub releases: Vec<SimpleCompatibilityRow>,
}

/// The browser supplies the document stamp and mount, never a trusted identity.
#[derive(Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct SimpleStartupCompatibility {
    pub(super) catalog_text: String,
    pub(super) inventory: SimpleLocalInventory,
    pub(super) build_json: String,
    pub(super) mount: String,
}

impl From<SimpleStartupCompatibility> for SimpleCompatibilityReport {
    fn from(request: SimpleStartupCompatibility) -> Self {
        let build = BuildIdentification::from(BuildDocument {
            build_json: &request.build_json,
            mount: &request.mount,
        });
        Self::check(SimpleCompatibilityCheck {
            catalog_text: &request.catalog_text,
            inventory: request.inventory,
            context: SimpleCompatibilityContext::FailedStartup(SimpleFailedStartup {
                build,
                mount: request.mount,
            }),
        })
    }
}

/// The release catalog remains untrusted JSON until the report validates it.
pub struct SimpleCompatibilityCheck<'a> {
    pub catalog_text: &'a str,
    pub inventory: SimpleLocalInventory,
    pub context: SimpleCompatibilityContext,
}

pub enum SimpleCompatibilityContext {
    Archives,
    Simple(VaultGenerationFormat),
    FailedStartup(SimpleFailedStartup),
}

/// Only the startup request can pair a validated build with the mount it was read from.
pub struct SimpleFailedStartup {
    build: BuildIdentification,
    mount: String,
}

#[derive(PartialEq, Eq)]
pub(super) enum ArchiveDestination {
    FailedBuild,
    Candidate,
}

impl<'a> From<&'a SimpleCompatibilityContext> for &'a SimpleReleaseBuild {
    fn from(context: &'a SimpleCompatibilityContext) -> Self {
        let identification: &BuildIdentification = context.into();
        identification.into()
    }
}

impl<'a> From<&'a SimpleCompatibilityContext> for &'a BuildIdentification {
    fn from(context: &'a SimpleCompatibilityContext) -> Self {
        match context {
            SimpleCompatibilityContext::FailedStartup(startup) => &startup.build,
            SimpleCompatibilityContext::Archives | SimpleCompatibilityContext::Simple(_) => {
                &BuildIdentification::NotRequested
            }
        }
    }
}

impl SimpleCompatibilityContext {
    pub(super) fn destination(&self, row: &SimpleReleaseRow) -> ArchiveDestination {
        match self {
            // The active tag may also be served at the root. A pinned mount
            // still identifies the failed path when its stamp is unreadable.
            Self::FailedStartup(startup)
                if row.active
                    || startup.mount.starts_with(&row.path)
                    || startup.mount == row.path.trim_end_matches('/') =>
            {
                ArchiveDestination::FailedBuild
            }
            Self::Archives | Self::Simple(_) | Self::FailedStartup(_) => {
                ArchiveDestination::Candidate
            }
        }
    }
}

impl ReaderVerdict {
    // Only the wire projection splits migration status from its destination.
    fn project(&self, row: &SimpleReleaseRow) -> SimpleCompatibilityRow {
        let status = match self {
            Self::Direct => SimpleCompatibilityStatus::Direct,
            Self::Migration(_) => SimpleCompatibilityStatus::Migration,
            Self::Incompatible => SimpleCompatibilityStatus::Incompatible,
            Self::Unknown => SimpleCompatibilityStatus::Unknown,
        };
        let migration_target = match self {
            Self::Migration(target) => SimpleMigrationTarget::Available {
                version: Version::from(*target).to_string(),
            },
            Self::Direct | Self::Incompatible | Self::Unknown => SimpleMigrationTarget::Unavailable,
        };
        SimpleCompatibilityRow {
            tag: row.tag.clone(),
            path: row.path.clone(),
            commit: row.commit.clone(),
            status,
            baseline_reader: row.baseline && matches!(self, Self::Direct),
            migration_target,
        }
    }
}

impl CopyReview<'_> {
    fn local_migration(&self, context: &SimpleCompatibilityContext) -> SimpleMigrationChoice {
        let SimpleCompatibilityContext::Simple(format) = context else {
            return SimpleMigrationChoice::Unavailable;
        };
        match self.compiled(*format) {
            ReaderVerdict::Migration(target) => SimpleMigrationChoice::Current {
                version: Version::from(target),
            },
            ReaderVerdict::Direct | ReaderVerdict::Incompatible | ReaderVerdict::Unknown => {
                SimpleMigrationChoice::Unavailable
            }
        }
    }

    pub(super) fn group(self, sources: &GuidanceSources<'_>) -> SimpleCompatibilityGroup {
        // Archive ranking is descending. Choose the first eligible reader for
        // each action independently, without joining on a second row index.
        let mut releases = Vec::new();
        let mut latest = SimpleLatestReader::Unavailable;
        let mut migration = SimpleMigrationChoice::Unavailable;
        let mut direct_reader = match sources.readers {
            ReaderCatalog::Unavailable => SimpleDirectReader::CatalogUnavailable,
            ReaderCatalog::Reviewed(_) => SimpleDirectReader::NoVerifiedMatch,
        };
        for reader in sources.readers {
            let verdict = reader.assess(&self);
            let row: &SimpleReleaseRow = reader.into();
            let release = verdict.project(row);
            match verdict {
                ReaderVerdict::Direct
                    if matches!(direct_reader, SimpleDirectReader::NoVerifiedMatch) =>
                {
                    direct_reader = SimpleDirectReader::Available {
                        release: release.clone(),
                    }
                }
                ReaderVerdict::Migration(_)
                    if matches!(migration, SimpleMigrationChoice::Unavailable) =>
                {
                    migration = SimpleMigrationChoice::Archive {
                        release: release.clone(),
                    }
                }
                ReaderVerdict::Direct
                | ReaderVerdict::Migration(_)
                | ReaderVerdict::Incompatible
                | ReaderVerdict::Unknown => {}
            }
            if let SimpleReleaseRow { latest: true, .. } = row {
                latest = SimpleLatestReader::Available {
                    release: release.clone(),
                };
            }
            releases.push(release);
        }
        if let SimpleMigrationChoice::Unavailable = migration {
            migration = self.local_migration(sources.context);
        }
        let generation = self.generation;
        SimpleCompatibilityGroup {
            guidance: SimpleReleaseGuidance {
                direct_reader,
                latest,
                migration,
            },
            vault_storage: generation.contents.vault_storage(generation.format),
            keyring_storage: generation.keyring.storage(generation.keyring_evidence),
            format: generation.format,
            state: generation.state,
            contents: generation.contents,
            keyring: generation.keyring,
            releases,
        }
    }
}

pub(super) struct GuidanceSources<'a> {
    pub(super) readers: &'a ReaderCatalog,
    pub(super) context: &'a SimpleCompatibilityContext,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VaultGenerationFormatV1::{Baseline, Isolated};
    use crate::simple_release::compatibility::{
        SimpleKeyringEvidence, SimpleLocalGeneration, SimpleLocalMigration,
    };

    impl SimpleLocalGeneration {
        fn original(migration: SimpleLocalMigration) -> Self {
            Self {
                format: Baseline,
                state: SimpleLocalState::Active,
                contents: SimpleLocalContents::VaultAndKeyring,
                keyring: SimpleKeyringHeader::PasskeyV1,
                keyring_evidence: SimpleKeyringEvidence::Unchecked,
                migration,
            }
        }

        fn destination(state: SimpleLocalState) -> Self {
            Self {
                format: Isolated,
                state,
                contents: SimpleLocalContents::None,
                keyring: SimpleKeyringHeader::Absent,
                keyring_evidence: SimpleKeyringEvidence::Absent,
                migration: SimpleLocalMigration::Unknown,
            }
        }
    }

    #[test]
    fn only_a_capable_simple_app_can_offer_its_own_gate_without_an_archive() {
        let inventory = SimpleLocalInventory::Observed {
            generations: vec![
                SimpleLocalGeneration::original(SimpleLocalMigration::NoKnownBlocker),
                SimpleLocalGeneration::destination(SimpleLocalState::Missing),
            ],
        };
        let report = SimpleCompatibilityReport::check(SimpleCompatibilityCheck {
            catalog_text: "",
            inventory: inventory.clone(),
            context: SimpleCompatibilityContext::Simple(Isolated),
        });
        let [group] = report.groups.as_slice() else {
            panic!("expected a single source")
        };
        assert!(matches!(
            group.guidance.direct_reader,
            SimpleDirectReader::CatalogUnavailable
        ));
        assert!(matches!(&group.guidance.migration,
            SimpleMigrationChoice::Current { version } if *version == Version::from(Isolated)));
        for context in [
            SimpleCompatibilityContext::Simple(Baseline),
            SimpleCompatibilityContext::Archives,
            SimpleCompatibilityContext::FailedStartup(SimpleFailedStartup {
                build: BuildIdentification::from(BuildDocument {
                    build_json: "",
                    mount: "/",
                }),
                mount: "/".into(),
            }),
        ] {
            let report = SimpleCompatibilityReport::check(SimpleCompatibilityCheck {
                catalog_text: "",
                inventory: inventory.clone(),
                context,
            });
            let [group] = report.groups.as_slice() else {
                panic!("expected the same source")
            };
            assert!(matches!(
                group.guidance.migration,
                SimpleMigrationChoice::Unavailable
            ));
        }
    }

    #[test]
    fn current_build_never_bypasses_unknown_blocked_or_occupied_evidence() {
        let source = SimpleLocalGeneration::original(SimpleLocalMigration::NoKnownBlocker);
        let missing = SimpleLocalGeneration::destination(SimpleLocalState::Missing);
        for generations in [
            vec![
                SimpleLocalGeneration::original(SimpleLocalMigration::Unknown),
                missing.clone(),
            ],
            vec![
                SimpleLocalGeneration::original(SimpleLocalMigration::Blocked),
                missing,
            ],
            vec![source.clone()],
            vec![
                source.clone(),
                SimpleLocalGeneration::destination(SimpleLocalState::Staged),
            ],
            vec![
                source.clone(),
                SimpleLocalGeneration::destination(SimpleLocalState::Active),
            ],
            vec![
                source,
                SimpleLocalGeneration::destination(SimpleLocalState::Unknown),
            ],
        ] {
            let report = SimpleCompatibilityReport::check(SimpleCompatibilityCheck {
                catalog_text: "",
                inventory: SimpleLocalInventory::Observed { generations },
                context: SimpleCompatibilityContext::Simple(Isolated),
            });
            assert!(!report.groups.is_empty());
            assert!(report.groups.iter().all(|group| matches!(
                group.guidance.migration,
                SimpleMigrationChoice::Unavailable
            )));
        }
    }
}
