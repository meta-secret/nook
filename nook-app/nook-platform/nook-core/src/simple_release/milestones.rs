use super::catalog::{ArchiveFormat, DraftCount};
use super::{Entry, SimpleReleaseMigration};
use crate::VaultGenerationFormat;
use serde_json::Value;
use std::collections::BTreeMap;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// A unique staged draft follows published releases without acquiring a timestamp.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Publication {
    Published(OffsetDateTime),
    Pending,
}

#[derive(Clone, Copy)]
pub(super) enum PublicationEvidence {
    Ordered(Publication),
    Unknown,
}

impl Publication {
    pub(super) fn classify(entry: &Entry, drafts: DraftCount) -> PublicationEvidence {
        use PublicationEvidence::{Ordered, Unknown};
        match &entry.publication_pending {
            Value::Bool(true)
                if matches!(drafts, DraftCount::Single) && entry.released_at.is_null() =>
            {
                Ordered(Self::Pending)
            }
            Value::Null | Value::Bool(false) => {
                let Value::String(date) = &entry.released_at else {
                    return Unknown;
                };
                match OffsetDateTime::parse(date, &Rfc3339) {
                    Ok(date) => Ordered(Self::Published(date)),
                    Err(_) => Unknown,
                }
            }
            _ => Unknown,
        }
    }
}

pub(super) struct StableArchive<'a> {
    pub(super) target: ArchiveFormat,
    pub(super) publication: PublicationEvidence,
    pub(super) tag: &'a str,
}

/// A candidate can only exist for a known format with comparable publication evidence.
struct FirstPublication<'a> {
    tag: &'a str,
    order: Publication,
}

impl<'a> StableArchive<'a> {
    pub(super) fn first_migrations(archives: &[Self]) -> BTreeMap<&'a str, SimpleReleaseMigration> {
        let mut earliest = BTreeMap::<VaultGenerationFormat, FirstPublication<'a>>::new();
        for archive in archives {
            let ArchiveFormat::Known(target) = archive.target else {
                continue;
            };
            let PublicationEvidence::Ordered(order) = archive.publication else {
                continue;
            };
            match earliest.get(&target) {
                Some(first) if first.order <= order => {}
                Some(_) | None => {
                    earliest.insert(
                        target,
                        FirstPublication {
                            tag: archive.tag,
                            order,
                        },
                    );
                }
            }
        }
        let mut milestones = BTreeMap::new();
        for (target, first) in earliest {
            let Some(from) = target.predecessor() else {
                continue;
            };
            // Undated archives or unrecognized chains may predate this candidate.
            let None = archives.iter().find(|other| {
                other.tag != first.tag
                    && (other.target == ArchiveFormat::Unverified || other.target == ArchiveFormat::Known(target))
                    && !matches!(other.publication, PublicationEvidence::Ordered(order) if order > first.order)
            }) else { continue };
            milestones.insert(
                first.tag,
                SimpleReleaseMigration::Boundary { from, to: target },
            );
        }
        milestones
    }
}
