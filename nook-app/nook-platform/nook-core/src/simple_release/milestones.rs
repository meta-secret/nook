use super::SimpleReleaseMigration;
use crate::VaultGenerationFormat;
use std::collections::BTreeMap;
use time::OffsetDateTime;

// An unknown or undated stable archive may predate a proposed milestone.
// Retain its exact link, but suppress claims about a first release we cannot prove.
pub(super) struct StableArchive {
    pub(super) target: Option<VaultGenerationFormat>,
    pub(super) published: Option<OffsetDateTime>,
    pub(super) tag: String,
}

impl StableArchive {
    pub(super) fn first_migrations(archives: &[Self]) -> BTreeMap<String, SimpleReleaseMigration> {
        let mut earliest = BTreeMap::<VaultGenerationFormat, &Self>::new();
        for archive in archives {
            if let (Some(target), Some(published)) = (archive.target, archive.published) {
                earliest
                    .entry(target)
                    .and_modify(|first| {
                        if Some(published) < first.published {
                            *first = archive;
                        }
                    })
                    .or_insert(archive);
            }
        }
        let mut milestones = BTreeMap::new();
        for (target, first) in earliest {
            let Some(from) = target.lineage().predecessor() else {
                continue;
            };
            let ambiguous = archives.iter().any(|other| {
                other.tag != first.tag
                    && (other.target.is_none() || other.target == Some(target))
                    && other
                        .published
                        .is_none_or(|date| Some(date) <= first.published)
            });
            if !ambiguous {
                milestones.insert(
                    first.tag.clone(),
                    SimpleReleaseMigration { from, to: target },
                );
            }
        }
        milestones
    }
}
