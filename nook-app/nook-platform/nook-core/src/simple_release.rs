//! The document identifies the running build. The independently published catalog
//! supplies same-origin navigation targets and the ordering of available releases.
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
pub enum SimpleReleaseBuild {
    Tagged { tag: String, commit: String },
    Development { commit: String },
    Preview { preview: String, commit: String },
    Unknown,
}

#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimpleReleaseCatalog {
    Available { releases: Vec<SimpleReleaseRow> },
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
pub struct SimpleReleaseKinds {
    pub tagged: SimpleTaggedKind,
    pub development: SimpleDevelopmentKind,
    pub preview: SimplePreviewKind,
    pub unknown: SimpleUnknownKind,
    pub available: SimpleAvailableKind,
    pub unavailable: SimpleUnavailableKind,
}

#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
pub struct SimpleReleaseRow {
    pub tag: String,
    pub commit: String,
    pub path: String,
    pub active: bool,
    pub latest: bool,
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
    Development { commit: String },
    Preview { commit: String, preview: String },
}

#[derive(Deserialize)]
struct Catalog {
    releases: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    tag: String,
    path: String,
    commit: String,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Release(Version);

impl Release {
    fn parse(tag: &str) -> Option<Self> {
        let version = Version::parse(tag.strip_prefix('v')?).ok()?;
        (version.cmp_precedence(&Version::new(3, 0, 1)).is_ge()).then_some(Self(version))
    }

    fn path(&self) -> String {
        if self.0 == Version::new(3, 0, 1) {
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
                let release = Release::parse(&tag)?;
                if tag.strip_prefix('v') != Some(version.as_str()) {
                    return None;
                }
                let path = release.path();
                (!pinned || mount.starts_with(&path) || mount == path.trim_end_matches('/'))
                    .then_some(SimpleReleaseBuild::Tagged { tag, commit })
            }
            Self::Channel(ChannelStamp::Development { commit })
                if !pinned && Self::valid_commit(&commit) =>
            {
                Some(SimpleReleaseBuild::Development { commit })
            }
            Self::Channel(ChannelStamp::Preview { preview, commit })
                if !pinned && Self::valid_commit(&commit) && Self::valid_preview(&preview) =>
            {
                Some(SimpleReleaseBuild::Preview { preview, commit })
            }
            _ => None,
        }
    }
}

impl Catalog {
    fn validate(self, build: &SimpleReleaseBuild) -> Option<Vec<SimpleReleaseRow>> {
        let mut rows = BTreeMap::new();
        for entry in self.releases {
            let release = Release::parse(&entry.tag)?;
            let path = release.path();
            if path != entry.path || !Stamp::valid_commit(&entry.commit) {
                return None;
            }
            let active = matches!(build, SimpleReleaseBuild::Tagged {tag,commit} if tag == &entry.tag && commit == &entry.commit);
            let row = SimpleReleaseRow {
                tag: entry.tag,
                commit: entry.commit,
                path,
                active,
                latest: false,
            };
            if rows.insert(release, row).is_some() {
                return None;
            }
        }
        // Version::Ord already breaks precedence ties using build metadata. This
        // gives stable presentation order, but a tied maximum has no unique latest.
        let mut ordered: Vec<_> = rows.into_iter().rev().collect();
        let unique_max = match ordered.as_slice() {
            [(first, _), (second, _), ..] => first.0.cmp_precedence(&second.0).is_gt(),
            _ => true,
        };
        if let Some((_, row)) = ordered.first_mut() {
            row.latest = unique_max;
        }
        Some(ordered.into_iter().map(|(_, row)| row).collect())
    }
}

impl SimpleReleaseSwitcher {
    #[must_use]
    pub fn read(build_json: &str, catalog_json: &str, mount: &str) -> Self {
        let build = serde_json::from_str::<Stamp>(build_json)
            .ok()
            .and_then(|stamp| stamp.identify(mount))
            .unwrap_or(SimpleReleaseBuild::Unknown);
        let catalog = serde_json::from_str::<Catalog>(catalog_json)
            .ok()
            .and_then(|catalog| catalog.validate(&build))
            .map_or(SimpleReleaseCatalog::Unavailable, |releases| {
                SimpleReleaseCatalog::Available { releases }
            });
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

    #[test]
    fn projections_serialize_as_named_comparable_literals() -> serde_json::Result<()> {
        let names = serde_json::to_value(SimpleReleaseKinds::default())?;
        assert_eq!(
            names,
            json!({
                "tagged":"tagged", "development":"development", "preview":"preview",
                "unknown":"unknown", "available":"available", "unavailable":"unavailable",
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
                commit: SHA.into()
            }
        );
        let SimpleReleaseCatalog::Available { releases } = model.catalog else {
            panic!("valid catalog")
        };
        let [newest, baseline] = releases.as_slice() else {
            panic!("two published releases")
        };
        assert!(newest.latest && !newest.active);
        assert!(baseline.active && !baseline.latest);
        let different = json!({"tag":"v3.0.1","commit":"1".repeat(40),"path":"/simple/"});
        let SimpleReleaseCatalog::Available { releases } = view(&real, &[different], "/").catalog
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
            SimpleReleaseCatalog::Available { releases: vec![] }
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
            (&dev, SimpleReleaseBuild::Development { commit: SHA.into() }),
            (
                &preview,
                SimpleReleaseBuild::Preview {
                    preview: "1867".into(),
                    commit: SHA.into(),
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
            let SimpleReleaseCatalog::Available { releases } = model.catalog else {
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
        let SimpleReleaseCatalog::Available { releases } =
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
        let SimpleReleaseCatalog::Available { releases } = view(&Value::Null, &tied, "/").catalog
        else {
            panic!("valid catalog")
        };
        assert!(releases.iter().all(|r| !r.latest));
    }
}
