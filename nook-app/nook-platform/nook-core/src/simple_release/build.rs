//! Validate the document independently of the archive. Catalog entries can
//! match a running build, but cannot establish its identity.
use super::{
    ChannelStamp, Entry, InvalidSimpleReleaseTag, Release, SimpleBuildVersion, SimpleReleaseBuild,
    Stamp,
};
use serde::Deserialize;
use serde_json::error::Category;

pub(super) struct BuildDocument<'a> {
    pub(super) build_json: &'a str,
    pub(super) mount: &'a str,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, thiserror::Error)]
pub(super) enum BuildRejection {
    #[error("invalid Simple build document ({0:?})")]
    Document(Category),
    #[error("invalid Simple build tag")]
    Tag(#[from] InvalidSimpleReleaseTag),
    #[error("Simple build version differs from its tag")]
    VersionMismatch,
    #[error("invalid Simple build commit")]
    InvalidCommit,
    #[error("invalid Simple preview identifier")]
    InvalidPreview,
    #[error("Simple build does not match its mount")]
    MountMismatch,
}

impl From<serde_json::Error> for BuildRejection {
    fn from(error: serde_json::Error) -> Self {
        // A deserializer diagnostic can quote an untrusted field or value.
        Self::Document(error.classify())
    }
}

/// Older channel stamps omit `baseTag` or supply `null`. A submitted string
/// must pass the same tag parser as a tagged release.
#[derive(Default, Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(untagged)]
pub(super) enum ChannelBase {
    #[default]
    Unrecorded,
    Submitted(String),
}

impl ChannelBase {
    fn version(self, commit: &str) -> Result<SimpleBuildVersion, InvalidSimpleReleaseTag> {
        match self {
            Self::Unrecorded => Ok(SimpleBuildVersion::Unknown),
            Self::Submitted(tag) => Ok(Release::try_from(tag)?.channel_version(commit)),
        }
    }
}

enum BuildMount<'a> {
    Current,
    Pinned(&'a str),
}

impl<'a> TryFrom<&'a str> for BuildMount<'a> {
    type Error = BuildRejection;

    fn try_from(path: &'a str) -> Result<Self, Self::Error> {
        match path {
            path if !path.starts_with('/')
                || path.starts_with("//")
                || path.contains(['\\', '?', '#']) =>
            {
                Err(BuildRejection::MountMismatch)
            }
            path if path == "/simple" || path.starts_with("/simple/") => Ok(Self::Pinned(path)),
            path => match path.strip_prefix("/releases/") {
                None | Some("" | "index.html" | "ru" | "ru/" | "ru.html") => Ok(Self::Current),
                Some(_) => Ok(Self::Pinned(path)),
            },
        }
    }
}

struct MountedStamp<'a> {
    stamp: Stamp,
    mount: BuildMount<'a>,
}

impl<'a> TryFrom<BuildDocument<'a>> for MountedStamp<'a> {
    type Error = BuildRejection;

    fn try_from(document: BuildDocument<'a>) -> Result<Self, Self::Error> {
        let stamp = serde_json::from_str(document.build_json)?;
        let mount = BuildMount::try_from(document.mount)?;
        let commit = match &stamp {
            Stamp::Tagged { commit, .. }
            | Stamp::Channel(
                ChannelStamp::Development { commit, .. } | ChannelStamp::Preview { commit, .. },
            ) => commit,
        };
        match commit {
            value if Stamp::valid_commit(value) => Ok(Self { stamp, mount }),
            _ => Err(BuildRejection::InvalidCommit),
        }
    }
}

struct StampedVersion<'a> {
    version: String,
    mount: BuildMount<'a>,
}

impl Release {
    fn confirm_version(
        &self,
        stamp: StampedVersion<'_>,
    ) -> Result<SimpleBuildVersion, BuildRejection> {
        let Self(parsed) = self;
        let display = parsed.to_string();
        let full = match stamp.version {
            version if version == display => version,
            _ => return Err(BuildRejection::VersionMismatch),
        };
        let path = self.path();
        match stamp.mount {
            BuildMount::Current => {}
            BuildMount::Pinned(value)
                if value.starts_with(&path) || value == path.trim_end_matches('/') => {}
            BuildMount::Pinned(_) => return Err(BuildRejection::MountMismatch),
        }
        Ok(SimpleBuildVersion::Known { display, full })
    }
}

/// Only a successful stamp check can construct this evidence. Keep the
/// presentation fields together for the switcher and borrowed startup view.
pub(super) struct IdentifiedBuild {
    projection: SimpleReleaseBuild,
}

impl TryFrom<MountedStamp<'_>> for IdentifiedBuild {
    type Error = BuildRejection;

    fn try_from(document: MountedStamp<'_>) -> Result<Self, Self::Error> {
        let MountedStamp { stamp, mount } = document;
        let projection = match stamp {
            Stamp::Tagged {
                tag,
                version,
                commit,
                ..
            } => {
                let release = Release::try_from(tag.as_str())?;
                SimpleReleaseBuild::Tagged {
                    tag,
                    version: release.confirm_version(StampedVersion { version, mount })?,
                    commit,
                }
            }
            Stamp::Channel(_) if matches!(mount, BuildMount::Pinned(_)) => {
                return Err(BuildRejection::MountMismatch);
            }
            Stamp::Channel(ChannelStamp::Development { commit, base_tag }) => {
                SimpleReleaseBuild::Development {
                    version: base_tag.version(&commit)?,
                    commit,
                }
            }
            Stamp::Channel(ChannelStamp::Preview {
                preview,
                commit,
                base_tag,
            }) if Stamp::valid_preview(&preview) => SimpleReleaseBuild::Preview {
                version: base_tag.version(&commit)?,
                preview,
                commit,
            },
            Stamp::Channel(ChannelStamp::Preview { .. }) => {
                return Err(BuildRejection::InvalidPreview);
            }
        };
        Ok(Self { projection })
    }
}

pub(super) enum BuildIdentification {
    /// Archive browsing without a startup document makes no claim about the running build.
    NotRequested,
    Identified(IdentifiedBuild),
    Unknown(BuildRejection),
}

impl From<BuildDocument<'_>> for BuildIdentification {
    fn from(document: BuildDocument<'_>) -> Self {
        match MountedStamp::try_from(document).and_then(IdentifiedBuild::try_from) {
            Ok(build) => Self::Identified(build),
            Err(reason) => Self::Unknown(reason),
        }
    }
}

pub(super) enum ReleaseActivity {
    Running,
    Inactive,
}

impl BuildIdentification {
    pub(super) fn activity(&self, entry: &Entry) -> ReleaseActivity {
        match self {
            Self::Identified(IdentifiedBuild {
                projection: SimpleReleaseBuild::Tagged { tag, commit, .. },
            }) if tag == &entry.tag && commit == &entry.commit => ReleaseActivity::Running,
            Self::Identified(_) | Self::Unknown(_) | Self::NotRequested => {
                ReleaseActivity::Inactive
            }
        }
    }
}

impl From<BuildIdentification> for SimpleReleaseBuild {
    fn from(identification: BuildIdentification) -> Self {
        match identification {
            BuildIdentification::Identified(build) => build.projection,
            BuildIdentification::Unknown(
                BuildRejection::Document(_)
                | BuildRejection::Tag(_)
                | BuildRejection::VersionMismatch
                | BuildRejection::InvalidCommit
                | BuildRejection::InvalidPreview
                | BuildRejection::MountMismatch,
            )
            | BuildIdentification::NotRequested => Self::Unknown,
        }
    }
}

impl<'a> From<&'a BuildIdentification> for &'a SimpleReleaseBuild {
    fn from(identification: &'a BuildIdentification) -> Self {
        match identification {
            BuildIdentification::Identified(build) => &build.projection,
            BuildIdentification::Unknown(_) | BuildIdentification::NotRequested => {
                &SimpleReleaseBuild::Unknown
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    impl BuildRejection {
        fn check_stamp(self, stamp: &Stamp) -> anyhow::Result<()> {
            self.check_projection(BuildDocument {
                build_json: &serde_json::to_string(stamp)?,
                mount: "/",
            })
        }

        fn check_projection(self, document: BuildDocument<'_>) -> anyhow::Result<()> {
            let identification = BuildIdentification::from(document);
            let BuildIdentification::Unknown(rejection) = &identification else {
                anyhow::bail!("the submitted stamp did not produce a build rejection");
            };
            assert_eq!(*rejection, self);
            assert!(!format!("{rejection:?}").contains("private-input"));
            assert!(!rejection.to_string().contains("private-input"));
            match self {
                Self::Tag(tag) => assert_eq!(
                    rejection
                        .source()
                        .and_then(|source| source.downcast_ref::<InvalidSimpleReleaseTag>()),
                    Some(&tag)
                ),
                Self::Document(_)
                | Self::InvalidCommit
                | Self::VersionMismatch
                | Self::InvalidPreview
                | Self::MountMismatch => assert!(rejection.source().is_none()),
            }
            assert_eq!(
                SimpleReleaseBuild::from(identification),
                SimpleReleaseBuild::Unknown
            );
            Ok(())
        }
    }

    #[test]
    fn malformed_documents_and_rejected_tags_retain_safe_causes() -> anyhow::Result<()> {
        BuildRejection::Document(Category::Eof).check_projection(BuildDocument {
            build_json: "{",
            mount: "/",
        })?;
        BuildRejection::Document(Category::Data).check_projection(BuildDocument {
            build_json: r#"{"channel":"private-input"}"#,
            mount: "/",
        })?;
        BuildRejection::Tag(InvalidSimpleReleaseTag::MissingPrefix).check_stamp(
            &Stamp::Channel(ChannelStamp::Preview {
                preview: "pr-1".into(),
                base_tag: ChannelBase::Submitted("private-input".into()),
                commit: Release::BASELINE_COMMIT.into(),
            }),
        )?;
        BuildRejection::Tag(InvalidSimpleReleaseTag::InvalidVersion).check_stamp(
            &Stamp::Tagged {
                tag: "v3.1.private-input".into(),
                version: "3.1.0".into(),
                commit: Release::BASELINE_COMMIT.into(),
                _released_at: None,
            },
        )?;
        BuildRejection::Tag(InvalidSimpleReleaseTag::BeforeBaseline).check_stamp(&Stamp::Channel(
            ChannelStamp::Development {
                base_tag: ChannelBase::Submitted("v3.0.0".into()),
                commit: Release::BASELINE_COMMIT.into(),
            },
        ))
    }

    #[test]
    fn decoded_stamps_distinguish_inconsistent_provenance() -> anyhow::Result<()> {
        BuildRejection::VersionMismatch.check_stamp(&Stamp::Tagged {
            tag: "v3.1.0+one".into(),
            version: "3.1.0+two".into(),
            commit: Release::BASELINE_COMMIT.into(),
            _released_at: None,
        })?;
        BuildRejection::InvalidCommit.check_stamp(&Stamp::Channel(ChannelStamp::Development {
            commit: Release::BASELINE_COMMIT.to_ascii_uppercase(),
            base_tag: ChannelBase::Unrecorded,
        }))?;
        BuildRejection::InvalidPreview.check_stamp(&Stamp::Channel(ChannelStamp::Preview {
            preview: "private-input/".into(),
            commit: Release::BASELINE_COMMIT.into(),
            base_tag: ChannelBase::Unrecorded,
        }))?;
        let stamp = Stamp::Tagged {
            tag: "v3.1.0".into(),
            version: "3.1.0".into(),
            commit: Release::BASELINE_COMMIT.into(),
            _released_at: None,
        };
        BuildRejection::MountMismatch.check_projection(BuildDocument {
            build_json: &serde_json::to_string(&stamp)?,
            mount: "/releases/v3.1.0-other/",
        })
    }

    impl ChannelBase {
        fn check_version(self, expected: SimpleBuildVersion) -> serde_json::Result<()> {
            let stamp = Stamp::Channel(ChannelStamp::Development {
                commit: Release::BASELINE_COMMIT.into(),
                base_tag: self,
            });
            let identification = BuildIdentification::from(BuildDocument {
                build_json: &serde_json::to_string(&stamp)?,
                mount: "/",
            });
            assert_eq!(
                SimpleReleaseBuild::from(identification),
                SimpleReleaseBuild::Development {
                    commit: Release::BASELINE_COMMIT.into(),
                    version: expected,
                }
            );
            Ok(())
        }
    }

    #[test]
    fn a_recorded_baseline_adds_version_evidence_without_changing_the_channel()
    -> serde_json::Result<()> {
        ChannelBase::Unrecorded.check_version(SimpleBuildVersion::Unknown)?;
        ChannelBase::Submitted("v3.0.1".into()).check_version(SimpleBuildVersion::Known {
            display: "3.0.1".into(),
            full: "3.0.1+git.26cd6aac9ffd".into(),
        })
    }
}
