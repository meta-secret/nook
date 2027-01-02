//! Validate the document independently of the archive. Catalog entries can
//! match a running build, but cannot establish its identity.
use super::{
    ChannelStamp, InvalidSimpleReleaseTag, Release, SimpleBuildVersion, SimpleReleaseBuild, Stamp,
};
use crate::JsonInputError;
use serde::Deserialize;
use std::borrow::Cow;

pub(super) struct BuildDocument<'a> {
    pub(super) build_json: &'a str,
    pub(super) mount: &'a str,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum BuildRejection {
    #[error("invalid Simple build document")]
    Document(#[from] JsonInputError),
    #[error("invalid Simple build tag")]
    Tag(#[from] InvalidSimpleReleaseTag),
    #[error("Simple build version differs from its tag")]
    VersionMismatch,
    #[error("invalid Simple build commit")]
    InvalidCommit(#[from] InvalidBuildCommit),
    #[error("invalid Simple preview identifier")]
    InvalidPreview,
    #[error("Simple build does not match its mount")]
    MountMismatch,
}

#[derive(Debug, thiserror::Error)]
#[error("invalid Simple source commit")]
pub(super) struct InvalidBuildCommit;

/// Catalog comparisons can borrow the input. The running build owns its commit.
#[derive(PartialEq, Eq)]
pub(super) struct BuildCommit<'a>(Cow<'a, str>);

impl<'a> TryFrom<Cow<'a, str>> for BuildCommit<'a> {
    type Error = InvalidBuildCommit;

    fn try_from(commit: Cow<'a, str>) -> Result<Self, Self::Error> {
        match commit.len() {
            40 if commit
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) =>
            {
                Ok(Self(commit))
            }
            _ => Err(InvalidBuildCommit),
        }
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

enum ChannelVersion {
    Unrecorded,
    BasedOn(Release),
}

impl TryFrom<ChannelBase> for ChannelVersion {
    type Error = InvalidSimpleReleaseTag;

    fn try_from(base: ChannelBase) -> Result<Self, Self::Error> {
        match base {
            ChannelBase::Unrecorded => Ok(Self::Unrecorded),
            ChannelBase::Submitted(tag) => Ok(Self::BasedOn(Release::try_from(tag)?)),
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
        let stamp = serde_json::from_str(document.build_json).map_err(JsonInputError::from)?;
        let mount = BuildMount::try_from(document.mount)?;
        Ok(Self { stamp, mount })
    }
}

struct StampedVersion<'a> {
    version: String,
    mount: BuildMount<'a>,
}

impl Release {
    fn confirm_version(self, stamp: StampedVersion<'_>) -> Result<Self, BuildRejection> {
        let Self(parsed) = &self;
        match stamp.version {
            version if version == parsed.to_string() => {}
            _ => return Err(BuildRejection::VersionMismatch),
        };
        let path = self.path();
        match stamp.mount {
            BuildMount::Current => {}
            BuildMount::Pinned(value)
                if value.starts_with(&path) || value == path.trim_end_matches('/') => {}
            BuildMount::Pinned(_) => return Err(BuildRejection::MountMismatch),
        }
        Ok(self)
    }
}

/// A catalog candidate has passed both the tag and commit parsers.
pub(super) struct CatalogBuild<'a> {
    pub(super) release: &'a Release,
    pub(super) commit: BuildCommit<'a>,
}

enum BuildProvenance {
    Tagged(Release),
    Channel {
        channel: BuildChannel,
        base: ChannelVersion,
    },
}

enum BuildChannel {
    Development,
    Preview(String),
}

/// The running build has a valid commit and either a mounted release or
/// an admitted channel. An unknown public build cannot supply this evidence.
pub(super) struct IdentifiedBuild {
    commit: BuildCommit<'static>,
    provenance: BuildProvenance,
}

impl TryFrom<MountedStamp<'_>> for IdentifiedBuild {
    type Error = BuildRejection;

    fn try_from(document: MountedStamp<'_>) -> Result<Self, Self::Error> {
        let MountedStamp { stamp, mount } = document;
        match stamp {
            Stamp::Tagged {
                tag,
                version,
                commit,
                ..
            } => {
                let commit = BuildCommit::try_from(Cow::Owned(commit))?;
                let release =
                    Release::try_from(tag)?.confirm_version(StampedVersion { version, mount })?;
                Ok(Self {
                    commit,
                    provenance: BuildProvenance::Tagged(release),
                })
            }
            Stamp::Channel(_) if matches!(mount, BuildMount::Pinned(_)) => {
                Err(BuildRejection::MountMismatch)
            }
            Stamp::Channel(ChannelStamp::Development { commit, base_tag }) => Ok(Self {
                commit: BuildCommit::try_from(Cow::Owned(commit))?,
                provenance: BuildProvenance::Channel {
                    channel: BuildChannel::Development,
                    base: ChannelVersion::try_from(base_tag)?,
                },
            }),
            Stamp::Channel(ChannelStamp::Preview {
                preview,
                commit,
                base_tag,
            }) => {
                let commit = BuildCommit::try_from(Cow::Owned(commit))?;
                let channel = match preview {
                    name if Stamp::valid_preview(&name) => BuildChannel::Preview(name),
                    _ => return Err(BuildRejection::InvalidPreview),
                };
                Ok(Self {
                    commit,
                    provenance: BuildProvenance::Channel {
                        channel,
                        base: ChannelVersion::try_from(base_tag)?,
                    },
                })
            }
        }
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
    pub(super) fn activity(&self, candidate: &CatalogBuild<'_>) -> ReleaseActivity {
        match self {
            Self::Identified(IdentifiedBuild {
                provenance: BuildProvenance::Tagged(release),
                commit,
            }) if release == candidate.release && commit == &candidate.commit => {
                ReleaseActivity::Running
            }
            Self::Identified(_) | Self::Unknown(_) | Self::NotRequested => {
                ReleaseActivity::Inactive
            }
        }
    }
}

impl From<BuildIdentification> for SimpleReleaseBuild {
    fn from(identification: BuildIdentification) -> Self {
        match identification {
            BuildIdentification::Identified(IdentifiedBuild {
                commit,
                provenance: BuildProvenance::Tagged(release),
            }) => release.publish_tag(commit),
            BuildIdentification::Identified(IdentifiedBuild {
                commit,
                provenance: BuildProvenance::Channel { channel, base },
            }) => {
                let version = match base {
                    ChannelVersion::Unrecorded => SimpleBuildVersion::Unknown,
                    ChannelVersion::BasedOn(release) => release.channel_version(&commit),
                };
                commit.publish_channel(ChannelDisplay { channel, version })
            }
            BuildIdentification::Unknown(
                BuildRejection::Document(_)
                | BuildRejection::Tag(_)
                | BuildRejection::VersionMismatch
                | BuildRejection::InvalidCommit(_)
                | BuildRejection::InvalidPreview
                | BuildRejection::MountMismatch,
            )
            | BuildIdentification::NotRequested => Self::Unknown,
        }
    }
}

// These fields belong only to the final switcher projection.
struct TagDisplay {
    tag: String,
    version: SimpleBuildVersion,
}

struct ChannelDisplay {
    channel: BuildChannel,
    version: SimpleBuildVersion,
}

struct ChannelVersionPrefix {
    display: String,
    full_prefix: String,
}

impl Release {
    fn publish_tag(self, commit: BuildCommit<'static>) -> SimpleReleaseBuild {
        let Self(version) = self;
        let display = version.to_string();
        commit.publish_tag(TagDisplay {
            tag: format!("v{display}"),
            version: SimpleBuildVersion::Known {
                full: display.clone(),
                display,
            },
        })
    }

    fn channel_version(&self, commit: &BuildCommit<'_>) -> SimpleBuildVersion {
        let Self(version) = self;
        let separator = match version.build.as_str() {
            "" => "+",
            _ => ".",
        };
        commit.append_revision(ChannelVersionPrefix {
            display: version.to_string(),
            full_prefix: format!("{version}{separator}git."),
        })
    }
}

impl BuildCommit<'_> {
    fn append_revision(&self, version: ChannelVersionPrefix) -> SimpleBuildVersion {
        let Self(commit) = self;
        SimpleBuildVersion::Known {
            display: version.display,
            full: format!("{}{commit:.12}", version.full_prefix),
        }
    }

    fn publish_tag(self, display: TagDisplay) -> SimpleReleaseBuild {
        let Self(commit) = self;
        SimpleReleaseBuild::Tagged {
            tag: display.tag,
            version: display.version,
            commit: commit.into_owned(),
        }
    }

    fn publish_channel(self, display: ChannelDisplay) -> SimpleReleaseBuild {
        let Self(commit) = self;
        let commit = commit.into_owned();
        let ChannelDisplay { channel, version } = display;
        match channel {
            BuildChannel::Development => SimpleReleaseBuild::Development { commit, version },
            BuildChannel::Preview(preview) => SimpleReleaseBuild::Preview {
                preview,
                commit,
                version,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::JsonFailure;
    use serde_json::error::Category;
    use std::error::Error;

    impl BuildDocument<'_> {
        fn check_document_error(self, expected: Category) -> anyhow::Result<()> {
            let identification = BuildIdentification::from(self);
            let BuildIdentification::Unknown(rejection @ BuildRejection::Document(_)) =
                &identification
            else {
                anyhow::bail!("expected a build document error");
            };
            let Some(input) = rejection
                .source()
                .and_then(|source| source.downcast_ref::<JsonInputError>())
            else {
                anyhow::bail!("missing JSON input error");
            };
            let Some(cause) = input.source() else {
                anyhow::bail!("missing safe JSON cause");
            };
            match expected {
                Category::Syntax | Category::Eof => {
                    let Some(parser) = cause.downcast_ref::<serde_json::Error>() else {
                        anyhow::bail!("missing parser error");
                    };
                    assert_eq!(parser.classify(), expected);
                }
                Category::Data => {
                    assert!(matches!(input, JsonInputError::Rejected(JsonFailure::Data)));
                    assert_eq!(
                        cause.downcast_ref::<JsonFailure>(),
                        Some(&JsonFailure::Data)
                    );
                }
                Category::Io => anyhow::bail!("a borrowed JSON document does not perform I/O"),
            }
            assert!(cause.source().is_none());
            assert!(!format!("{rejection:?}").contains("private-input"));
            assert!(!input.to_string().contains("private-input"));
            assert!(!cause.to_string().contains("private-input"));
            assert_eq!(
                SimpleReleaseBuild::from(identification),
                SimpleReleaseBuild::Unknown
            );
            Ok(())
        }
    }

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
            assert!(!format!("{rejection:?}").contains("private-input"));
            assert!(!rejection.to_string().contains("private-input"));
            match self {
                Self::Tag(tag) => {
                    assert!(matches!(rejection, Self::Tag(_)));
                    assert_eq!(
                        rejection
                            .source()
                            .and_then(|source| source.downcast_ref::<InvalidSimpleReleaseTag>()),
                        Some(&tag)
                    );
                }
                Self::InvalidCommit(_) => {
                    assert!(matches!(rejection, Self::InvalidCommit(_)));
                    assert!(
                        rejection
                            .source()
                            .is_some_and(|source| source.is::<InvalidBuildCommit>())
                    );
                }
                Self::VersionMismatch => assert!(matches!(rejection, Self::VersionMismatch)),
                Self::InvalidPreview => assert!(matches!(rejection, Self::InvalidPreview)),
                Self::MountMismatch => assert!(matches!(rejection, Self::MountMismatch)),
                Self::Document(_) => anyhow::bail!("a decoded stamp cannot cause a JSON error"),
            }
            assert_eq!(
                SimpleReleaseBuild::from(identification),
                SimpleReleaseBuild::Unknown
            );
            Ok(())
        }
    }

    #[test]
    fn malformed_documents_retain_only_safe_causes() -> anyhow::Result<()> {
        BuildDocument {
            build_json: "{!",
            mount: "/",
        }
        .check_document_error(Category::Syntax)?;
        BuildDocument {
            build_json: "{",
            mount: "/",
        }
        .check_document_error(Category::Eof)?;
        BuildDocument {
            build_json: r#"{"channel":"private-input"}"#,
            mount: "/",
        }
        .check_document_error(Category::Data)
    }

    #[test]
    fn rejected_tags_retain_safe_causes() -> anyhow::Result<()> {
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
        BuildRejection::InvalidCommit(InvalidBuildCommit).check_stamp(&Stamp::Channel(
            ChannelStamp::Development {
                commit: Release::BASELINE_COMMIT.to_ascii_uppercase(),
                base_tag: ChannelBase::Unrecorded,
            },
        ))?;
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
