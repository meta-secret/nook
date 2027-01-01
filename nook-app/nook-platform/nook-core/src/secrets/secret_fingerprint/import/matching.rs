//! Match the first occurrence in a batch separately from an authenticated stored record.

use super::super::metadata::{ImportMetadataPolicy, ProviderNotes};
use super::super::{IdentityFingerprint, VersionFingerprint};
use super::{
    CoalescedSecretImport, EncryptedImport, ImportCatalogBuilder, IncomingSecretImport,
    SecretImportDuplicateCount, SecretImportError,
};
use crate::secret_types::DecryptedSecretYaml;
use crate::{
    AgeArmoredCiphertext, EncryptedSecretPayload, EventGraph, ImportedSearchCatalogRowSource,
    LoginSecret, PasskeyCredentialKey, PasskeySecret, ProjectedSecret, RecordTypeDeclarationV1,
    SecretId, SecretPayloadError, SecretPayloadYaml, SecretType, SecretValue, SecureNoteSecret,
    StoredSecretRecord, VaultProjection, VaultSessionCrypto,
};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::mem;
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, PartialEq, Eq, Hash)]
struct ImportFingerprints {
    identity: IdentityFingerprint,
    version: VersionFingerprint,
}

// A passkey counter is part of its event version but never its import identity.
#[derive(PartialEq, Eq, Hash)]
enum BatchKey {
    Version(ImportFingerprints),
    Passkey(IdentityFingerprint),
}

enum ImportMatch<'a> {
    Version(&'a ImportFingerprints),
    Passkey(&'a IdentityFingerprint),
}

impl From<ImportMatch<'_>> for BatchKey {
    fn from(key: ImportMatch<'_>) -> Self {
        match key {
            ImportMatch::Version(tags) => Self::Version(tags.clone()),
            ImportMatch::Passkey(identity) => Self::Passkey(identity.clone()),
        }
    }
}

struct BatchPosition(usize);

pub(super) struct ImportCandidate<'vault> {
    vault: &'vault VaultSessionCrypto,
    value: Zeroizing<SecretValue>,
    tags: ImportFingerprints,
}

impl VaultSessionCrypto {
    fn identify_import(
        &self,
        value: Zeroizing<SecretValue>,
    ) -> Result<ImportCandidate<'_>, SecretImportError> {
        let key = &self.keys().secrets_key;
        let tags = ImportFingerprints {
            identity: value.identity_fingerprint(key)?,
            version: value.fingerprint(key)?,
        };
        Ok(ImportCandidate {
            vault: self,
            value,
            tags,
        })
    }
}

impl IncomingSecretImport {
    pub fn coalesce(
        self,
        vault: &VaultSessionCrypto,
    ) -> Result<CoalescedSecretImport<'_>, SecretImportError> {
        let Self(items) = self;
        let mut positions = HashMap::with_capacity(items.len());
        let mut ordered = Vec::with_capacity(items.len());
        let mut skipped_duplicates = SecretImportDuplicateCount::default();
        for value in items {
            let incoming = vault.identify_import(value)?;
            match positions.entry(BatchKey::from(ImportMatch::from(&incoming))) {
                Entry::Vacant(first) => {
                    first.insert(BatchPosition(ordered.len()));
                    ordered.push(incoming);
                }
                Entry::Occupied(hit) => {
                    let BatchPosition(position) = hit.get();
                    let first = ordered
                        .get_mut(*position)
                        .ok_or(SecretImportError::InvalidBatchPosition)?;
                    MatchedCandidates {
                        existing: first,
                        incoming,
                    }
                    .enrich()?;
                    skipped_duplicates = skipped_duplicates.including_duplicate();
                }
            }
        }
        Ok(CoalescedSecretImport {
            items: ordered,
            skipped_duplicates,
        })
    }
}

impl<'a> From<&'a ImportCandidate<'_>> for ImportMatch<'a> {
    fn from(candidate: &'a ImportCandidate<'_>) -> Self {
        match &*candidate.value {
            SecretValue::Passkey(_) => Self::Passkey(&candidate.tags.identity),
            SecretValue::Login(_)
            | SecretValue::SecureNote(_)
            | SecretValue::ApiKey(_)
            | SecretValue::SeedPhrase(_)
            | SecretValue::Authenticator(_)
            | SecretValue::CreditCard(_)
            | SecretValue::FileAttachment(_)
            | SecretValue::Person(_)
            | SecretValue::Address(_)
            | SecretValue::IdentityDocument(_)
            | SecretValue::InternationalAccount(_)
            | SecretValue::DomesticAccount(_) => Self::Version(&candidate.tags),
        }
    }
}

pub struct ImportProjection<'a> {
    pub projection: VaultProjection,
    pub graph: &'a EventGraph,
}

pub struct LiveSecretIndex {
    by_identity: HashMap<IdentityFingerprint, Vec<IndexedSecret>>,
    versions: HashSet<VersionFingerprint>,
}

struct IndexedSecret {
    record: StoredSecretRecord,
    version: VersionFingerprint,
}

impl From<ImportProjection<'_>> for LiveSecretIndex {
    fn from(source: ImportProjection<'_>) -> Self {
        let secrets = source.projection.secrets;
        let mut by_identity = HashMap::with_capacity(secrets.len());
        let mut versions = HashSet::with_capacity(secrets.len());
        for secret in secrets
            .into_values()
            .filter(|secret| secret.is_live(source.graph))
        {
            let ProjectedSecret {
                record,
                identity_fingerprint,
                fingerprint,
                ..
            } = secret;
            let version = VersionFingerprint(fingerprint);
            versions.insert(version.clone());
            by_identity
                .entry(IdentityFingerprint(identity_fingerprint))
                .or_insert_with(Vec::new)
                .push(IndexedSecret { record, version });
        }
        Self {
            by_identity,
            versions,
        }
    }
}

enum StoredLookup<'index, 'vault> {
    NewIdentity(ImportCandidate<'vault>),
    AdditionalVersion(ImportCandidate<'vault>),
    Matched(StoredMatch<'index, 'vault>),
}

struct StoredMatch<'index, 'vault> {
    stored: &'index IndexedSecret,
    incoming: ImportCandidate<'vault>,
}

impl<'vault> ImportCandidate<'vault> {
    fn lookup(self, live: &LiveSecretIndex) -> Result<StoredLookup<'_, 'vault>, SecretImportError> {
        let Some(versions) = live.by_identity.get(&self.tags.identity) else {
            return Ok(StoredLookup::NewIdentity(self));
        };
        let stored = match ImportMatch::from(&self) {
            ImportMatch::Passkey(_) => match versions.as_slice() {
                [only] => only,
                [] => return Ok(StoredLookup::NewIdentity(self)),
                [_, _, ..] => return Err(SecretImportError::AmbiguousPasskey),
            },
            ImportMatch::Version(tags) => {
                let Some(stored) = versions.iter().find(|item| item.version == tags.version) else {
                    return Ok(StoredLookup::AdditionalVersion(self));
                };
                stored
            }
        };
        Ok(StoredLookup::Matched(StoredMatch {
            stored,
            incoming: self,
        }))
    }
}

struct OpenedStoredMatch<'vault> {
    old_id: SecretId,
    existing: ImportCandidate<'vault>,
    incoming: ImportCandidate<'vault>,
}

impl<'vault> StoredMatch<'_, 'vault> {
    fn open(self) -> Result<OpenedStoredMatch<'vault>, SecretImportError> {
        let record = &self.stored.record;
        let RecordTypeDeclarationV1::Secret(kind) = record.secret_type else {
            return Err(SecretImportError::MissingType(record.key.clone()));
        };
        let vault = self.incoming.vault;
        let armor = AgeArmoredCiphertext::try_from(&record.value)?;
        let plaintext = vault.crypto().decrypt_value(&armor)?;
        let value = Zeroizing::new(SecretValue::try_from(DecryptedSecretYaml {
            kind,
            plaintext: &plaintext,
        })?);
        drop(plaintext);

        // Signed projection tags are lookup hints. Verify the actual opened item
        // with this session before any enrichment, including a stale passkey.
        let existing = vault.identify_import(value)?;
        let incoming_type = SecretType::from(&*self.incoming.value);
        match existing.tags {
            ref tags
                if tags.identity == self.incoming.tags.identity
                    && tags.version == self.stored.version
                    && kind == incoming_type =>
            {
                Ok(OpenedStoredMatch {
                    old_id: record.key.clone(),
                    existing,
                    incoming: self.incoming,
                })
            }
            _ if kind != incoming_type
                && (kind == SecretType::Passkey || incoming_type == SecretType::Passkey) =>
            {
                Err(SecretPayloadError::InvalidPasskey {
                    reason: "Conflicting passkey record type".to_owned(),
                }
                .into())
            }
            _ => Err(SecretImportError::MismatchedRecord),
        }
    }
}

pub(super) enum ImportDecision<'vault> {
    Duplicate,
    Create(ImportWrite<'vault>),
    Replace {
        old_id: SecretId,
        replacement: ImportWrite<'vault>,
    },
}

pub(super) struct ClassifiedImport<'vault> {
    pub(super) live: LiveSecretIndex,
    pub(super) decision: ImportDecision<'vault>,
}

impl LiveSecretIndex {
    pub(super) fn classify(
        mut self,
        candidate: ImportCandidate<'_>,
    ) -> Result<ClassifiedImport<'_>, SecretImportError> {
        let decision = match candidate.lookup(&self)? {
            StoredLookup::Matched(hit) => hit.open()?.reconcile()?,
            // A version seen under another identity can never authorize enrichment.
            StoredLookup::NewIdentity(candidate) | StoredLookup::AdditionalVersion(candidate)
                if self.versions.contains(&candidate.tags.version) =>
            {
                ImportDecision::Duplicate
            }
            StoredLookup::NewIdentity(candidate) | StoredLookup::AdditionalVersion(candidate) => {
                self.versions.insert(candidate.tags.version.clone());
                ImportDecision::Create(ImportWrite(candidate))
            }
        };
        Ok(ClassifiedImport {
            live: self,
            decision,
        })
    }
}

impl<'vault> OpenedStoredMatch<'vault> {
    fn reconcile(mut self) -> Result<ImportDecision<'vault>, SecretImportError> {
        let change = MatchedCandidates {
            existing: &mut self.existing,
            incoming: self.incoming,
        }
        .enrich()?;
        match change {
            Enrichment::Unchanged => Ok(ImportDecision::Duplicate),
            Enrichment::Changed => Ok(ImportDecision::Replace {
                old_id: self.old_id,
                replacement: ImportWrite(self.existing),
            }),
        }
    }
}

/// Only a creation or a changed stored value can allocate an ID, seal a record
/// and contribute the corresponding catalog row.
pub(super) struct ImportWrite<'vault>(ImportCandidate<'vault>);

impl ImportWrite<'_> {
    pub(super) fn encrypt(
        self,
        catalog: ImportCatalogBuilder,
    ) -> Result<EncryptedImport, SecretImportError> {
        let Self(ImportCandidate { vault, value, tags }) = self;
        let ciphertext = vault
            .crypto()
            .encrypt_value(SecretPayloadYaml::try_from(&*value)?)?;
        let id = SecretId::generate()?;
        let catalog = catalog.record(ImportedSearchCatalogRowSource {
            id: &id,
            value: &value,
            ciphertext: &ciphertext,
        });
        let secret = EncryptedSecretPayload {
            id,
            secret_type: SecretType::from(&*value),
            ciphertext: ciphertext.into(),
            identity_fingerprint: tags.identity.into(),
            fingerprint: tags.version.into(),
        };
        Ok(EncryptedImport { secret, catalog })
    }
}

enum Enrichment {
    Unchanged,
    Changed,
}

/// Constructed only from a batch-key hit or a verified opened record.
struct MatchedCandidates<'pair, 'vault> {
    existing: &'pair mut ImportCandidate<'vault>,
    incoming: ImportCandidate<'vault>,
}

impl MatchedCandidates<'_, '_> {
    fn enrich(self) -> Result<Enrichment, SecretImportError> {
        let change = match &mut *self.existing.value {
            SecretValue::Login(existing) => {
                let SecretValue::Login(incoming) = &*self.incoming.value else {
                    return Err(SecretImportError::MismatchedRecord);
                };
                MatchedLoginVersions { existing, incoming }.merge_provider_notes()
            }
            SecretValue::SecureNote(existing) => {
                let SecretValue::SecureNote(incoming) = &*self.incoming.value else {
                    return Err(SecretImportError::MismatchedRecord);
                };
                MatchedNoteVersions { existing, incoming }.merge_provider_notes()
            }
            SecretValue::Passkey(existing) => {
                let SecretValue::Passkey(incoming) = &*self.incoming.value else {
                    return Err(SecretImportError::MismatchedRecord);
                };
                MatchedPasskeyIdentity { existing, incoming }.advance_counter()?
            }
            SecretValue::ApiKey(_)
            | SecretValue::SeedPhrase(_)
            | SecretValue::Authenticator(_)
            | SecretValue::CreditCard(_)
            | SecretValue::FileAttachment(_)
            | SecretValue::Person(_)
            | SecretValue::Address(_)
            | SecretValue::IdentityDocument(_)
            | SecretValue::InternationalAccount(_)
            | SecretValue::DomesticAccount(_) => Enrichment::Unchanged,
        };
        if let Enrichment::Changed = change {
            self.existing.tags.version = self
                .existing
                .value
                .fingerprint(&self.existing.vault.keys().secrets_key)?;
        }
        Ok(change)
    }
}

struct MatchedLoginVersions<'a> {
    existing: &'a mut LoginSecret,
    incoming: &'a LoginSecret,
}

impl MatchedLoginVersions<'_> {
    fn merge_provider_notes(self) -> Enrichment {
        let merged = ProviderNotes {
            text: &self.existing.notes,
            policy: ImportMetadataPolicy::Login,
        }
        .merge(&self.incoming.notes);
        UpdatedNotes {
            existing: &mut self.existing.notes,
            merged,
        }
        .apply()
    }
}

struct MatchedNoteVersions<'a> {
    existing: &'a mut SecureNoteSecret,
    incoming: &'a SecureNoteSecret,
}

impl MatchedNoteVersions<'_> {
    fn merge_provider_notes(self) -> Enrichment {
        let merged = ProviderNotes {
            text: &self.existing.note,
            policy: ImportMetadataPolicy::General,
        }
        .merge(&self.incoming.note);
        UpdatedNotes {
            existing: &mut self.existing.note,
            merged,
        }
        .apply()
    }
}

struct UpdatedNotes<'a> {
    existing: &'a mut String,
    merged: String,
}

impl UpdatedNotes<'_> {
    fn apply(self) -> Enrichment {
        let Self { existing, merged } = self;
        match merged {
            mut same if same == *existing => {
                same.zeroize();
                Enrichment::Unchanged
            }
            added => {
                mem::replace(existing, added).zeroize();
                Enrichment::Changed
            }
        }
    }
}

struct MatchedPasskeyIdentity<'a> {
    existing: &'a mut PasskeySecret,
    incoming: &'a PasskeySecret,
}

impl MatchedPasskeyIdentity<'_> {
    fn advance_counter(self) -> Result<Enrichment, SecretImportError> {
        self.existing.validate()?;
        self.incoming.validate()?;
        let PasskeyCredentialKey::Es256 {
            public_key_cose: local_key,
            ..
        } = &self.existing.key;
        let PasskeyCredentialKey::Es256 {
            public_key_cose: incoming_key,
            ..
        } = &self.incoming.key;
        match self.incoming {
            other
                if self.existing.rp_id != other.rp_id
                    || self.existing.credential_id != other.credential_id
                    || self.existing.user_handle != other.user_handle
                    || local_key != incoming_key =>
            {
                Err(SecretPayloadError::InvalidPasskey {
                    reason: "Conflicting passkey identity or key material".to_owned(),
                }
                .into())
            }
            other => match other.signature_count.cmp(&self.existing.signature_count) {
                Ordering::Less | Ordering::Equal => Ok(Enrichment::Unchanged),
                Ordering::Greater => {
                    self.existing.signature_count = other.signature_count;
                    Ok(Enrichment::Changed)
                }
            },
        }
    }
}
