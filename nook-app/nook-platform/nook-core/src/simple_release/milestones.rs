use super::SimpleReleaseMigration;
use crate::VaultGenerationFormat;
use serde_json::Value;
use std::collections::BTreeMap;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// The current staged draft follows every already-published release in the same
/// publisher snapshot. This relative order does not manufacture a timestamp.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Publication {
    Published(OffsetDateTime),
    Pending,
}

impl Publication {
    pub(super) fn from_catalog(
        released_at: &Value,
        pending: &Value,
        single_draft: bool,
    ) -> Option<Self> {
        match pending {
            Value::Bool(true) if single_draft && released_at.is_null() => Some(Self::Pending),
            Value::Null | Value::Bool(false) => {
                OffsetDateTime::parse(released_at.as_str()?, &Rfc3339)
                    .ok()
                    .map(Self::Published)
            }
            _ => None,
        }
    }
}

// An unknown or undated stable archive may predate a proposed milestone.
// Retain its exact link, but suppress claims about a first release we cannot prove.
pub(super) struct StableArchive {
    pub(super) target: Option<VaultGenerationFormat>,
    pub(super) publication: Option<Publication>,
    pub(super) tag: String,
}

impl StableArchive {
    pub(super) fn first_migrations(archives: &[Self]) -> BTreeMap<String, SimpleReleaseMigration> {
        let mut earliest = BTreeMap::<VaultGenerationFormat, &Self>::new();
        for archive in archives {
            if let (Some(target), Some(published)) = (archive.target, archive.publication) {
                earliest
                    .entry(target)
                    .and_modify(|first| {
                        if Some(published) < first.publication {
                            *first = archive;
                        }
                    })
                    .or_insert(archive);
            }
        }
        let mut milestones = BTreeMap::new();
        for (target, first) in earliest {
            let Some(from) = target.predecessor() else {
                continue;
            };
            let ambiguous = archives.iter().any(|other| {
                other.tag != first.tag
                    && (other.target.is_none() || other.target == Some(target))
                    && other
                        .publication
                        .is_none_or(|order| Some(order) <= first.publication)
            });
            if !ambiguous {
                milestones.insert(
                    first.tag.clone(),
                    SimpleReleaseMigration::Boundary { from, to: target },
                );
            }
        }
        milestones
    }
}
