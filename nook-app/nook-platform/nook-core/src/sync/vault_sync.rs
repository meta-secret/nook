//! Reconcile whole vault blobs. Compare bytes before admitting revisions, and
//! prefer a known causal relationship over scalar version ordering.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::{cmp::Ordering, fmt};

use sha2::{Digest, Sha256};

use crate::{
    StoreId, VaultFormatDocument, VaultFormatError, VaultStoreIdentity, VaultSyncError,
    VaultVersion,
};

/// The four public labels shared by the comparison API and provider reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum VaultSyncAction {
    Unchanged,
    AdoptRemote,
    PushLocal,
    Conflict,
}

/// Opaque bytes supplied by a store, including whitespace and malformed input.
/// A write copies these bytes verbatim. Only comparison and hashing trim them.
#[derive(Clone, Default, PartialEq, Eq, derive_more::From)]
pub struct VaultSyncBlob(String);

impl fmt::Debug for VaultSyncBlob {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("VaultSyncBlob([REDACTED])")
    }
}

impl<'a> From<&'a VaultSyncBlob> for VaultFormatDocument<'a> {
    fn from(VaultSyncBlob(blob): &'a VaultSyncBlob) -> Self {
        Self::from(blob.as_str())
    }
}

/// A borrowed view for comparing vaults without copying or decrypting them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TrimmedVaultBlob<'a>(&'a str);

impl<'a> From<&'a str> for TrimmedVaultBlob<'a> {
    fn from(raw: &'a str) -> Self {
        Self(raw.trim())
    }
}

impl<'a> From<&'a VaultSyncBlob> for TrimmedVaultBlob<'a> {
    fn from(VaultSyncBlob(blob): &'a VaultSyncBlob) -> Self {
        Self::from(blob.as_str())
    }
}

impl TrimmedVaultBlob<'_> {
    /// SHA-256 over trimmed UTF-8, encoded as lowercase hexadecimal.
    #[must_use]
    pub fn content_hash(self) -> VaultContentHash {
        let Self(text) = self;
        VaultContentHash(hex::encode(Sha256::digest(text.as_bytes())))
    }
}

/// Public content fingerprint used for checkpoint equality, never authorization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultContentHash(String);

impl From<VaultContentHash> for String {
    fn from(VaultContentHash(hash): VaultContentHash) -> Self {
        hash
    }
}

/// Nonblank text reported by a provider. It can be compared with a local
/// digest even when the provider supplied a malformed value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderCheckpointText(String);

impl PartialEq<VaultContentHash> for ProviderCheckpointText {
    fn eq(&self, VaultContentHash(digest): &VaultContentHash) -> bool {
        let Self(reported) = self;
        reported == digest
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
    fn from(VaultContentHash(digest): VaultContentHash) -> Self {
        Self::Known(ProviderCheckpointText(digest))
    }
}

impl From<&str> for CommonContentHash {
    fn from(raw: &str) -> Self {
        match raw.trim() {
            "" => Self::Unknown,
            text => Self::Known(ProviderCheckpointText(text.to_owned())),
        }
    }
}

pub struct LocalVaultBlob<'a>(pub TrimmedVaultBlob<'a>);
pub struct RemoteVaultBlob<'a>(pub TrimmedVaultBlob<'a>);

/// The local and remote inputs have different roles even when both are present.
pub struct VaultSyncComparison<'a> {
    pub local: LocalVaultBlob<'a>,
    pub remote: RemoteVaultBlob<'a>,
}

enum ComparedVaults {
    Identical,
    LocalEmpty,
    RemoteEmpty,
    Identified(SameStoreRevisions),
}

/// An empty vault has no invented version, identity, or digest.
struct VaultRevision {
    store_id: StoreId,
    version: VaultVersion,
    content_hash: VaultContentHash,
}

impl TryFrom<TrimmedVaultBlob<'_>> for VaultRevision {
    type Error = VaultSyncError;

    fn try_from(blob: TrimmedVaultBlob<'_>) -> Result<Self, Self::Error> {
        let TrimmedVaultBlob(text) = blob;
        let document = VaultFormatDocument::from(text);
        let store_id = match document.store_id()? {
            VaultStoreIdentity::Assigned(id) => {
                StoreId::try_from(id).map_err(VaultFormatError::from)?
            }
            VaultStoreIdentity::Unassigned => return Err(VaultSyncError::MissingStoreId),
        };
        Ok(Self {
            store_id,
            version: document.version()?,
            content_hash: blob.content_hash(),
        })
    }
}

impl VaultSyncComparison<'_> {
    /// Equality and bootstrap do not require a parse, even for opaque input.
    fn compare(self) -> Result<ComparedVaults, VaultSyncError> {
        let LocalVaultBlob(local) = self.local;
        let RemoteVaultBlob(remote) = self.remote;
        match local {
            _ if local == remote => Ok(ComparedVaults::Identical),
            TrimmedVaultBlob("") => Ok(ComparedVaults::LocalEmpty),
            _ if remote == TrimmedVaultBlob("") => Ok(ComparedVaults::RemoteEmpty),
            _ => {
                let local = VaultRevision::try_from(local)?;
                match VaultRevision::try_from(remote)? {
                    remote if local.store_id == remote.store_id => {
                        Ok(ComparedVaults::Identified(SameStoreRevisions {
                            local,
                            remote,
                        }))
                    }
                    remote => {
                        tracing::warn!(
                            scope = "vault-sync",
                            "refusing to reconcile different vaults"
                        );
                        Err(VaultSyncError::StoreIdMismatch {
                            local_store: local.store_id,
                            remote_store: remote.store_id,
                        })
                    }
                }
            }
        }
    }

    /// Admit the pair before applying ancestry or version precedence.
    pub fn decide(self, common: CommonContentHash) -> Result<VaultSyncAction, VaultSyncError> {
        Ok(match self.compare()? {
            ComparedVaults::Identical => VaultSyncAction::Unchanged,
            ComparedVaults::LocalEmpty => VaultSyncAction::AdoptRemote,
            ComparedVaults::RemoteEmpty => VaultSyncAction::PushLocal,
            ComparedVaults::Identified(revisions) => revisions.decide(common),
        })
    }
}

struct SameStoreRevisions {
    local: VaultRevision,
    remote: VaultRevision,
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

impl SameStoreRevisions {
    fn ancestry(&self, common: CommonContentHash) -> VaultAncestry {
        let Self { local, remote } = self;
        match common {
            CommonContentHash::Unknown | CommonContentHash::Known(_)
                if local.content_hash == remote.content_hash =>
            {
                VaultAncestry::CompareVersions(VersionTie::MatchingHashes)
            }
            CommonContentHash::Unknown => {
                VaultAncestry::CompareVersions(VersionTie::DifferentHashes)
            }
            CommonContentHash::Known(base) if base == local.content_hash => {
                VaultAncestry::LocalAtBase
            }
            CommonContentHash::Known(base) if base == remote.content_hash => {
                VaultAncestry::RemoteAtBase
            }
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
                    local_version = %local.version,
                    remote_version = %remote.version,
                    "vault blobs diverged from the last common content hash"
                );
                VaultSyncAction::Conflict
            }
            VaultAncestry::CompareVersions(tie) => {
                let action = match local.version.cmp(&remote.version) {
                    Ordering::Less => VaultSyncAction::AdoptRemote,
                    Ordering::Greater => VaultSyncAction::PushLocal,
                    Ordering::Equal => tie.into(),
                };
                let label: &'static str = action.into();
                tracing::debug!(
                    scope = "vault-sync",
                    local_version = %local.version,
                    remote_version = %remote.version,
                    action = label,
                    "reconciled vault versions"
                );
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
    use crate::test_support;
    use crate::{
        AgeArmoredCiphertext, RecordTypeDeclarationV1, SecretId, SecretType, StoredRecordPayload,
        StoredSecretRecord, VaultRecordSet,
    };

    #[test]
    fn sync_document_preserves_the_final_payload_newlines() -> anyhow::Result<()> {
        let ciphertext = AgeArmoredCiphertext::parse(
            "-----BEGIN AGE ENCRYPTED FILE-----\nopaque\n-----END AGE ENCRYPTED FILE-----\n\n",
        )?;
        let records = [StoredSecretRecord {
            key: SecretId::from_vault_record("secret_SMypl8K0w9Y"),
            secret_type: RecordTypeDeclarationV1::Secret(SecretType::Login),
            value: StoredRecordPayload::from_age_armored(ciphertext),
        }];
        let blob = VaultSyncBlob::from(VaultRecordSet::serialize_yaml(&records)?);
        let document = VaultFormatDocument::from(&blob);
        assert_eq!(document.deserialize_yaml()?, records);
        Ok(())
    }

    #[test]
    fn equality_and_empty_sides_precede_parsing_even_for_opaque_input() -> anyhow::Result<()> {
        let opaque = TrimmedVaultBlob::from("not a vault");
        let empty = TrimmedVaultBlob::from("  \n");
        let identical = VaultSyncComparison {
            local: LocalVaultBlob(opaque),
            remote: RemoteVaultBlob("  not a vault\n".into()),
        };
        let both_empty = VaultSyncComparison {
            local: LocalVaultBlob(empty),
            remote: RemoteVaultBlob("".into()),
        };
        let empty_local = VaultSyncComparison {
            local: LocalVaultBlob(empty),
            remote: RemoteVaultBlob(opaque),
        };
        let empty_remote = VaultSyncComparison {
            local: LocalVaultBlob(opaque),
            remote: RemoteVaultBlob(empty),
        };
        assert_eq!(
            identical.decide(CommonContentHash::Unknown)?,
            VaultSyncAction::Unchanged
        );
        assert_eq!(
            both_empty.decide(CommonContentHash::Unknown)?,
            VaultSyncAction::Unchanged
        );
        assert_eq!(
            empty_local.decide(CommonContentHash::Unknown)?,
            VaultSyncAction::AdoptRemote
        );
        assert_eq!(
            empty_remote.decide(CommonContentHash::Unknown)?,
            VaultSyncAction::PushLocal
        );
        Ok(())
    }

    #[test]
    fn only_the_side_changed_since_the_checkpoint_wins_even_at_a_lower_version()
    -> anyhow::Result<()> {
        let base = VaultSyncBlob::from(test_support::sample_vault_yaml(
            8,
            "store_AAAAAAAAAAA",
            "base",
        )?);
        let successor = VaultSyncBlob::from(test_support::sample_vault_yaml(
            3,
            "store_AAAAAAAAAAA",
            "changed",
        )?);
        let base = TrimmedVaultBlob::from(&base);
        let successor = TrimmedVaultBlob::from(&successor);
        let hash = String::from(base.content_hash());
        let checkpoint = format!("  {hash} \n");
        let changed_local = VaultSyncComparison {
            local: LocalVaultBlob(successor),
            remote: RemoteVaultBlob(base),
        };
        let changed_remote = VaultSyncComparison {
            local: LocalVaultBlob(base),
            remote: RemoteVaultBlob(successor),
        };
        assert_eq!(
            changed_local.decide(CommonContentHash::from(checkpoint.as_str()))?,
            VaultSyncAction::PushLocal
        );
        assert_eq!(
            changed_remote.decide(CommonContentHash::from(base.content_hash()))?,
            VaultSyncAction::AdoptRemote
        );
        let no_checkpoint = VaultSyncComparison {
            local: LocalVaultBlob(successor),
            remote: RemoteVaultBlob(base),
        };
        assert_eq!(
            no_checkpoint.decide(CommonContentHash::from(" \t"))?,
            VaultSyncAction::AdoptRemote
        );
        Ok(())
    }

    #[test]
    fn populated_vault_without_store_identity_is_rejected() -> anyhow::Result<()> {
        let unassigned = VaultSyncBlob::from(VaultRecordSet::serialize_yaml(&[])?);
        let comparison = VaultSyncComparison {
            local: LocalVaultBlob(TrimmedVaultBlob::from(&unassigned)),
            remote: RemoteVaultBlob("other".into()),
        };
        assert!(matches!(
            comparison.decide(CommonContentHash::Unknown),
            Err(VaultSyncError::MissingStoreId)
        ));
        Ok(())
    }

    #[test]
    fn content_hash_is_lowercase_sha256_of_trimmed_utf8() {
        assert_eq!(
            String::from(TrimmedVaultBlob::from(" \tabc\n").content_hash()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn labels_are_stable_for_web_layer() {
        assert_eq!(<&str>::from(VaultSyncAction::Unchanged), "unchanged");
        assert_eq!(<&str>::from(VaultSyncAction::AdoptRemote), "adopt_remote");
        assert_eq!(<&str>::from(VaultSyncAction::PushLocal), "push_local");
        assert_eq!(<&str>::from(VaultSyncAction::Conflict), "conflict");
    }
}
