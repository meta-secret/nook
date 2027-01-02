//! Reconcile admitted vault projections, preferring a common checkpoint over
//! scalar version ordering. Preserve the original encoding for all writes.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::{cmp::Ordering, fmt, sync::Arc};

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use sha2::{Digest, Sha256};

use crate::{
    StoreId, StoreRevision, StoredVaultYaml, VaultFormatDocument, VaultSyncError, VaultVersion,
};

/// The four public labels shared by the comparison API and provider reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "snake_case")]
pub enum VaultSyncAction {
    Unchanged,
    AdoptRemote,
    PushLocal,
    Conflict,
}

/// An assigned vault projection admitted by the storage reader. Only the
/// original encoding and the revision used by sync survive admission.
///
/// ```compile_fail,E0277
/// use nook_core::VaultSyncBlob;
/// let unchecked: VaultSyncBlob = String::new().into();
/// ```
/// ```compile_fail,E0277
/// use nook_core::{StoredVaultYaml, VaultSyncBlob};
/// let unchecked = |yaml: StoredVaultYaml| -> VaultSyncBlob { yaml.into() };
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct VaultSyncBlob(Arc<SyncProjection>);

#[derive(PartialEq, Eq)]
struct SyncProjection {
    original: StoredVaultYaml,
    revision: VaultRevision,
}

#[derive(PartialEq, Eq)]
pub(crate) struct VaultRevision {
    pub(crate) store_id: StoreId,
    pub(crate) version: VaultVersion,
}

impl TryFrom<StoredVaultYaml> for VaultSyncBlob {
    type Error = VaultSyncError;

    fn try_from(original: StoredVaultYaml) -> Result<Self, Self::Error> {
        let document = VaultFormatDocument::from(&original);
        let revision = VaultRevision::try_from(document)?;
        Ok(Self(Arc::new(SyncProjection { original, revision })))
    }
}

impl fmt::Debug for VaultSyncBlob {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("VaultSyncBlob([REDACTED])")
    }
}

impl<'a> From<&'a VaultSyncBlob> for VaultFormatDocument<'a> {
    fn from(VaultSyncBlob(projection): &'a VaultSyncBlob) -> Self {
        Self::from(&projection.original)
    }
}

/// Only a store can be empty. Writes require an assigned projection.
#[derive(Clone, Debug, Default, PartialEq, Eq, derive_more::From)]
pub enum VaultSyncSnapshot {
    #[default]
    Empty,
    Stored(VaultSyncBlob),
}

impl TryFrom<String> for VaultSyncSnapshot {
    type Error = VaultSyncError;

    fn try_from(input: String) -> Result<Self, Self::Error> {
        match input.trim() {
            "" => Ok(Self::Empty),
            _ => Ok(Self::Stored(VaultSyncBlob::try_from(input)?)),
        }
    }
}

impl VaultSyncSnapshot {
    /// The published checkpoint for an absent projection is the empty digest.
    #[must_use]
    pub fn content_hash(&self) -> VaultContentHash {
        match self {
            Self::Empty => VaultContentHash::finish(Sha256::new()),
            Self::Stored(blob) => blob.content_hash(),
        }
    }
}

pub(crate) enum ProjectionMatch {
    Identical,
    Changed,
}

impl From<&VaultSyncBlob> for VaultVersion {
    fn from(VaultSyncBlob(projection): &VaultSyncBlob) -> Self {
        projection.revision.version
    }
}

impl VaultSyncBlob {
    #[must_use]
    pub fn content_hash(&self) -> VaultContentHash {
        let Self(projection) = self;
        let mut state = Sha256::new();
        projection.original.hash_trimmed(&mut state);
        VaultContentHash::finish(state)
    }

    pub(crate) fn compare(&self, remote: &Self) -> Result<ProjectionMatch, VaultSyncError> {
        let Self(local) = self;
        let Self(other) = remote;
        remote.require_store(&local.revision.store_id)?;
        Ok(local.original.compare_trimmed(&other.original))
    }

    pub(crate) fn require_store(&self, expected: &StoreId) -> Result<(), VaultSyncError> {
        let Self(projection) = self;
        match &projection.revision.store_id {
            actual if actual == expected => Ok(()),
            actual => Err(VaultSyncError::StoreIdMismatch {
                local_store: expected.clone(),
                remote_store: actual.clone(),
            }),
        }
    }
}

/// A computed content fingerprint, never an authorization credential.
/// Only the published string encoding is available to external consumers.
///
/// ```compile_fail,E0277
/// use nook_core::VaultContentHash;
/// let extract = |hash: VaultContentHash| -> String { hash.into() };
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct VaultContentHash(StoredCheckpointText);

impl VaultContentHash {
    fn finish(state: Sha256) -> Self {
        Self(StoredCheckpointText(hex::encode(state.finalize())))
    }
}

/// The existing checkpoint wire field is text. A provider can report a
/// non-digest value, which must never be mistaken for a computed fingerprint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify, derive_more::From)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct StoredCheckpointText(String);

impl From<&str> for StoredCheckpointText {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl From<VaultContentHash> for StoredCheckpointText {
    fn from(VaultContentHash(checkpoint): VaultContentHash) -> Self {
        checkpoint
    }
}

/// Only nonblank normalized text can identify a common ancestor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderCheckpointText(StoredCheckpointText);

impl PartialEq<VaultContentHash> for ProviderCheckpointText {
    fn eq(&self, VaultContentHash(digest): &VaultContentHash) -> bool {
        let Self(checkpoint) = self;
        checkpoint == digest
    }
}

/// A blank checkpoint means no ancestry information. Any nonblank provider
/// value must match a fingerprint exactly to identify an unchanged side.
/// Provider text cannot stand in for a computed digest.
///
/// ```compile_fail,E0308
/// use nook_core::{CommonContentHash, VaultContentHash};
/// if let CommonContentHash::Known(value) = CommonContentHash::from("invalid") {
///     let _: VaultContentHash = value;
/// }
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CommonContentHash {
    #[default]
    Unknown,
    Known(ProviderCheckpointText),
}

impl From<VaultContentHash> for CommonContentHash {
    fn from(hash: VaultContentHash) -> Self {
        Self::Known(ProviderCheckpointText(hash.into()))
    }
}

impl From<&StoredCheckpointText> for CommonContentHash {
    fn from(StoredCheckpointText(text): &StoredCheckpointText) -> Self {
        Self::from(String::as_str(text))
    }
}

impl From<&str> for CommonContentHash {
    fn from(raw: &str) -> Self {
        match raw.trim() {
            "" => Self::Unknown,
            text => Self::Known(ProviderCheckpointText(text.into())),
        }
    }
}

/// An assigned local projection with its provider observation.
#[derive(Debug)]
pub struct LocalVaultBlob {
    pub content: VaultSyncBlob,
    pub revision: StoreRevision,
}

/// An assigned remote projection with its provider observation.
#[derive(Debug)]
pub struct RemoteVaultBlob {
    pub content: VaultSyncBlob,
    pub revision: StoreRevision,
}

/// Only populated stores enter the revision comparison.
#[derive(Debug)]
pub struct VaultSyncComparison {
    pub local: LocalVaultBlob,
    pub remote: RemoteVaultBlob,
}

impl VaultSyncComparison {
    pub fn decide(&self, common: CommonContentHash) -> Result<VaultSyncAction, VaultSyncError> {
        let local = &self.local.content;
        let remote = &self.remote.content;
        Ok(match local.compare(remote)? {
            ProjectionMatch::Identical => VaultSyncAction::Unchanged,
            ProjectionMatch::Changed => SameStoreRevisions { local, remote }.decide(common),
        })
    }
}

struct SameStoreRevisions<'a> {
    local: &'a VaultSyncBlob,
    remote: &'a VaultSyncBlob,
}

/// A version tie matters only when ancestry does not select a branch.
enum VersionTie {
    MatchingHashes,
    DifferentHashes,
}

enum VaultAncestry {
    LocalAtBase,
    RemoteAtBase,
    Diverged,
    CompareVersions(VersionTie),
}

impl SameStoreRevisions<'_> {
    fn ancestry(&self, common: CommonContentHash) -> VaultAncestry {
        let Self { local, remote } = self;
        let local_hash = local.content_hash();
        let remote_hash = remote.content_hash();
        match common {
            CommonContentHash::Unknown | CommonContentHash::Known(_)
                if local_hash == remote_hash =>
            {
                VaultAncestry::CompareVersions(VersionTie::MatchingHashes)
            }
            CommonContentHash::Unknown => {
                VaultAncestry::CompareVersions(VersionTie::DifferentHashes)
            }
            CommonContentHash::Known(base) if base == local_hash => VaultAncestry::LocalAtBase,
            CommonContentHash::Known(base) if base == remote_hash => VaultAncestry::RemoteAtBase,
            CommonContentHash::Known(_) => VaultAncestry::Diverged,
        }
    }

    fn decide(&self, common: CommonContentHash) -> VaultSyncAction {
        let Self { local, remote } = self;
        match self.ancestry(common) {
            VaultAncestry::LocalAtBase => VaultSyncAction::AdoptRemote,
            VaultAncestry::RemoteAtBase => VaultSyncAction::PushLocal,
            VaultAncestry::Diverged => {
                tracing::warn!(
                    scope = "vault-sync",
                    "vault blobs diverged from the last common content hash"
                );
                VaultSyncAction::Conflict
            }
            VaultAncestry::CompareVersions(tie) => {
                let action = match VaultVersion::from(*local).cmp(&VaultVersion::from(*remote)) {
                    Ordering::Less => VaultSyncAction::AdoptRemote,
                    Ordering::Greater => VaultSyncAction::PushLocal,
                    Ordering::Equal => tie.into(),
                };
                tracing::debug!(scope = "vault-sync", ?action, "reconciled vault versions");
                action
            }
        }
    }
}

impl From<VersionTie> for VaultSyncAction {
    fn from(tie: VersionTie) -> Self {
        match tie {
            VersionTie::MatchingHashes => Self::Unchanged,
            VersionTie::DifferentHashes => Self::Conflict,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::SampleVault;
    use crate::{
        AppKey, GenesisMembersRecordsRequest, MemoryVaultStore, PreparedVaultSync,
        VaultFormatError, VaultKeys, VaultMember, VaultRecordError, VaultRecordSet, VaultSyncPair,
        VaultVersionWrite,
    };

    #[test]
    fn malformed_input_cannot_become_a_sync_document() {
        for invalid in ["not a vault", "version: [", "version: V1\ndata: {}"] {
            assert!(matches!(
                VaultSyncBlob::try_from(invalid.to_owned()),
                Err(VaultSyncError::VaultFormat(
                    VaultFormatError::YamlMissingSections
                ))
            ));
            assert!(matches!(
                VaultSyncSnapshot::try_from(invalid.to_owned()),
                Err(VaultSyncError::VaultFormat(
                    VaultFormatError::YamlMissingSections
                ))
            ));
        }
    }

    #[test]
    fn sync_accepts_leading_yaml_comments_and_preserves_the_original_content() -> anyhow::Result<()>
    {
        let original = include_str!("../../fixtures/nook-projection.example.yaml");
        let plain = VaultSyncBlob::try_from(original.to_owned())?;
        let annotated = VaultSyncBlob::try_from(format!("# provider annotation\n{original}"))?;
        assert_eq!(VaultVersion::from(&annotated), VaultVersion::from(&plain));
        assert!(matches!(
            annotated.compare(&plain)?,
            ProjectionMatch::Changed
        ));
        assert!(
            VaultFormatDocument::from(&annotated)
                .deserialize_yaml()?
                .eq(&VaultFormatDocument::from(&plain).deserialize_yaml()?),
            "the leading YAML comment changed the encrypted records"
        );
        Ok(())
    }

    #[test]
    fn classification_errors_cannot_disclose_the_undeclared_record_key() {
        // Corrupt a declaration in the generated, encrypted wire fixture.
        let malformed = include_str!("../../fixtures/nook-projection.example.yaml").replacen(
            "kind: secret, secret: {version: V1, data: api-key}",
            "kind: undeclared",
            1,
        );
        assert!(matches!(
            VaultSyncBlob::try_from(malformed),
            Err(VaultSyncError::VaultFormat(
                VaultFormatError::InvalidAuthRecord(VaultRecordError::InvalidRecord(_))
            ))
        ));
    }

    #[test]
    fn blank_input_cannot_become_writable_content() -> anyhow::Result<()> {
        assert!(VaultSyncBlob::try_from(" \t\n".to_owned()).is_err());
        assert_eq!(
            VaultSyncSnapshot::try_from(" \t\n".to_owned())?,
            VaultSyncSnapshot::Empty
        );
        Ok(())
    }

    #[test]
    fn serialized_unassigned_projection_cannot_become_writable_content() -> anyhow::Result<()> {
        let unassigned = VaultRecordSet::serialize_yaml(&[])?;
        assert!(matches!(
            VaultSyncBlob::try_from(unassigned),
            Err(VaultSyncError::MissingStoreId)
        ));
        Ok(())
    }

    #[test]
    fn an_auth_payload_in_a_secret_row_lacks_the_required_storage_envelope() -> anyhow::Result<()> {
        use crate::{RecordTypeDeclarationV1, SecretId, SecretType, StoredSecretRecord};

        let keys = VaultKeys::generate()?;
        let auth = AppKey::generate().auth_record(&keys.secrets_key, &keys.members_key)?;
        let misplaced = StoredSecretRecord {
            key: SecretId::generate()?,
            secret_type: RecordTypeDeclarationV1::Secret(SecretType::Login),
            value: auth.value,
        };
        let yaml = VaultRecordSet::serialize_yaml_with_store(
            &[misplaced],
            SampleVault::STORE,
            VaultVersionWrite::Initial,
        )?;
        assert!(matches!(
            VaultSyncBlob::try_from(yaml),
            Err(VaultSyncError::VaultFormat(
                VaultFormatError::InvalidAuthRecord(_)
            ))
        ));
        Ok(())
    }

    #[test]
    fn sync_document_preserves_the_final_encrypted_payload_newline() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let identity = AppKey::generate();
        let records = VaultMember::genesis_members_records(GenesisMembersRecordsRequest {
            identity: &identity,
            members_key: &keys.members_key,
            enrolled_at: "2026-06-28T00:00:00Z",
        })?;
        let yaml = VaultRecordSet::serialize_yaml_with_store(
            &records,
            SampleVault::STORE,
            VaultVersionWrite::Initial,
        )?;
        let blob = VaultSyncBlob::try_from(yaml)?;
        let document = VaultFormatDocument::from(&blob);
        assert!(
            document.deserialize_yaml()?.eq(&records),
            "the sync document changed the encrypted records"
        );
        Ok(())
    }

    #[test]
    fn only_the_side_changed_since_the_checkpoint_wins_even_at_a_lower_version()
    -> anyhow::Result<()> {
        let base = MemoryVaultStore::from(SampleVault::Local.snapshot(8.into())?);
        let successor = MemoryVaultStore::from(SampleVault::Remote.snapshot(3.into())?);
        let checkpoint = CommonContentHash::from(base.blob.content_hash());
        let changed_local = VaultSyncPair {
            local: successor.clone().into(),
            remote: base.clone().into(),
        };
        let changed_remote = VaultSyncPair {
            local: base.clone().into(),
            remote: successor.clone().into(),
        };
        assert!(matches!(
            changed_local.prepare(checkpoint.clone())?,
            PreparedVaultSync::PushLocal(_)
        ));
        assert!(matches!(
            changed_remote.prepare(checkpoint)?,
            PreparedVaultSync::AdoptRemote(_)
        ));
        let no_checkpoint = VaultSyncPair {
            local: successor.into(),
            remote: base.into(),
        };
        assert!(matches!(
            no_checkpoint.prepare(CommonContentHash::from(" \t"))?,
            PreparedVaultSync::AdoptRemote(_)
        ));
        Ok(())
    }

    #[test]
    fn provider_text_is_trimmed_before_comparing_the_empty_digest() {
        let reported = StoredCheckpointText::from(
            " \te3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\n",
        );
        assert_eq!(
            CommonContentHash::from(&reported),
            CommonContentHash::from(VaultSyncSnapshot::Empty.content_hash())
        );
        assert_eq!(
            CommonContentHash::from(&StoredCheckpointText::from(" \t")),
            CommonContentHash::Unknown
        );
    }
}
