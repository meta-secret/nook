//! Per-copy navigation choices. A migration link only requests a fresh check
//! by the destination build. It is never authority to admit or write a vault.
use super::{
    SimpleCompatibilityReport, SimpleCompatibilityStatus, SimpleKeyringHeader,
    SimpleKeyringStorage, SimpleLocalContents, SimpleLocalGeneration, SimpleLocalInventory,
    SimpleLocalState, SimpleReleaseCapabilities, SimpleVaultStorage,
};
use crate::VaultGenerationFormat;
use crate::simple_release::{BuildDocument, SimpleReleaseBuild, SimpleReleaseRow};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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
        let build = SimpleReleaseBuild::from(BuildDocument {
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
    build: SimpleReleaseBuild,
    mount: String,
}

#[derive(PartialEq, Eq)]
pub(super) enum ArchiveDestination {
    FailedBuild,
    Candidate,
}

impl<'a> From<&'a SimpleCompatibilityContext> for &'a SimpleReleaseBuild {
    fn from(context: &'a SimpleCompatibilityContext) -> Self {
        match context {
            SimpleCompatibilityContext::FailedStartup(startup) => &startup.build,
            SimpleCompatibilityContext::Archives | SimpleCompatibilityContext::Simple(_) => {
                &SimpleReleaseBuild::Unknown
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

pub(super) struct CopyCandidates<'a> {
    pub rows: Vec<SimpleCompatibilityRow>,
    pub context: &'a SimpleCompatibilityContext,
    pub generation: &'a SimpleLocalGeneration,
    pub observed: &'a BTreeMap<VaultGenerationFormat, SimpleLocalGeneration>,
    pub latest: SimpleLatestReader,
}

impl CopyCandidates<'_> {
    fn migration(&self) -> SimpleMigrationChoice {
        if let Some(release) = self
            .rows
            .iter()
            .find(|row| row.status == SimpleCompatibilityStatus::Migration)
        {
            return SimpleMigrationChoice::Archive {
                release: release.clone(),
            };
        }
        let format = match self.context {
            SimpleCompatibilityContext::Simple(format) => *format,
            SimpleCompatibilityContext::Archives | SimpleCompatibilityContext::FailedStartup(_) => {
                return SimpleMigrationChoice::Unavailable;
            }
        };
        let reader = SimpleReleaseCapabilities::from(format);
        match self.generation.classify(Some(&reader), self.observed) {
            SimpleCompatibilityStatus::Migration => SimpleMigrationChoice::Current {
                version: format.schema_version(),
            },
            SimpleCompatibilityStatus::Direct
            | SimpleCompatibilityStatus::Incompatible
            | SimpleCompatibilityStatus::Unknown => SimpleMigrationChoice::Unavailable,
        }
    }
}

impl SimpleCompatibilityReport {
    pub(super) fn group(&self, candidates: CopyCandidates<'_>) -> SimpleCompatibilityGroup {
        // Catalog validation supplies descending SemVer order for both independent choices.
        let direct_reader = match candidates
            .rows
            .iter()
            .find(|row| row.status == SimpleCompatibilityStatus::Direct)
        {
            Some(release) => SimpleDirectReader::Available {
                release: release.clone(),
            },
            None if self.catalog_available => SimpleDirectReader::NoVerifiedMatch,
            None => SimpleDirectReader::CatalogUnavailable,
        };
        let generation = candidates.generation;
        SimpleCompatibilityGroup {
            guidance: SimpleReleaseGuidance {
                direct_reader,
                migration: candidates.migration(),
                latest: candidates.latest,
            },
            vault_storage: generation.contents.vault_storage(generation.format),
            keyring_storage: generation.keyring.storage(generation.keyring_evidence),
            format: generation.format,
            state: generation.state,
            contents: generation.contents,
            keyring: generation.keyring,
            releases: candidates.rows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VaultGenerationFormatV1::{Baseline, Isolated};
    use crate::simple_release::compatibility::{SimpleKeyringEvidence, SimpleLocalMigration};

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
            SimpleMigrationChoice::Current { version } if *version == Isolated.schema_version()));
        for context in [
            SimpleCompatibilityContext::Simple(Baseline),
            SimpleCompatibilityContext::Archives,
            SimpleCompatibilityContext::FailedStartup(SimpleFailedStartup {
                build: SimpleReleaseBuild::Unknown,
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
