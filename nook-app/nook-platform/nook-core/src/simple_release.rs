//! The document identifies the running build. The independently published catalog
//! supplies same-origin navigation targets and the ordering of available releases.
pub mod compatibility;
mod milestones;
use crate::{VaultGenerationFormat, VaultGenerationLineage};
use milestones::{Publication, StableArchive};
use std::collections::BTreeMap;

use semver::Version;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
pub struct SimpleReleaseSwitcher {
    pub build: SimpleReleaseBuild,
    pub catalog: SimpleReleaseCatalog,
}

#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimpleBuildVersion {
    Known { display: String, full: String },
    Unknown,
}

#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimpleReleaseBuild {
    Tagged {
        tag: String,
        version: SimpleBuildVersion,
        commit: String,
    },
    Development {
        commit: String,
        version: SimpleBuildVersion,
    },
    Preview {
        preview: String,
        commit: String,
        version: SimpleBuildVersion,
    },
    Unknown,
}

#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimpleReleaseCatalog {
    Available {
        releases: Vec<SimpleReleaseRow>,
        milestones: Vec<SimpleReleaseRow>,
    },
    Unavailable,
}

// Singleton types preserve literal narrowing across the runtime WASM boundary.
#[derive(Default, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleTaggedKind {
    #[default]
    Tagged,
}

#[derive(Default, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleDevelopmentKind {
    #[default]
    Development,
}

#[derive(Default, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimplePreviewKind {
    #[default]
    Preview,
}

#[derive(Default, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleUnknownKind {
    #[default]
    Unknown,
}

#[derive(Default, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleAvailableKind {
    #[default]
    Available,
}

#[derive(Default, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleUnavailableKind {
    #[default]
    Unavailable,
}

#[derive(Default, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleBoundaryKind {
    #[default]
    Boundary,
}

#[derive(Default, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleOrdinaryKind {
    #[default]
    Ordinary,
}

#[derive(Default, Serialize, Tsify)]
pub struct SimpleReleaseKinds {
    pub tagged: SimpleTaggedKind,
    pub development: SimpleDevelopmentKind,
    pub preview: SimplePreviewKind,
    pub unknown: SimpleUnknownKind,
    pub available: SimpleAvailableKind,
    pub unavailable: SimpleUnavailableKind,
    pub boundary: SimpleBoundaryKind,
    pub ordinary: SimpleOrdinaryKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Tsify)]
pub struct SimpleReleaseRow {
    pub tag: String,
    pub commit: String,
    pub path: String,
    pub active: bool,
    pub latest: bool,
    pub baseline: bool,
    pub migration: SimpleReleaseMigration,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimpleReleaseMigration {
    /// No migration milestone can be attributed to this exact release.
    Ordinary,
    Boundary {
        from: VaultGenerationFormat,
        to: VaultGenerationFormat,
    },
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Stamp {
    Tagged {
        tag: String,
        version: String,
        commit: String,
        #[serde(rename = "released_at")]
        _released_at: Option<String>,
    },
    Channel(ChannelStamp),
}

#[derive(Deserialize)]
#[serde(tag = "channel", rename_all = "lowercase", deny_unknown_fields)]
enum ChannelStamp {
    Development {
        commit: String,
        #[serde(rename = "baseTag")]
        base_tag: Option<Release>,
    },
    Preview {
        commit: String,
        preview: String,
        #[serde(rename = "baseTag")]
        base_tag: Option<Release>,
    },
}

#[derive(Deserialize)]
struct Catalog {
    releases: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    #[serde(default)]
    vault_format_lineage: serde_json::Value,
    #[serde(default)]
    vault_capabilities: serde_json::Value,
    #[serde(default)]
    source_sha256: serde_json::Value,
    #[serde(default)]
    vault_capability_evidence: serde_json::Value,
    #[serde(default)]
    released_at: serde_json::Value,
    #[serde(default)]
    publication_pending: serde_json::Value,
    tag: String,
    path: String,
    commit: String,
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
struct Release(Version);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("invalid Simple release tag")]
struct InvalidSimpleReleaseTag;

impl TryFrom<String> for Release {
    type Error = InvalidSimpleReleaseTag;

    fn try_from(tag: String) -> Result<Self, Self::Error> {
        Self::try_from(tag.as_str())
    }
}

impl TryFrom<&str> for Release {
    type Error = InvalidSimpleReleaseTag;

    fn try_from(tag: &str) -> Result<Self, Self::Error> {
        let tag = tag.strip_prefix('v').ok_or(InvalidSimpleReleaseTag)?;
        let version = Version::parse(tag).map_err(|_| InvalidSimpleReleaseTag)?;
        version
            .cmp_precedence(&Self::BASELINE)
            .is_ge()
            .then_some(Self(version))
            .ok_or(InvalidSimpleReleaseTag)
    }
}

impl Release {
    const BASELINE: Version = Version::new(3, 0, 1);
    const BASELINE_COMMIT: &'static str = "26cd6aac9ffdca3125ac17f1d8fd23314e7588d5";

    fn is_baseline(&self) -> bool {
        self.0 == Self::BASELINE
    }

    fn channel_version(&self, commit: &str) -> SimpleBuildVersion {
        let version = &self.0;
        let separator = if version.build.is_empty() { "+" } else { "." };
        SimpleBuildVersion::Known {
            display: version.to_string(),
            full: format!("{version}{separator}git.{commit:.12}"),
        }
    }

    fn path(&self) -> String {
        if self.is_baseline() {
            "/simple/".to_owned()
        } else {
            format!("/releases/v{}/", self.0)
        }
    }
}

impl Stamp {
    fn valid_commit(commit: &str) -> bool {
        commit.len() == 40
            && commit
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    }

    fn valid_preview(preview: &str) -> bool {
        (1..=60).contains(&preview.len())
            && !preview.starts_with('-')
            && !preview.ends_with('-')
            && preview
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    }

    fn identify(self, mount: &str) -> Option<SimpleReleaseBuild> {
        if !mount.starts_with('/') || mount.starts_with("//") || mount.contains(['\\', '?', '#']) {
            return None;
        }
        let pinned = mount == "/simple"
            || mount.starts_with("/simple/")
            || mount
                .strip_prefix("/releases/")
                .is_some_and(|rest| !matches!(rest, "" | "index.html" | "ru" | "ru/" | "ru.html"));
        match self {
            Self::Tagged {
                tag,
                version,
                commit,
                ..
            } if Self::valid_commit(&commit) => {
                let release = Release::try_from(tag.as_str()).ok()?;
                if tag.strip_prefix('v') != Some(version.as_str()) {
                    return None;
                }
                let path = release.path();
                (!pinned || mount.starts_with(&path) || mount == path.trim_end_matches('/'))
                    .then_some(SimpleReleaseBuild::Tagged {
                        tag,
                        version: SimpleBuildVersion::Known {
                            display: version.clone(),
                            full: version,
                        },
                        commit,
                    })
            }
            Self::Channel(ChannelStamp::Development { commit, base_tag })
                if !pinned && Self::valid_commit(&commit) =>
            {
                Some(SimpleReleaseBuild::Development {
                    version: base_tag.map_or(SimpleBuildVersion::Unknown, |base| {
                        base.channel_version(&commit)
                    }),
                    commit,
                })
            }
            Self::Channel(ChannelStamp::Preview {
                preview,
                commit,
                base_tag,
            }) if !pinned && Self::valid_commit(&commit) && Self::valid_preview(&preview) => {
                Some(SimpleReleaseBuild::Preview {
                    version: base_tag.map_or(SimpleBuildVersion::Unknown, |base| {
                        base.channel_version(&commit)
                    }),
                    preview,
                    commit,
                })
            }
            _ => None,
        }
    }
}

impl Catalog {
    fn validate(&self, build: &SimpleReleaseBuild) -> Option<SimpleReleaseCatalog> {
        let mut rows = BTreeMap::new();
        let mut stable = Vec::new();
        let single_draft = self
            .releases
            .iter()
            .filter(|entry| entry.publication_pending.as_bool() == Some(true))
            .take(2)
            .count()
            == 1;
        for entry in &self.releases {
            let release = Release::try_from(entry.tag.as_str()).ok()?;
            let path = release.path();
            if path != entry.path || !Stamp::valid_commit(&entry.commit) {
                return None;
            }
            let baseline_tag = release.is_baseline();
            let original = baseline_tag && entry.commit == Release::BASELINE_COMMIT;
            let target = if original && entry.vault_format_lineage.is_null() {
                Some(VaultGenerationFormat::Baseline)
            } else {
                serde_json::from_value::<VaultGenerationLineage>(entry.vault_format_lineage.clone())
                    .ok()
                    .and_then(|lineage| lineage.verified_target())
            };
            let baseline = original && target == Some(VaultGenerationFormat::Baseline);
            if release.0.pre.is_empty() {
                stable.push(StableArchive {
                    target: if baseline_tag && !baseline {
                        None
                    } else {
                        target
                    },
                    tag: entry.tag.clone(),
                    publication: Publication::from_catalog(
                        &entry.released_at,
                        &entry.publication_pending,
                        single_draft,
                    ),
                });
            }
            let active = matches!(build, SimpleReleaseBuild::Tagged {tag,commit,..} if tag == &entry.tag && commit == &entry.commit);
            let row = SimpleReleaseRow {
                tag: entry.tag.clone(),
                commit: entry.commit.clone(),
                path,
                active,
                latest: false,
                baseline,
                migration: SimpleReleaseMigration::Ordinary,
            };
            if rows.insert(release, row).is_some() {
                return None;
            }
        }
        let mut migrations = StableArchive::first_migrations(&stable);
        // SemVer orders the archive; publication time determines each format's first stable release.
        let mut ordered: Vec<_> = rows.into_iter().rev().collect();
        let unique_max = match ordered.as_slice() {
            [(first, _), (second, _), ..] => first.0.cmp_precedence(&second.0).is_gt(),
            _ => true,
        };
        if let Some((_, row)) = ordered.first_mut() {
            row.latest = unique_max;
        }
        let mut releases = Vec::with_capacity(ordered.len());
        let mut milestones = Vec::new();
        for (_, mut row) in ordered {
            row.migration = migrations
                .remove(&row.tag)
                .unwrap_or(SimpleReleaseMigration::Ordinary);
            if row.baseline
                || row.latest
                || matches!(row.migration, SimpleReleaseMigration::Boundary { .. })
            {
                milestones.push(row.clone());
            }
            releases.push(row);
        }
        Some(SimpleReleaseCatalog::Available {
            releases,
            milestones,
        })
    }
}

struct BuildDocument<'a> {
    build_json: &'a str,
    mount: &'a str,
}

impl From<BuildDocument<'_>> for SimpleReleaseBuild {
    fn from(document: BuildDocument<'_>) -> Self {
        serde_json::from_str::<Stamp>(document.build_json)
            .ok()
            .and_then(|stamp| stamp.identify(document.mount))
            .unwrap_or(Self::Unknown)
    }
}

impl SimpleReleaseSwitcher {
    #[must_use]
    pub fn read(build_json: &str, catalog_json: &str, mount: &str) -> Self {
        let build = SimpleReleaseBuild::from(BuildDocument { build_json, mount });
        let catalog = serde_json::from_str::<Catalog>(catalog_json)
            .ok()
            .and_then(|catalog| catalog.validate(&build))
            .unwrap_or(SimpleReleaseCatalog::Unavailable);
        Self { build, catalog }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const SHA: &str = "26cd6aac9ffdca3125ac17f1d8fd23314e7588d5";

    fn stamp(tag: &str) -> Value {
        json!({"tag": tag, "version": tag.strip_prefix('v'), "commit": SHA})
    }

    fn entry(tag: &str) -> Value {
        let path = if tag == "v3.0.1" {
            "/simple/".to_owned()
        } else {
            format!("/releases/{tag}/")
        };
        json!({"tag":tag,"commit":SHA,"path":path})
    }

    fn view(build: &Value, entries: &[Value], path: &str) -> SimpleReleaseSwitcher {
        SimpleReleaseSwitcher::read(
            &build.to_string(),
            &json!({"releases":entries}).to_string(),
            path,
        )
    }

    fn published(tag: &str, lineage: Value, date: &str) -> Value {
        let mut row = entry(tag);
        let Some(fields) = row.as_object_mut() else {
            unreachable!("fixed entry fixture")
        };
        fields.insert("vaultFormatLineage".into(), lineage);
        fields.insert("releasedAt".into(), date.into());
        row
    }

    fn draft(tag: &str) -> Value {
        json!({"tag":tag,"commit":SHA,"path":format!("/releases/{tag}/"),
            "vaultFormatLineage":["baseline","isolated"], "publicationPending":true})
    }

    fn boundaries(entries: &[Value]) -> Vec<String> {
        let SimpleReleaseCatalog::Available { milestones, .. } =
            view(&Value::Null, entries, "/").catalog
        else {
            panic!("valid exact archives")
        };
        milestones
            .into_iter()
            .filter(|row| matches!(row.migration, SimpleReleaseMigration::Boundary { .. }))
            .map(|row| row.tag)
            .collect()
    }

    #[test]
    fn staged_first_release_is_a_boundary_before_and_after_actual_publication() {
        let baseline = entry("v3.0.1");
        let published_baseline = published("v4.0.0", json!(["baseline"]), "2027-02-01T00:00:00Z");
        let staged = draft("v5.0.0");
        assert_eq!(
            boundaries(&[staged, baseline.clone(), published_baseline.clone()]),
            ["v5.0.0"]
        );
        let actual = published(
            "v5.0.0",
            json!(["baseline", "isolated"]),
            "2027-02-02T00:00:00Z",
        );
        assert_eq!(
            boundaries(&[published_baseline, actual.clone(), baseline.clone()]),
            ["v5.0.0"]
        );
        // A lower-SemVer backport is the unique current draft; it cannot predate the published milestone.
        assert_eq!(boundaries(&[draft("v3.1.0"), baseline, actual]), ["v5.0.0"]);
    }

    #[test]
    fn uncertain_archive_history_never_confers_the_draft_a_first() {
        let current = draft("v5.0.0");
        for historical in [
            entry("v3.8.0"),
            published("v3.8.0", json!(["baseline", "isolated"]), ""),
            published("v3.8.0", json!(["future"]), "2027-02-01T00:00:00Z"),
            draft("v3.8.0"),
            json!({"tag":"v3.8.0","path":"/releases/v3.8.0/","commit":SHA,"publicationPending":true,"releasedAt":"2027-02-01T00:00:00Z","vaultFormatLineage":["baseline","isolated"]}),
        ] {
            assert!(boundaries(&[entry("v3.0.1"), historical, current.clone()]).is_empty());
        }
        // Non-stable drafts are not migration representatives.
        assert!(boundaries(&[entry("v3.0.1"), draft("v5.0.0-rc.1")]).is_empty());
    }

    #[test]
    fn a_thousand_patch_archives_keep_one_stable_introduction_despite_backports_and_rcs() {
        let isolated = json!(["baseline", "isolated"]);
        let mut entries = vec![
            entry("v3.0.1"), // Original released before format metadata existed.
            published("v5.0.0-rc.1", isolated.clone(), "2027-02-01T00:00:00Z"),
            published("v5.0.0", isolated.clone(), "2027-02-02T00:00:00Z"),
            published("v4.0.0", isolated.clone(), "2027-02-03T00:00:00Z"),
        ];
        for patch in 1..=1000 {
            entries.push(published(
                &format!("v5.0.{patch}"),
                isolated.clone(),
                "2027-02-04T10:00:00+01:00",
            ));
        }
        entries.reverse();
        let SimpleReleaseCatalog::Available {
            releases,
            milestones,
        } = view(&stamp("v5.0.35"), &entries, "/").catalog
        else {
            panic!("valid archive")
        };
        assert_eq!(releases.len(), 1004);
        let [latest, intro, baseline] = milestones.as_slice() else {
            panic!("three milestones")
        };
        assert!(latest.latest && latest.tag == "v5.0.1000");
        assert!(baseline.baseline && baseline.tag == "v3.0.1");
        assert_eq!(intro.tag, "v5.0.0");
        assert_eq!(
            intro.migration,
            SimpleReleaseMigration::Boundary {
                from: VaultGenerationFormat::Baseline,
                to: VaultGenerationFormat::Isolated
            }
        );
        assert!(
            releases
                .iter()
                .any(|row| row.tag == "v5.0.35" && row.active)
        );
    }

    #[test]
    fn unsupported_future_format_preserves_stable_milestones_and_exact_archive() {
        let entries = [
            entry("v3.0.1"),
            published(
                "v3.1.0",
                json!(["baseline", "isolated"]),
                "2027-01-01T00:00:00Z",
            ),
            published(
                "v4.0.0",
                json!(["baseline", "isolated", "unknown-future"]),
                "2027-02-01T00:00:00Z",
            ),
            published(
                "v4.0.1",
                json!(["baseline", "isolated", "unknown-future"]),
                "2027-03-01T00:00:00Z",
            ),
        ];
        let SimpleReleaseCatalog::Available {
            releases,
            milestones,
        } = view(&Value::Null, &entries, "/").catalog
        else {
            panic!("valid archive")
        };
        let [latest, intro, baseline] = milestones.as_slice() else {
            panic!("three proven milestones")
        };
        assert!(latest.latest && latest.migration == SimpleReleaseMigration::Ordinary);
        assert_eq!(intro.tag, "v3.1.0");
        assert!(
            matches!(intro.migration, SimpleReleaseMigration::Boundary { .. }) && baseline.baseline
        );
        assert!(
            releases
                .iter()
                .any(|row| row.tag == "v4.0.0" && row.migration == SimpleReleaseMigration::Ordinary)
        );
    }

    #[test]
    fn invalid_tag_diagnostics_exclude_the_supplied_tag() {
        assert!(matches!(
            Release::try_from("sensitive-input".to_owned()),
            Err(InvalidSimpleReleaseTag)
        ));
        assert!(Release::try_from("v3.0.1".to_owned()).is_ok());
    }

    #[test]
    fn unproven_or_tied_earlier_releases_do_not_acquire_a_migration_claim() {
        let candidate = published(
            "v3.2.0",
            json!(["baseline", "isolated"]),
            "2027-01-02T00:00:00Z",
        );
        for earlier in [
            entry("v3.1.0"),
            published("v3.1.0", json!(["isolated"]), "2027-01-01T00:00:00Z"),
            published(
                "v3.1.0",
                json!(["baseline", "isolated"]),
                "2027-01-02T01:00:00+01:00",
            ),
            published("v3.1.0", json!(["baseline", "isolated"]), "bad-time"),
            published(
                "v3.1.0",
                json!(["isolated", "baseline"]),
                "2027-01-01T00:00:00Z",
            ),
        ] {
            let SimpleReleaseCatalog::Available {
                releases,
                milestones,
            } = view(
                &Value::Null,
                &[entry("v3.0.1"), earlier, candidate.clone()],
                "/",
            )
            .catalog
            else {
                panic!("valid archive")
            };
            assert_eq!(releases.len(), 3);
            assert_eq!(milestones.len(), 2);
            assert!(
                releases
                    .iter()
                    .all(|row| row.migration == SimpleReleaseMigration::Ordinary)
            );
        }
    }

    #[test]
    fn singleton_baseline_is_latest_once_and_only_exact_original_proves_legacy_format() {
        let SimpleReleaseCatalog::Available { milestones, .. } =
            view(&Value::Null, &[entry("v3.0.1")], "/").catalog
        else {
            panic!("valid")
        };
        assert!(
            matches!(milestones.as_slice(),[row] if row.baseline && row.latest && row.migration == SimpleReleaseMigration::Ordinary)
        );
        for row in [
            json!({"tag":"v3.0.1","commit":"f".repeat(40),"path":"/simple/"}),
            published(
                "v3.0.1",
                json!(["baseline", "isolated"]),
                "2026-12-05T00:00:00Z",
            ),
        ] {
            let SimpleReleaseCatalog::Available { releases, .. } =
                view(&Value::Null, &[row], "/").catalog
            else {
                panic!("valid archive")
            };
            assert!(
                matches!(releases.as_slice(),[row] if !row.baseline && row.latest && row.migration == SimpleReleaseMigration::Ordinary)
            );
        }
    }

    #[test]
    fn projections_serialize_as_named_comparable_literals() -> serde_json::Result<()> {
        let names = serde_json::to_value(SimpleReleaseKinds::default())?;
        assert_eq!(
            names,
            json!({
                "tagged":"tagged", "development":"development", "preview":"preview",
                "unknown":"unknown", "available":"available", "unavailable":"unavailable",
                "boundary":"boundary", "ordinary":"ordinary",
            })
        );
        let switcher = serde_json::to_value(view(&stamp("v3.2.0"), &[], "/"))?;
        assert_eq!(switcher.pointer("/build/kind"), names.get("tagged"));
        assert_eq!(switcher.pointer("/catalog/kind"), names.get("available"));
        Ok(())
    }

    #[test]
    fn loaded_document_alone_identifies_running_release() {
        let real = json!({"version":"3.0.1","tag":"v3.0.1","commit":SHA,"released_at":"2026-12-05T22:25:32Z"});
        let model = view(&real, &[entry("v3.0.1"), entry("v3.1.0")], "/simple/");
        assert_eq!(
            model.build,
            SimpleReleaseBuild::Tagged {
                tag: "v3.0.1".into(),
                version: SimpleBuildVersion::Known {
                    display: "3.0.1".into(),
                    full: "3.0.1".into()
                },
                commit: SHA.into()
            }
        );
        let SimpleReleaseCatalog::Available { releases, .. } = model.catalog else {
            panic!("valid catalog")
        };
        let [newest, baseline] = releases.as_slice() else {
            panic!("two published releases")
        };
        assert!(newest.latest && !newest.active);
        assert!(baseline.active && !baseline.latest);
        let different = json!({"tag":"v3.0.1","commit":"1".repeat(40),"path":"/simple/"});
        let SimpleReleaseCatalog::Available { releases, .. } =
            view(&real, &[different], "/").catalog
        else {
            panic!("valid catalog")
        };
        assert!(matches!(releases.as_slice(), [row] if !row.active));
        assert_eq!(
            view(&Value::Null, &[entry("v3.0.1")], "/").build,
            SimpleReleaseBuild::Unknown
        );
        assert!(matches!(
            SimpleReleaseSwitcher::read(&real.to_string(), "", "/").build,
            SimpleReleaseBuild::Tagged { .. }
        ));
        assert_eq!(
            SimpleReleaseSwitcher::read("", "", "/").catalog,
            SimpleReleaseCatalog::Unavailable
        );
        assert_eq!(
            view(&real, &[], "/").catalog,
            SimpleReleaseCatalog::Available {
                releases: vec![],
                milestones: vec![]
            }
        );
    }

    #[test]
    fn accepts_full_pinned_app_routes_and_requires_tag_and_mount_to_agree() {
        let tagged = stamp("v3.1.0-rc.1");
        assert!(matches!(
            view(&tagged, &[], "/releases/v3.1.0-rc.1/releases/").build,
            SimpleReleaseBuild::Tagged { .. }
        ));
        assert!(matches!(
            view(&tagged, &[], "/releases/v3.1.0-rc.1/releases/ru").build,
            SimpleReleaseBuild::Tagged { .. }
        ));
        for path in [
            "/simple/",
            "/releases/v3.1.0/",
            "//foreign.example",
            "https://foreign.example/",
        ] {
            assert_eq!(view(&tagged, &[], path).build, SimpleReleaseBuild::Unknown);
        }
        for invalid in [
            json!({"tag":"v3.1.0","version":"3.1.1","commit":SHA}),
            json!({"tag":"v3.1.0","version":"3.1.0","channel":"preview","commit":SHA}),
            json!({"tag":"v3.1.0","version":"3.1.0","commit":"short"}),
        ] {
            assert_eq!(view(&invalid, &[], "/").build, SimpleReleaseBuild::Unknown);
        }
    }

    #[test]
    fn preview_and_development_with_a_released_commit_are_distinct_builds() {
        let dev = json!({"channel":"development","commit":SHA});
        let preview = json!({"channel":"preview","preview":"1867","commit":SHA});
        for (stamp, expected) in [
            (
                &dev,
                SimpleReleaseBuild::Development {
                    commit: SHA.into(),
                    version: SimpleBuildVersion::Unknown,
                },
            ),
            (
                &preview,
                SimpleReleaseBuild::Preview {
                    preview: "1867".into(),
                    commit: SHA.into(),
                    version: SimpleBuildVersion::Unknown,
                },
            ),
        ] {
            let model = view(stamp, &[entry("v3.0.1")], "/releases/");
            for path in [
                "/releases/",
                "/releases/ru",
                "/releases/ru/",
                "/releases/ru.html",
                "/releases/index.html",
            ] {
                assert_eq!(view(stamp, &[], path).build, expected);
            }
            assert_eq!(model.build, expected);
            let SimpleReleaseCatalog::Available { releases, .. } = model.catalog else {
                panic!("valid catalog")
            };
            assert!(matches!(releases.as_slice(), [row] if !row.active));
            assert_eq!(
                view(stamp, &[], "/simple/").build,
                SimpleReleaseBuild::Unknown
            );
        }
        for name in ["UPPER", "-leading", "ends-", "a/b", "", &"a".repeat(61)] {
            let bad = json!({"channel":"preview","preview":name,"commit":SHA});
            assert_eq!(view(&bad, &[], "/").build, SimpleReleaseBuild::Unknown);
        }
    }

    #[test]
    fn channel_versions_report_the_release_base_and_exact_source_revision() {
        for tag in ["v3.2.0-rc.1+vendor", "not-a-tag"] {
            for stamp in [
                json!({"channel":"preview","preview":"pr-1","commit":SHA,"baseTag":tag}),
                json!({"channel":"development","commit":SHA,"baseTag":tag}),
            ] {
                let build = view(&stamp, &[], "/").build;
                if tag == "not-a-tag" {
                    assert_eq!(build, SimpleReleaseBuild::Unknown);
                } else {
                    let (SimpleReleaseBuild::Preview { version, .. }
                    | SimpleReleaseBuild::Development { version, .. }) = build
                    else {
                        panic!("expected a channel build");
                    };
                    assert_eq!(
                        version,
                        SimpleBuildVersion::Known {
                            display: "3.2.0-rc.1+vendor".into(),
                            full: format!("3.2.0-rc.1+vendor.git.{SHA:.12}"),
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn catalog_accepts_only_unique_exact_tag_bound_same_origin_destinations() {
        let release = entry("v3.2.0");
        for dest in [
            "https://evil.invalid/",
            "//evil.invalid/",
            "/simple/",
            "/releases/v3.2.1/",
            "/releases/v3.2.0/%2e%2e",
            "/releases/v3.2.0/?s",
            "/releases/v3.2.0/#s",
        ] {
            let bad = json!({"tag":"v3.2.0","commit":SHA,"path":dest});
            assert_eq!(
                view(&Value::Null, &[bad], "/").catalog,
                SimpleReleaseCatalog::Unavailable
            );
        }
        assert_eq!(
            view(&Value::Null, &[release.clone(), release], "/").catalog,
            SimpleReleaseCatalog::Unavailable
        );
        for tag in ["v3.0.0", "v3.01.0", "v3.1.0%2f", "v3.1.0/elsewhere", "wat"] {
            assert_eq!(
                view(&Value::Null, &[entry(tag)], "/").catalog,
                SimpleReleaseCatalog::Unavailable
            );
        }
    }

    #[test]
    fn latest_uses_semver_precedence_including_numeric_prereleases_and_ambiguous_builds() {
        let entries = ["v3.9.0", "v3.10.0-alpha.10", "v3.10.0", "v3.10.0-alpha.2"].map(entry);
        let SimpleReleaseCatalog::Available { releases, .. } =
            view(&Value::Null, &entries, "/").catalog
        else {
            panic!("valid catalog")
        };
        assert_eq!(
            releases
                .iter()
                .map(|r| (r.tag.as_str(), r.latest))
                .collect::<Vec<_>>(),
            [
                ("v3.10.0", true),
                ("v3.10.0-alpha.10", false),
                ("v3.10.0-alpha.2", false),
                ("v3.9.0", false)
            ]
        );
        let tied = ["v3.10.0+dev.1", "v3.9.0", "v3.10.0+dev.2"].map(entry);
        let SimpleReleaseCatalog::Available { releases, .. } =
            view(&Value::Null, &tied, "/").catalog
        else {
            panic!("valid catalog")
        };
        assert!(releases.iter().all(|r| !r.latest));
    }
}
