//! Decisions for one physical copy. Only a corroborated archived reader or
//! the compiled reader can enter a header check. A migration recommendation
//! additionally proves that the intervening destinations are unused.
use super::guidance::ArchiveDestination;
use super::{
    HeaderProfile, SimpleCompatibilityContext, SimpleKeyringHeader, SimpleLocalContents,
    SimpleLocalGeneration, SimpleLocalMigration, SimpleLocalState, SimpleReleaseCapabilities,
};
use crate::simple_release::catalog::{RankedArchive, RankedCatalog, ReaderSource};
use crate::simple_release::{Entry, SimpleReleaseRow};
use crate::{JsonInputError, VaultGenerationFormat};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::slice;

pub(super) enum ReaderCatalog {
    Unavailable,
    Reviewed(Vec<ArchiveReader>),
}

impl<'a> IntoIterator for &'a ReaderCatalog {
    type Item = &'a ArchiveReader;
    type IntoIter = slice::Iter<'a, ArchiveReader>;

    fn into_iter(self) -> Self::IntoIter {
        match self {
            ReaderCatalog::Reviewed(readers) => readers.iter(),
            ReaderCatalog::Unavailable => [].iter(),
        }
    }
}

pub(super) struct ArchiveReader {
    row: SimpleReleaseRow,
    evidence: ReaderEvidence,
}

impl<'a> From<&'a ArchiveReader> for &'a SimpleReleaseRow {
    fn from(reader: &'a ArchiveReader) -> Self {
        &reader.row
    }
}

enum ReaderEvidence {
    Verified(VerifiedReader),
    Unverified,
}

struct VerifiedReader {
    profile: SimpleReleaseCapabilities,
}

/// Published digests use canonical lower-case hex with no surrounding whitespace.
#[derive(Deserialize, PartialEq, Eq)]
#[serde(try_from = "String")]
struct ArchiveDigest(String);

#[derive(Debug, thiserror::Error)]
#[error("invalid archive source digest")]
struct InvalidArchiveDigest;

impl TryFrom<String> for ArchiveDigest {
    type Error = InvalidArchiveDigest;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        match text.as_bytes() {
            bytes
                if bytes.len() == 64
                    && bytes
                        .iter()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b)) =>
            {
                Ok(Self(text))
            }
            _ => Err(InvalidArchiveDigest),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublishedEvidence<'a> {
    tag: &'a str,
    commit: &'a str,
    path: &'a str,
    source_sha256: ArchiveDigest,
}

#[derive(Deserialize)]
struct HistoricalReader {
    tag: String,
    commit: String,
    path: String,
    sources: Vec<ArchiveDigest>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoricalReaders {
    vault_capabilities: SimpleReleaseCapabilities,
    readers: Vec<HistoricalReader>,
}

struct ReaderClaim<'a> {
    entry: &'a Entry,
    profile: SimpleReleaseCapabilities,
    digest: ArchiveDigest,
}

#[derive(Debug, thiserror::Error)]
enum ReaderClaimError {
    #[error("unverified reader capabilities")]
    Unverified,
    #[error("invalid reader capabilities")]
    Capabilities(#[source] JsonInputError),
    #[error("invalid archive digest")]
    Digest(#[source] JsonInputError),
}

impl<'a> TryFrom<&RankedArchive<'a>> for ReaderClaim<'a> {
    type Error = ReaderClaimError;

    fn try_from(listing: &RankedArchive<'a>) -> Result<Self, Self::Error> {
        let ReaderSource::Identified { entry, target } = ReaderSource::from(listing) else {
            return Err(ReaderClaimError::Unverified);
        };
        let profile = match SimpleReleaseCapabilities::deserialize(&entry.vault_capabilities) {
            Ok(profile) if profile == profile.reader_profile.capabilities(target) => profile,
            Ok(_) => return Err(ReaderClaimError::Unverified),
            Err(error) => return Err(ReaderClaimError::Capabilities(error.into())),
        };
        let digest = ArchiveDigest::deserialize(&entry.source_sha256)
            .map_err(|error| ReaderClaimError::Digest(error.into()))?;
        Ok(Self {
            entry,
            profile,
            digest,
        })
    }
}

impl HistoricalReaders {
    fn examine(&self, listing: RankedArchive<'_>) -> ArchiveReader {
        let evidence = match ReaderClaim::try_from(&listing) {
            Ok(claim) => self.verify(claim),
            Err(_) => ReaderEvidence::Unverified,
        };
        ArchiveReader {
            row: listing.into(),
            evidence,
        }
    }

    fn verify(&self, claim: ReaderClaim<'_>) -> ReaderEvidence {
        let ReaderClaim {
            entry,
            digest,
            profile,
        } = claim;
        match &entry.vault_capability_evidence {
            Value::Null => {}
            report => match PublishedEvidence::deserialize(report) {
                Ok(proof)
                    if proof.tag == entry.tag
                        && proof.commit == entry.commit
                        && proof.path == entry.path
                        && proof.source_sha256 == digest => {}
                Ok(_) | Err(_) => return ReaderEvidence::Unverified,
            },
        }

        // Original binaries predate embedded reports. Their pinned identities
        // remain authoritative even when a new tag reuses a measured digest.
        match self
            .readers
            .iter()
            .find(|reader| reader.tag == entry.tag || reader.sources.contains(&digest))
        {
            Some(original)
                if original.tag == entry.tag
                    && original.commit == entry.commit
                    && original.path == entry.path
                    && original.sources.contains(&digest)
                    && self.vault_capabilities == profile => {}
            None if !entry.vault_capability_evidence.is_null() => {}
            Some(_) | None => return ReaderEvidence::Unverified,
        }
        ReaderEvidence::Verified(VerifiedReader { profile })
    }
}

impl RankedCatalog<'_> {
    pub(super) fn review(self, context: &SimpleCompatibilityContext) -> ReaderCatalog {
        let Ok(historical) =
            serde_json::from_str::<HistoricalReaders>(include_str!("../historical-readers.json"))
        else {
            return ReaderCatalog::Unavailable;
        };
        let mut readers = Vec::new();
        for listing in self {
            match context.destination((&listing).into()) {
                ArchiveDestination::FailedBuild => {}
                ArchiveDestination::Candidate => readers.push(historical.examine(listing)),
            }
        }
        ReaderCatalog::Reviewed(readers)
    }
}

pub(super) struct CopyReview<'a> {
    pub(super) generation: &'a SimpleLocalGeneration,
    pub(super) observed: &'a BTreeMap<VaultGenerationFormat, SimpleLocalGeneration>,
}

/// The source and reader are kept together from header matching through
/// destination selection. No caller can substitute another generation.
struct ReadableSource<'a> {
    copy: &'a CopyReview<'a>,
    reader: &'a VerifiedReader,
}

pub(super) enum ReaderVerdict {
    Direct,
    Migration(VaultGenerationFormat),
    Incompatible,
    Unknown,
}

enum ReaderRefusal {
    Incompatible,
    InsufficientEvidence,
}

impl From<ReaderRefusal> for ReaderVerdict {
    fn from(reason: ReaderRefusal) -> Self {
        match reason {
            ReaderRefusal::Incompatible => Self::Incompatible,
            ReaderRefusal::InsufficientEvidence => Self::Unknown,
        }
    }
}

impl ArchiveReader {
    pub(super) fn assess(&self, copy: &CopyReview<'_>) -> ReaderVerdict {
        match &self.evidence {
            ReaderEvidence::Verified(reader) => reader.assess(copy),
            ReaderEvidence::Unverified => ReaderVerdict::Unknown,
        }
    }
}

impl CopyReview<'_> {
    pub(super) fn compiled(&self, format: VaultGenerationFormat) -> ReaderVerdict {
        VerifiedReader {
            profile: SimpleReleaseCapabilities::from(format),
        }
        .assess(self)
    }
}

impl VerifiedReader {
    fn assess(&self, copy: &CopyReview<'_>) -> ReaderVerdict {
        match self.admit(copy) {
            Ok(source) => source.resolve(),
            Err(reason) => reason.into(),
        }
    }

    fn admit<'a>(&'a self, copy: &'a CopyReview<'_>) -> Result<ReadableSource<'a>, ReaderRefusal> {
        use HeaderProfile::{BrowserKeyringV1, BrowserKeyringV2};
        use SimpleKeyringHeader::{Absent, Other, PasskeyV1, Unknown, V2};
        let generation = copy.generation;
        let (SimpleLocalState::Active | SimpleLocalState::Retained) = generation.state else {
            return Err(ReaderRefusal::InsufficientEvidence);
        };
        let passkey_v1_reader = match self.profile.reader_profile {
            BrowserKeyringV1 => VaultGenerationFormat::Baseline,
            BrowserKeyringV2 => VaultGenerationFormat::Isolated,
        };
        match generation.contents {
            SimpleLocalContents::Vault if generation.keyring == Absent => {}
            SimpleLocalContents::Keyring | SimpleLocalContents::VaultAndKeyring => {
                match generation.keyring {
                    V2 if self.profile.reader_profile == BrowserKeyringV2 => {}
                    PasskeyV1
                        if generation.format == VaultGenerationFormat::Baseline
                            && self.profile.direct == passkey_v1_reader => {}
                    Absent | Unknown => return Err(ReaderRefusal::InsufficientEvidence),
                    V2 | PasskeyV1 | Other(_) => return Err(ReaderRefusal::Incompatible),
                }
            }
            SimpleLocalContents::Vault
            | SimpleLocalContents::Other
            | SimpleLocalContents::None
            | SimpleLocalContents::Unknown => return Err(ReaderRefusal::InsufficientEvidence),
        }
        Ok(ReadableSource { copy, reader: self })
    }
}

impl ReadableSource<'_> {
    fn resolve(self) -> ReaderVerdict {
        let source = self.copy.generation.format;
        match self.reader.profile.direct {
            direct if direct == source => ReaderVerdict::Direct,
            target if self.reader.profile.migration_sources.contains(&source) => {
                self.review_migration(target)
            }
            _ => ReaderVerdict::Incompatible,
        }
    }

    fn review_migration(self, target: VaultGenerationFormat) -> ReaderVerdict {
        let source = self.copy.generation;
        // The reader prioritizes its own namespace and then the newest live predecessor.
        let lineage = target.lineage();
        for format in lineage
            .formats()
            .iter()
            .rev()
            .take_while(|format| **format != source.format)
        {
            let Some(peer) = self.copy.observed.get(format) else {
                return ReaderVerdict::Unknown;
            };
            match peer.state {
                SimpleLocalState::Active | SimpleLocalState::Retained => {
                    return ReaderVerdict::Incompatible;
                }
                SimpleLocalState::Retired
                    if peer.contents == SimpleLocalContents::None
                        && peer.keyring == SimpleKeyringHeader::Absent =>
                {
                    return ReaderVerdict::Incompatible;
                }
                SimpleLocalState::Missing | SimpleLocalState::Empty
                    if peer.contents == SimpleLocalContents::None
                        && peer.keyring == SimpleKeyringHeader::Absent => {}
                SimpleLocalState::Missing
                | SimpleLocalState::Empty
                | SimpleLocalState::Retired
                | SimpleLocalState::Staged
                | SimpleLocalState::Unknown => return ReaderVerdict::Unknown,
            }
        }
        match source.migration {
            SimpleLocalMigration::NoKnownBlocker if source.state == SimpleLocalState::Active => {
                ReaderVerdict::Migration(target)
            }
            SimpleLocalMigration::NoKnownBlocker
            | SimpleLocalMigration::Blocked
            | SimpleLocalMigration::Unknown => ReaderVerdict::Unknown,
        }
    }
}
