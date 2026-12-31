//! Match a verified archive to structural evidence from one physical local copy.
//! The observer never authenticates a vault or opens a wrapped key.
mod guidance;
mod storage;
use guidance::{ArchiveDestination, CopyCandidates};
pub use guidance::{
    SimpleCompatibilityCheck, SimpleCompatibilityContext, SimpleCompatibilityGroup,
    SimpleCompatibilityRow, SimpleDirectReader, SimpleLatestReader, SimpleMigrationChoice,
    SimpleMigrationTarget, SimpleReleaseGuidance, SimpleStartupCompatibility,
};
pub use storage::{
    KeyringEnvelopeVersion, SimpleKeyringEvidence, SimpleKeyringHeader, SimpleKeyringSchema,
    SimpleKeyringStorage, SimpleLocalContents, SimpleLocalGeneration, SimpleLocalMigration,
    SimpleLocalState, SimpleVaultStorage,
};

use super::{Catalog, Release, SimpleReleaseCatalog, SimpleReleaseRow};
use crate::{LOCAL_KEY_STORE_VERSION, VaultGenerationFormat, VaultGenerationLineage};
use nook_app_common::Versioned;
use nook_auth2::LocalKeyStoreV2;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tsify::Tsify;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum SimpleLocalInventory {
    Observed {
        generations: Vec<SimpleLocalGeneration>,
    },
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleCompatibilityStatus {
    Direct,
    Migration,
    Incompatible,
    Unknown,
}

/// Each archived profile names the keyring envelopes that build can read.
/// Inner payloads, cryptographic credentials and sealer fingerprints are outside its scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
enum HeaderProfile {
    #[serde(rename = "simple-browser-keyring-v1")]
    BrowserKeyringV1,
    #[serde(rename = "simple-browser-keyring-v2")]
    BrowserKeyringV2,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SimpleReleaseCapabilities {
    schema_version: u8,
    direct: VaultGenerationFormat,
    migration_sources: Vec<VaultGenerationFormat>,
    reader_profile: HeaderProfile,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublishedEvidence<'a> {
    tag: &'a str,
    commit: &'a str,
    path: &'a str,
    source_sha256: &'a str,
}

#[derive(Deserialize)]
struct HistoricalReader {
    tag: String,
    commit: String,
    path: String,
    sources: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoricalReaders {
    vault_capabilities: SimpleReleaseCapabilities,
    readers: Vec<HistoricalReader>,
}

impl HistoricalReaders {
    fn corroborates(&self, entry: &super::Entry, profile: &SimpleReleaseCapabilities) -> bool {
        let Some(digest) = entry.source_sha256.as_str() else {
            return false;
        };
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return false;
        }
        let measured =
            PublishedEvidence::deserialize(&entry.vault_capability_evidence).is_ok_and(|proof| {
                proof.tag == entry.tag
                    && proof.commit == entry.commit
                    && proof.path == entry.path
                    && proof.source_sha256 == digest
            });
        if !entry.vault_capability_evidence.is_null() && !measured {
            return false;
        }
        // Original binaries predate the embedded capability report. Their measured identity
        // is pinned independently of the mutable index. Their digests cannot label new tags.
        if let Some(original) = self
            .readers
            .iter()
            .find(|record| record.tag == entry.tag || record.sources.iter().any(|s| s == digest))
        {
            return original.tag == entry.tag
                && original.commit == entry.commit
                && original.path == entry.path
                && original.sources.iter().any(|s| s == digest)
                && self.vault_capabilities == *profile;
        }
        measured
    }
}

impl HeaderProfile {
    fn capabilities(self, direct: VaultGenerationFormat) -> SimpleReleaseCapabilities {
        // These are the entry points of the actual browser storage adapter. Adding a new
        // writer requires an explicit decision about its direct reader and migration sources.
        let declared_sources: &[VaultGenerationFormat] = match direct {
            VaultGenerationFormat::Baseline => &[],
            VaultGenerationFormat::Isolated => &[VaultGenerationFormat::Baseline],
        };
        let migration_sources = declared_sources
            .iter()
            .copied()
            .filter(|source| source.migration_to(direct).is_ok())
            .collect();
        SimpleReleaseCapabilities {
            schema_version: 1,
            direct,
            migration_sources,
            reader_profile: self,
        }
    }
}

impl From<VaultGenerationFormat> for SimpleReleaseCapabilities {
    fn from(direct: VaultGenerationFormat) -> Self {
        const {
            let current = LOCAL_KEY_STORE_VERSION;
            assert!(matches!(current, LocalKeyStoreV2::VERSION));
        };
        HeaderProfile::BrowserKeyringV2.capabilities(direct)
    }
}

impl SimpleReleaseCapabilities {
    fn read(
        entry: &super::Entry,
        row: &SimpleReleaseRow,
        historical: &HistoricalReaders,
    ) -> Option<Self> {
        let baseline = Release::try_from(row.tag.as_str()).ok()?.is_baseline();
        if baseline && (row.commit != Release::BASELINE_COMMIT || !row.baseline) {
            return None;
        }
        let profile: Self = serde_json::from_value(entry.vault_capabilities.clone()).ok()?;
        if !historical.corroborates(entry, &profile) {
            return None;
        }
        let target = if row.baseline && entry.vault_format_lineage.is_null() {
            VaultGenerationFormat::Baseline
        } else {
            serde_json::from_value::<VaultGenerationLineage>(entry.vault_format_lineage.clone())
                .ok()?
                .verified_target()?
        };
        // This model only interprets fully understood reader profiles with known reachable edges.
        (profile == profile.reader_profile.capabilities(target)).then_some(profile)
    }
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct SimpleCompatibilityReport {
    pub groups: Vec<SimpleCompatibilityGroup>,
    pub inventory_complete: bool,
    pub catalog_available: bool,
}

impl SimpleLocalGeneration {
    fn has_observation(&self) -> bool {
        match self.state {
            SimpleLocalState::Staged | SimpleLocalState::Unknown => true,
            _ => {
                self.contents != SimpleLocalContents::None
                    || self.keyring != SimpleKeyringHeader::Absent
            }
        }
    }

    fn visibly_empty(&self) -> bool {
        matches!(
            self.state,
            SimpleLocalState::Missing | SimpleLocalState::Empty | SimpleLocalState::Retired
        ) && self.contents == SimpleLocalContents::None
            && self.keyring == SimpleKeyringHeader::Absent
    }

    fn classify(
        &self,
        reader: Option<&SimpleReleaseCapabilities>,
        all: &BTreeMap<VaultGenerationFormat, Self>,
    ) -> SimpleCompatibilityStatus {
        use SimpleCompatibilityStatus as Status;
        let Some(reader) = reader else {
            return Status::Unknown;
        };
        if !matches!(
            self.state,
            SimpleLocalState::Active | SimpleLocalState::Retained
        ) {
            return Status::Unknown;
        }
        match self.contents {
            SimpleLocalContents::Vault => {
                let SimpleKeyringHeader::Absent = self.keyring else {
                    return Status::Unknown;
                };
            }
            SimpleLocalContents::Keyring | SimpleLocalContents::VaultAndKeyring => {
                if let Err(status) = self.keyring.check_reader(self.format, reader) {
                    return status;
                }
            }
            SimpleLocalContents::Other
            | SimpleLocalContents::None
            | SimpleLocalContents::Unknown => return Status::Unknown,
        }
        if self.format == reader.direct {
            return Status::Direct;
        }
        if !reader.migration_sources.contains(&self.format) {
            return Status::Incompatible;
        }
        // The reader opens its native destination first. Migration selects the newest live
        // predecessor, so every intervening namespace must also be demonstrably unused.
        let lineage = reader.direct.lineage();
        for format in lineage
            .formats()
            .iter()
            .rev()
            .take_while(|format| **format != self.format)
        {
            let Some(peer) = all.get(format) else {
                return Status::Unknown;
            };
            match peer.state {
                SimpleLocalState::Active | SimpleLocalState::Retained => {
                    return Status::Incompatible;
                }
                SimpleLocalState::Retired if peer.visibly_empty() => return Status::Incompatible,
                SimpleLocalState::Missing | SimpleLocalState::Empty if peer.visibly_empty() => {}
                _ => return Status::Unknown,
            }
        }
        if self.state == SimpleLocalState::Retained
            || self.migration != SimpleLocalMigration::NoKnownBlocker
        {
            return Status::Unknown;
        }
        Status::Migration
    }
}

impl SimpleCompatibilityReport {
    #[must_use]
    pub fn read(catalog_json: &str, inventory: SimpleLocalInventory) -> Self {
        Self::check(SimpleCompatibilityCheck {
            catalog_text: catalog_json,
            inventory,
            context: SimpleCompatibilityContext::Archives,
        })
    }

    #[must_use]
    pub fn check(check: SimpleCompatibilityCheck<'_>) -> Self {
        let catalog = serde_json::from_str::<Catalog>(check.catalog_text).ok();
        let releases = catalog.as_ref().and_then(|c| {
            let historical: HistoricalReaders =
                serde_json::from_str(include_str!("historical-readers.json")).ok()?;
            let SimpleReleaseCatalog::Available { releases, .. } =
                c.validate((&check.context).into())?
            else {
                return None;
            };
            let entries: BTreeMap<_, _> = c
                .releases
                .iter()
                .map(|entry| (entry.tag.as_str(), entry))
                .collect();
            Some(
                releases
                    .into_iter()
                    .filter(|row| check.context.destination(row) == ArchiveDestination::Candidate)
                    .map(|row| {
                        let reader = entries
                            .get(row.tag.as_str())
                            .and_then(|e| SimpleReleaseCapabilities::read(e, &row, &historical));
                        (row, reader)
                    })
                    .collect::<Vec<_>>(),
            )
        });
        let mut report = Self {
            groups: Vec::new(),
            inventory_complete: false,
            catalog_available: releases.is_some(),
        };
        let SimpleLocalInventory::Observed { generations } = check.inventory else {
            return report;
        };
        let mut observed = BTreeMap::new();
        for g in generations {
            if observed.insert(g.format, g).is_some() {
                return report;
            }
        }
        report.inventory_complete = VaultGenerationFormat::known_formats().iter().all(|f| {
            observed.get(f).is_some_and(|g| {
                g.state != SimpleLocalState::Unknown
                    && g.contents != SimpleLocalContents::Unknown
                    && g.keyring != SimpleKeyringHeader::Unknown
            })
        });
        for generation in observed.values().filter(|g| g.has_observation()) {
            let rows: Vec<_> = releases
                .iter()
                .flatten()
                .map(|(row, reader)| {
                    let status = generation.classify(reader.as_ref(), &observed);
                    SimpleCompatibilityRow {
                        tag: row.tag.clone(),
                        commit: row.commit.clone(),
                        path: row.path.clone(),
                        migration_target: match (status, reader) {
                            (SimpleCompatibilityStatus::Migration, Some(reader)) => {
                                SimpleMigrationTarget::Available {
                                    version: Version::from(reader.direct).to_string(),
                                }
                            }
                            _ => SimpleMigrationTarget::Unavailable,
                        },
                        baseline_reader: row.baseline
                            && status == SimpleCompatibilityStatus::Direct,
                        status,
                    }
                })
                .collect();
            let latest = releases
                .iter()
                .flatten()
                .zip(&rows)
                .find(|((row, _), _)| row.latest)
                .map_or(SimpleLatestReader::Unavailable, |(_, release)| {
                    SimpleLatestReader::Available {
                        release: release.clone(),
                    }
                });
            let group = report.group(CopyCandidates {
                rows,
                context: &check.context,
                generation,
                observed: &observed,
                latest,
            });
            report.groups.push(group);
        }
        // The initial selection should show an observed active copy before a retained predecessor.
        // Stable ordering leaves equally active, independently writable copies distinct.
        report
            .groups
            .sort_by_key(|group| group.state != SimpleLocalState::Active);
        report
    }
}

/// Values for comparisons in the TypeScript view come from the actual Rust discriminants.
#[derive(Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct SimpleCompatibilityKinds {
    direct: SimpleCompatibilityStatus,
    migration: SimpleCompatibilityStatus,
    incompatible: SimpleCompatibilityStatus,
    unknown: SimpleCompatibilityStatus,
    baseline: VaultGenerationFormat,
    isolated: VaultGenerationFormat,
    active: SimpleLocalState,
    retained: SimpleLocalState,
    staged: SimpleLocalState,
    unknown_state: SimpleLocalState,
    vault: SimpleLocalContents,
    keyring: SimpleLocalContents,
    vault_and_keyring: SimpleLocalContents,
}
impl Default for SimpleCompatibilityKinds {
    fn default() -> Self {
        Self {
            direct: SimpleCompatibilityStatus::Direct,
            migration: SimpleCompatibilityStatus::Migration,
            incompatible: SimpleCompatibilityStatus::Incompatible,
            unknown: SimpleCompatibilityStatus::Unknown,
            baseline: VaultGenerationFormat::Baseline,
            isolated: VaultGenerationFormat::Isolated,
            active: SimpleLocalState::Active,
            retained: SimpleLocalState::Retained,
            staged: SimpleLocalState::Staged,
            unknown_state: SimpleLocalState::Unknown,
            vault: SimpleLocalContents::Vault,
            keyring: SimpleLocalContents::Keyring,
            vault_and_keyring: SimpleLocalContents::VaultAndKeyring,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VaultGenerationFormatV1::{Baseline, Isolated};
    use SimpleCompatibilityStatus::{Direct, Incompatible, Migration, Unknown};
    use nook_app_common::ObjectVersion;
    use serde_json::{Value, json};

    fn copy(
        format: VaultGenerationFormat,
        state: SimpleLocalState,
        contents: SimpleLocalContents,
        keyring: SimpleKeyringHeader,
    ) -> SimpleLocalGeneration {
        SimpleLocalGeneration {
            keyring_evidence: SimpleKeyringEvidence::Absent,
            migration: SimpleLocalMigration::NoKnownBlocker,
            format,
            state,
            contents,
            keyring,
        }
    }
    fn vault(format: VaultGenerationFormat) -> SimpleLocalGeneration {
        copy(
            format,
            SimpleLocalState::Active,
            SimpleLocalContents::Vault,
            SimpleKeyringHeader::Absent,
        )
    }
    fn protected(format: VaultGenerationFormat) -> SimpleLocalGeneration {
        SimpleLocalGeneration {
            contents: SimpleLocalContents::VaultAndKeyring,
            keyring: SimpleKeyringHeader::V2,
            ..vault(format)
        }
    }
    fn absent(format: VaultGenerationFormat) -> SimpleLocalGeneration {
        copy(
            format,
            SimpleLocalState::Missing,
            SimpleLocalContents::None,
            SimpleKeyringHeader::Absent,
        )
    }
    fn entry(tag: &str, format: VaultGenerationFormat) -> Value {
        let original = tag == "v3.0.1";
        let commit = if original {
            Release::BASELINE_COMMIT
        } else {
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        };
        let path = if original {
            "/simple/".to_owned()
        } else {
            format!("/releases/{tag}/")
        };
        let digest = if original {
            "6d9107e9be5fe8cc4b08e7b5f64d64ff93c7fde7e351ac9c976849ded5910157".to_owned()
        } else {
            "aa".repeat(32)
        };
        let proof = json!({"tag":tag,"commit":commit,"path":path,"sourceSha256":digest});
        let capabilities = match tag {
            "v3.0.1" | "v3.1.0" => HeaderProfile::BrowserKeyringV1.capabilities(format),
            _ => SimpleReleaseCapabilities::from(format),
        };
        json!({"tag":tag,"commit":commit,"path":path,"sourceSha256":digest, "vaultCapabilityEvidence":if original{Value::Null}else{proof},
        "vaultFormatLineage":format.lineage(),"vaultCapabilities":capabilities})
    }
    fn report(
        entries: &[Value],
        generations: Vec<SimpleLocalGeneration>,
    ) -> SimpleCompatibilityReport {
        SimpleCompatibilityReport::read(
            &json!({"releases":entries}).to_string(),
            SimpleLocalInventory::Observed { generations },
        )
    }
    fn rows(
        report: &SimpleCompatibilityReport,
        format: VaultGenerationFormat,
    ) -> impl Iterator<Item = &SimpleCompatibilityRow> {
        report
            .groups
            .iter()
            .filter(move |g| g.format == format)
            .flat_map(|g| &g.releases)
    }

    fn statuses(
        report: &SimpleCompatibilityReport,
        format: VaultGenerationFormat,
    ) -> Vec<SimpleCompatibilityStatus> {
        rows(report, format).map(|r| r.status).collect()
    }
    #[test]
    fn guidance_uses_newest_verified_direct_reader_and_independent_latest_status() {
        let entries = [
            entry("v3.0.1", Baseline),
            entry("v4.0.0", Isolated),
            entry("v3.7.0", Baseline),
        ];
        let checked = report(&entries, vec![vault(Baseline), absent(Isolated)]);
        let [group] = checked.groups.as_slice() else {
            panic!("expected the original copy")
        };
        let SimpleDirectReader::Available { release: direct } = &group.guidance.direct_reader
        else {
            panic!("expected a direct reader")
        };
        assert_eq!(direct.tag, "v3.7.0");
        let SimpleLatestReader::Available { release: latest } = &group.guidance.latest else {
            panic!("expected the catalog latest")
        };
        assert_eq!(latest.tag, "v4.0.0");
        assert_eq!(latest.status, Migration);
    }

    #[test]
    fn passkey_copy_has_distinct_reader_and_upgrade_even_when_latest_is_incompatible()
    -> serde_json::Result<()> {
        #[derive(Serialize)]
        struct Archive {
            releases: [Value; 4],
        }
        #[derive(Serialize)]
        struct Tagged {
            tag: &'static str,
            version: &'static str,
            commit: &'static str,
        }
        let catalog = serde_json::to_string(&Archive {
            releases: [
                entry("v3.0.1", Baseline),
                entry("v4.0.0", Isolated),
                entry("v4.1.0", Isolated),
                entry("v5.0.0", Baseline),
            ],
        })?;
        let source = SimpleLocalGeneration {
            keyring: SimpleKeyringHeader::PasskeyV1,
            ..protected(Baseline)
        };
        let inventory = SimpleLocalInventory::Observed {
            generations: vec![source, absent(Isolated)],
        };
        let checked = SimpleCompatibilityReport::check(SimpleCompatibilityCheck {
            catalog_text: &catalog,
            inventory: inventory.clone(),
            context: SimpleCompatibilityContext::Simple(Isolated),
        });
        let [group] = checked.groups.as_slice() else {
            panic!("expected one source copy")
        };
        assert!(matches!(&group.guidance.direct_reader,
            SimpleDirectReader::Available { release } if release.tag == "v3.0.1"));
        assert!(matches!(&group.guidance.latest,
            SimpleLatestReader::Available { release } if release.status == Incompatible));
        assert!(matches!(&group.guidance.migration,
            SimpleMigrationChoice::Archive { release } if release.tag == "v4.1.0"));

        let root = SimpleCompatibilityReport::from(SimpleStartupCompatibility {
            catalog_text: catalog.clone(),
            inventory: inventory.clone(),
            build_json: serde_json::to_string(&Tagged {
                tag: "v3.0.1",
                version: "3.0.1",
                commit: Release::BASELINE_COMMIT,
            })?,
            mount: "/".into(),
        });
        let [group] = root.groups.as_slice() else {
            panic!("expected the same copy at the root")
        };
        assert!(matches!(
            group.guidance.direct_reader,
            SimpleDirectReader::NoVerifiedMatch
        ));

        // A failed pinned build must be excluded even when its document stamp is absent.
        let recovery = SimpleCompatibilityReport::from(SimpleStartupCompatibility {
            catalog_text: catalog,
            inventory,
            build_json: String::new(),
            mount: "/releases/v4.1.0/ru/".into(),
        });
        let [group] = recovery.groups.as_slice() else {
            panic!("expected the same source copy")
        };
        assert!(matches!(&group.guidance.migration,
            SimpleMigrationChoice::Archive { release } if release.tag == "v4.0.0"));
        Ok(())
    }

    #[test]
    fn guidance_distinguishes_no_matching_reader_missing_catalog_and_empty_device() {
        let checked = report(
            &[entry("v3.0.1", Baseline)],
            vec![vault(Isolated), absent(Baseline)],
        );
        let [group] = checked.groups.as_slice() else {
            panic!("expected the isolated copy")
        };
        assert!(matches!(
            group.guidance.direct_reader,
            SimpleDirectReader::NoVerifiedMatch
        ));
        assert!(
            matches!(&group.guidance.latest, SimpleLatestReader::Available { release } if release.status == Incompatible)
        );

        let unavailable = SimpleCompatibilityReport::read(
            "",
            SimpleLocalInventory::Observed {
                generations: vec![vault(Isolated), absent(Baseline)],
            },
        );
        let [group] = unavailable.groups.as_slice() else {
            panic!("expected the isolated copy")
        };
        assert!(matches!(
            group.guidance.direct_reader,
            SimpleDirectReader::CatalogUnavailable
        ));
        assert!(matches!(
            group.guidance.latest,
            SimpleLatestReader::Unavailable
        ));

        let empty = report(
            &[entry("v3.0.1", Baseline)],
            vec![absent(Isolated), absent(Baseline)],
        );
        assert!(empty.inventory_complete && empty.groups.is_empty());
    }

    #[test]
    fn only_v2_readers_can_open_or_migrate_a_v2_keyring() {
        let source = protected(Baseline);
        let archives = [
            entry("v3.0.1", Baseline),
            entry("v4.0.0", Baseline),
            entry("v5.0.0", Isolated),
        ];
        let checked = report(&archives, vec![source, absent(Isolated)]);
        assert_eq!(
            statuses(&checked, Baseline),
            [Migration, Direct, Incompatible]
        );
        let [group] = checked.groups.as_slice() else {
            panic!("expected the active copy");
        };
        assert_eq!(
            group.keyring_storage,
            SimpleKeyringStorage::Observed {
                version: "2.0.0".into(),
                envelope_version: KeyringEnvelopeVersion::V2,
            }
        );
        assert!(group.releases.iter().all(|row| !row.baseline_reader));
    }

    #[test]
    fn observed_schema_versions_belong_to_the_local_copy() {
        let keyring_only = copy(
            Baseline,
            SimpleLocalState::Retained,
            SimpleLocalContents::Keyring,
            SimpleKeyringHeader::Other(ObjectVersion::new(7).into()),
        );
        let report = report(&[], vec![keyring_only, protected(Isolated)]);
        let [active, retained] = report.groups.as_slice() else {
            panic!("expected one active and one retained copy");
        };
        assert_eq!(
            active.vault_storage,
            SimpleVaultStorage::Observed {
                version: "2.0.0".into()
            }
        );
        assert_eq!(
            active.keyring_storage,
            SimpleKeyringStorage::Observed {
                version: "2.0.0".into(),
                envelope_version: KeyringEnvelopeVersion::V2
            }
        );
        assert_eq!(retained.vault_storage, SimpleVaultStorage::Absent);
        assert_eq!(
            retained.keyring_storage,
            SimpleKeyringStorage::Unsupported {
                envelope_version: ObjectVersion::new(7).into()
            }
        );
    }

    #[test]
    fn vault_storage_and_keyring_schema_are_observed_independently() {
        let mut vault_only = vault(Isolated);
        assert_eq!(
            vault_only.contents.vault_storage(vault_only.format),
            SimpleVaultStorage::Observed {
                version: "2.0.0".into()
            }
        );
        assert_eq!(
            vault_only.keyring.storage(vault_only.keyring_evidence),
            SimpleKeyringStorage::Absent
        );
        vault_only.keyring = SimpleKeyringHeader::Unknown;
        assert_eq!(
            vault_only.keyring.storage(vault_only.keyring_evidence),
            SimpleKeyringStorage::Unknown
        );
        assert_eq!(
            vault_only.contents.vault_storage(vault_only.format),
            SimpleVaultStorage::Observed {
                version: "2.0.0".into()
            }
        );
        let mut keyring_only = copy(
            Baseline,
            SimpleLocalState::Active,
            SimpleLocalContents::Keyring,
            SimpleKeyringHeader::V2,
        );
        assert_eq!(
            keyring_only.keyring.storage(keyring_only.keyring_evidence),
            SimpleKeyringStorage::Observed {
                version: "2.0.0".into(),
                envelope_version: KeyringEnvelopeVersion::V2
            }
        );
        assert_eq!(
            keyring_only.contents.vault_storage(keyring_only.format),
            SimpleVaultStorage::Absent
        );
        keyring_only.keyring = SimpleKeyringHeader::Other(ObjectVersion::new(9).into());
        assert_eq!(
            keyring_only.keyring.storage(keyring_only.keyring_evidence),
            SimpleKeyringStorage::Unsupported {
                envelope_version: ObjectVersion::new(9).into()
            }
        );
        let mut metadata = copy(
            Baseline,
            SimpleLocalState::Active,
            SimpleLocalContents::Other,
            SimpleKeyringHeader::Absent,
        );
        metadata.keyring_evidence = SimpleKeyringEvidence::Directory;
        assert_eq!(
            metadata.keyring.storage(metadata.keyring_evidence),
            SimpleKeyringStorage::Unknown
        );
        metadata.keyring_evidence = SimpleKeyringEvidence::ControlLog;
        assert_eq!(
            metadata.keyring.storage(metadata.keyring_evidence),
            SimpleKeyringStorage::Unversioned
        );
        assert_eq!(
            metadata.contents.vault_storage(metadata.format),
            SimpleVaultStorage::Absent
        );
    }

    #[test]
    fn physical_copies_prevent_recommending_a_release_that_silently_opens_another_vault() {
        let archives = [
            entry("v3.0.1", Baseline),
            entry("v4.0.0", Isolated),
            entry("v5.0.0", Baseline),
        ];
        let two = report(&archives, vec![vault(Baseline), vault(Isolated)]);
        assert!(two.inventory_complete && two.catalog_available);
        assert_eq!(two.groups.len(), 2);
        assert_eq!(statuses(&two, Baseline), [Direct, Incompatible, Direct]);
        assert!(rows(&two, Baseline).any(|r| r.tag == "v3.0.1" && r.baseline_reader));
        assert!(rows(&two, Isolated).all(|r| !r.baseline_reader));
        assert_eq!(
            statuses(&two, Isolated),
            [Incompatible, Direct, Incompatible]
        );
        let one = report(&archives, vec![vault(Baseline), absent(Isolated)]);
        assert_eq!(statuses(&one, Baseline), [Direct, Migration, Direct]);
    }
    #[test]
    fn migration_target_version_is_reported_only_for_a_supported_migration() {
        let archives = [entry("v3.0.1", Baseline), entry("v4.0.0", Isolated)];
        let available = report(&archives, vec![vault(Baseline), absent(Isolated)]);
        let targets: BTreeMap<_, _> = rows(&available, Baseline)
            .map(|row| (row.tag.as_str(), &row.migration_target))
            .collect();
        assert_eq!(
            targets.get("v3.0.1").copied(),
            Some(&SimpleMigrationTarget::Unavailable)
        );
        assert_eq!(
            targets.get("v4.0.0").copied(),
            Some(&SimpleMigrationTarget::Available {
                version: "2.0.0".into()
            })
        );
        let occupied = report(&archives, vec![vault(Baseline), vault(Isolated)]);
        assert!(
            rows(&occupied, Baseline)
                .all(|row| row.migration_target == SimpleMigrationTarget::Unavailable)
        );
    }

    #[test]
    fn default_selection_prefers_an_active_copy_to_its_retained_predecessor() {
        let mut retained = vault(Baseline);
        retained.state = SimpleLocalState::Retained;
        let result = report(
            &[entry("v3.0.1", Baseline), entry("v4.0.0", Isolated)],
            vec![retained, vault(Isolated)],
        );
        let choices: Vec<_> = result.groups.iter().map(|g| (g.format, g.state)).collect();
        assert_eq!(
            choices,
            [
                (Isolated, SimpleLocalState::Active),
                (Baseline, SimpleLocalState::Retained)
            ]
        );
        assert_eq!(statuses(&result, Isolated), [Direct, Incompatible]);
        assert_eq!(statuses(&result, Baseline), [Incompatible, Direct]);
    }

    #[test]
    fn header_conflict_unknown_content_and_unpublished_copies_do_not_gain_positive_results() {
        let archives = [entry("v3.0.1", Baseline), entry("v4.0.0", Isolated)];
        let mut base = protected(Baseline);
        base.keyring = SimpleKeyringHeader::Other(ObjectVersion::new(3).into());
        assert_eq!(
            statuses(
                &report(&archives, vec![base.clone(), absent(Isolated)]),
                Baseline
            ),
            [Incompatible, Incompatible]
        );
        base.keyring = SimpleKeyringHeader::Unknown;
        assert_eq!(
            statuses(
                &report(&archives, vec![base.clone(), absent(Isolated)]),
                Baseline
            ),
            [Unknown, Unknown]
        );
        for state in [SimpleLocalState::Staged, SimpleLocalState::Unknown] {
            let source = copy(
                Isolated,
                state,
                SimpleLocalContents::Vault,
                SimpleKeyringHeader::Absent,
            );
            let result = report(&archives, vec![vault(Baseline), source]);
            assert_eq!(statuses(&result, Baseline), [Unknown, Direct]);
            assert_eq!(statuses(&result, Isolated), [Unknown, Unknown]);
        }
        let mut retained = vault(Baseline);
        retained.state = SimpleLocalState::Retained;
        assert_eq!(
            statuses(
                &report(&archives, vec![retained, absent(Isolated)]),
                Baseline
            ),
            [Unknown, Direct]
        );
    }
    #[test]
    fn archive_requires_explicit_agreeing_profile_and_an_exact_same_origin_path() {
        let mut entries = vec![];
        for (tag, contract) in [
            ("v3.2.0", Value::Null),
            (
                "v3.3.0",
                json!({"schemaVersion":1,"direct":"baseline","migrationSources":[],"readerProfile":"future"}),
            ),
            (
                "v3.4.0",
                json!({"schemaVersion":2,"direct":"baseline","migrationSources":[],"readerProfile":"simple-browser-keyring-v1"}),
            ),
            (
                "v3.5.0",
                serde_json::to_value(SimpleReleaseCapabilities::from(Isolated)).unwrap_or_default(),
            ),
        ] {
            let mut value = entry(tag, Baseline);
            if let Some(row) = value.as_object_mut() {
                row.insert("vaultCapabilities".to_owned(), contract);
            }
            entries.push(value);
        }
        let local = vec![vault(Baseline), absent(Isolated)];
        assert_eq!(
            statuses(&report(&entries, local.clone()), Baseline),
            [Unknown; 4]
        );
        let badpath =
            json!({"tag":"v3.1.0","commit":Release::BASELINE_COMMIT,"path":"//elsewhere/"});
        let result = report(&[badpath], local);
        assert!(!result.catalog_available);
        assert!(rows(&result, Baseline).next().is_none());
    }
    #[test]
    fn no_known_vault_is_distinct_from_unavailable_or_duplicate_inventory() {
        let archives = [entry("v3.0.1", Baseline)];
        let empty = report(&archives, vec![absent(Baseline), absent(Isolated)]);
        assert!(empty.inventory_complete && empty.groups.is_empty());
        let incomplete = report(&archives, vec![absent(Baseline)]);
        assert!(!incomplete.inventory_complete && incomplete.groups.is_empty());
        let duplicate = report(&archives, vec![vault(Baseline), vault(Baseline)]);
        assert!(!duplicate.inventory_complete && duplicate.groups.is_empty());
        let denied = SimpleCompatibilityReport::read("{}", SimpleLocalInventory::Unavailable);
        assert!(!denied.inventory_complete && !denied.catalog_available);
    }
    #[test]
    fn archive_revision_and_artifact_evidence_must_agree_before_recommending_a_reader()
    -> serde_json::Result<()> {
        let cases = [
            (
                "v3.0.1",
                "vaultCapabilities",
                serde_json::to_value(SimpleReleaseCapabilities::from(Baseline))?,
            ),
            ("v3.0.1", "commit", json!("bb".repeat(20))),
            ("v3.0.1", "sourceSha256", json!("bb".repeat(32))),
            ("v3.0.1", "sourceSha256", Value::Null),
            (
                "v3.1.0",
                "sourceSha256",
                json!("ee46365d012ad330715472eeb6da479ee3c84a5aa008960ab3dfa59ecee7a0c7"),
            ),
            ("v4.0.0", "vaultCapabilityEvidence", Value::Null),
            ("v4.0.0", "sourceSha256", json!("BB".repeat(32))),
            ("v4.0.0", "sourceSha256", json!("bb".repeat(32))),
        ];
        for (tag, field, replacement) in cases {
            let mut item = entry(tag, Baseline);
            if let Some(row) = item.as_object_mut() {
                row.insert(field.to_owned(), replacement);
            }
            assert_eq!(
                statuses(
                    &report(&[item], vec![vault(Baseline), absent(Isolated)]),
                    Baseline
                ),
                [Unknown]
            );
        }
        Ok(())
    }
    #[test]
    fn known_blockers_and_unexamined_migration_state_preserve_direct_access_only() {
        let releases = [entry("v3.0.1", Baseline), entry("v4.0.0", Isolated)];
        for indicator in [SimpleLocalMigration::Blocked, SimpleLocalMigration::Unknown] {
            let mut base = vault(Baseline);
            base.migration = indicator;
            assert_eq!(
                statuses(&report(&releases, vec![base, absent(Isolated)]), Baseline),
                [Unknown, Direct]
            );
        }
    }
}
