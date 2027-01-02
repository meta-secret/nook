//! Remote namespaces for immutable event logs inside one provider target.
//!
//! Every provider holds one root, `meta-secret-nook`, with a folder per
//! keyring. A keyring's folder holds its control log in `log` and each
//! vault it filed in a folder named by the vault's store id:
//!
//! ```text
//! meta-secret-nook/<keyring id>/log/events/<event>.yaml
//! meta-secret-nook/<keyring id>/<store id>/events/<event>.yaml
//! ```
//!
//! A vault is filed once, under the keyring that first wrote it there, and
//! stays in that folder: a keyring that later shares the vault reads it
//! where it is. Path providers use these paths as they are, Drive mirrors them
//! as nested folders, and `CloudKit`, which has no folders, carries the same
//! two ids in each record's namespace tag.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_auth2::{KeyringId, StoreId, ValidationError};

use crate::canonical::EncodedEventDigest;
use crate::{EventDigestError, EventError, EventFileName, EventId, EventResult};
use std::{array, fmt};
use thiserror::Error;

/// The root every provider target keeps its keyrings and vaults under.
pub const PROVIDER_ROOT_DIR: &str = "meta-secret-nook";
/// The folder that holds a keyring's control log inside its keyring folder.
pub const KEYRING_LOG_DIR: &str = "log";
/// The folder that holds a namespace's event files.
const EVENTS_DIR: &str = "events";
const VAULT_TAG_PREFIX: &str = "vault:";
const KEYRING_TAG_PREFIX: &str = "identity:";

/// Which event log a sync reads or writes: one vault's, or one keyring's
/// control log. Where it sits at a provider is its [`PlacedNamespace`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EventLogLocation {
    Vault(StoreId),
    Keyring(KeyringId),
}

/// The two kinds of namespace a provider target holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventLogNamespaceKind {
    Vault,
    Keyring,
}

impl From<&EventLogLocation> for EventLogNamespaceKind {
    fn from(location: &EventLogLocation) -> Self {
        match location {
            EventLogLocation::Vault(_) => Self::Vault,
            EventLogLocation::Keyring(_) => Self::Keyring,
        }
    }
}

/// One namespace filed under the keyring folder that holds it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlacedNamespace {
    keyring: KeyringId,
    location: EventLogLocation,
}

/// A provider folder or tag must use the exact spelling of its keyring ID.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExactKeyringSegment(KeyringId);

#[derive(Debug, Error)]
pub enum KeyringSegmentError {
    #[error("invalid keyring identifier")]
    Invalid(#[from] ValidationError),
    #[error("noncanonical keyring identifier")]
    Noncanonical,
}

impl TryFrom<&str> for ExactKeyringSegment {
    type Error = KeyringSegmentError;

    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        let keyring = KeyringId::parse(raw)?;
        // The ID parser trims surrounding whitespace, but provider names
        // must distinguish the original spelling.
        match raw.trim() {
            exact if exact == raw => Ok(Self(keyring)),
            _ => Err(KeyringSegmentError::Noncanonical),
        }
    }
}

impl From<ExactKeyringSegment> for KeyringId {
    fn from(ExactKeyringSegment(keyring): ExactKeyringSegment) -> Self {
        keyring
    }
}

/// A vault folder or tag, distinct from the reserved control log.
pub struct ExactStoreSegment(StoreId);

#[derive(Debug, Error)]
pub enum StoreSegmentError {
    #[error("invalid store identifier")]
    Invalid(#[from] ValidationError),
    #[error("noncanonical store identifier")]
    Noncanonical,
}

impl TryFrom<&str> for ExactStoreSegment {
    type Error = StoreSegmentError;

    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        // Store IDs have a strict parser. Check the unpadded candidate once
        // to distinguish a spelling mismatch without accepting it.
        let candidate = raw.trim();
        let store = StoreId::parse(candidate)?;
        match candidate {
            exact if exact == raw => Ok(Self(store)),
            _ => Err(StoreSegmentError::Noncanonical),
        }
    }
}

pub enum EventLogFolder {
    KeyringLog,
    Vault(ExactStoreSegment),
}

impl TryFrom<&str> for EventLogFolder {
    type Error = StoreSegmentError;

    fn try_from(folder: &str) -> Result<Self, Self::Error> {
        match folder {
            KEYRING_LOG_DIR => Ok(Self::KeyringLog),
            _ => ExactStoreSegment::try_from(folder).map(Self::Vault),
        }
    }
}

impl ExactKeyringSegment {
    /// A single admitted keyring can file multiple child folders.
    #[must_use]
    pub fn place(self, folder: EventLogFolder) -> PlacedNamespace {
        let Self(keyring) = self;
        match folder {
            EventLogFolder::KeyringLog => PlacedNamespace::from(keyring),
            EventLogFolder::Vault(ExactStoreSegment(store)) => {
                PlacedNamespace::vault(keyring, store)
            }
        }
    }
}

#[derive(Debug, Error)]
pub enum NamespaceError {
    #[error("invalid namespace keyring")]
    Keyring(#[from] KeyringSegmentError),
    #[error("invalid namespace store")]
    Store(#[from] StoreSegmentError),
}

/// Placement is independent of whether the filename names an event.
pub enum EventPath<'a> {
    OutsideNamespace,
    File(PlacedFile<'a>),
}

/// The provider filename stays private until event recognition is requested.
pub struct PlacedFile<'a> {
    pub namespace: PlacedNamespace,
    name: &'a str,
}

impl<'a> TryFrom<&'a str> for EventPath<'a> {
    type Error = NamespaceError;

    fn try_from(path: &'a str) -> Result<Self, Self::Error> {
        let mut parts = path.split('/');
        let [
            Some(PROVIDER_ROOT_DIR),
            Some(keyring),
            Some(folder),
            Some(EVENTS_DIR),
            Some(name),
            None,
        ]: [_; 6] = array::from_fn(|_| parts.next())
        else {
            return Ok(Self::OutsideNamespace);
        };
        match name {
            "" => Ok(Self::OutsideNamespace),
            _ => {
                let keyring = ExactKeyringSegment::try_from(keyring)?;
                let namespace = keyring.place(EventLogFolder::try_from(folder)?);
                Ok(Self::File(PlacedFile { namespace, name }))
            }
        }
    }
}

/// A direct YAML file is a candidate, even when its digest is damaged.
#[derive(Debug)]
pub enum EventFile {
    Other,
    InvalidDigest(EventDigestError),
    Event(EventId),
}

impl From<&PlacedFile<'_>> for EventFile {
    fn from(file: &PlacedFile<'_>) -> Self {
        Self::from(file.name)
    }
}

impl From<&str> for EventFile {
    fn from(name: &str) -> Self {
        let digest = match name.strip_suffix(".yaml") {
            Some(digest) if !digest.contains('/') => digest,
            Some(_) | None => return Self::Other,
        };
        match EventId::try_from(EncodedEventDigest::from(digest)) {
            Ok(id) => Self::Event(id),
            Err(reason) => Self::InvalidDigest(reason),
        }
    }
}

/// `CloudKit` discovery can ignore unrelated tags while change feeds require
/// an exact namespace. Only the folder layout reserves `log`.
pub enum CloudKitLocation {
    Unrelated,
    MissingKeyring,
    Namespace(PlacedNamespace),
}

impl TryFrom<&str> for CloudKitLocation {
    type Error = NamespaceError;

    fn try_from(tag: &str) -> Result<Self, Self::Error> {
        if let Some(raw) = tag.strip_prefix(KEYRING_TAG_PREFIX) {
            let keyring = ExactKeyringSegment::try_from(raw)?;
            return Ok(Self::Namespace(keyring.place(EventLogFolder::KeyringLog)));
        }
        let Some(vault) = tag.strip_prefix(VAULT_TAG_PREFIX) else {
            return Ok(Self::Unrelated);
        };
        let Some((store, keyring)) = vault.split_once(':') else {
            return Ok(Self::MissingKeyring);
        };
        let keyring = ExactKeyringSegment::try_from(keyring)?;
        let folder = EventLogFolder::Vault(ExactStoreSegment::try_from(store)?);
        Ok(Self::Namespace(keyring.place(folder)))
    }
}

/// The same path is streamed directly into the inventory hash or rendered
/// into a provider path. The display spelling is part of the wire protocol.
pub(crate) struct NamespaceRoot<'a>(&'a PlacedNamespace);

impl<'a> From<&'a PlacedNamespace> for NamespaceRoot<'a> {
    fn from(namespace: &'a PlacedNamespace) -> Self {
        Self(namespace)
    }
}

impl fmt::Display for NamespaceRoot<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let namespace = self.0;
        write!(formatter, "{PROVIDER_ROOT_DIR}/{}/", namespace.keyring)?;
        match &namespace.location {
            EventLogLocation::Vault(store) => write!(formatter, "{store}/{EVENTS_DIR}"),
            EventLogLocation::Keyring(_) => write!(formatter, "{KEYRING_LOG_DIR}/{EVENTS_DIR}"),
        }
    }
}

/// A keyring's control log always lives in its own folder.
impl From<KeyringId> for PlacedNamespace {
    fn from(keyring: KeyringId) -> Self {
        Self {
            location: EventLogLocation::Keyring(keyring.clone()),
            keyring,
        }
    }
}

impl PlacedNamespace {
    /// A vault filed under `keyring`.
    #[must_use]
    pub fn vault(keyring: KeyringId, store_id: StoreId) -> Self {
        Self {
            keyring,
            location: EventLogLocation::Vault(store_id),
        }
    }

    /// The keyring whose folder holds this namespace.
    #[must_use]
    pub fn keyring(&self) -> &KeyringId {
        &self.keyring
    }

    #[must_use]
    pub fn location(&self) -> &EventLogLocation {
        &self.location
    }

    /// The keyring's folder under the provider root.
    #[must_use]
    pub fn keyring_dir(&self) -> String {
        format!("{PROVIDER_ROOT_DIR}/{}", self.keyring.as_str())
    }

    /// This namespace's folder name inside its keyring folder.
    #[must_use]
    pub fn folder_name(&self) -> &str {
        match &self.location {
            EventLogLocation::Vault(store_id) => store_id.as_str(),
            EventLogLocation::Keyring(_) => KEYRING_LOG_DIR,
        }
    }

    /// The folder holding this namespace's event files, for path providers.
    #[must_use]
    pub fn root(&self) -> String {
        NamespaceRoot::from(self).to_string()
    }

    /// Immutable path of one event under this namespace.
    #[must_use]
    pub fn event_path(&self, event_id: &EventId) -> String {
        format!(
            "{}/{}",
            NamespaceRoot::from(self),
            EventFileName::from(event_id)
        )
    }

    /// `CloudKit`'s namespace tag: `vault:<store id>:<keyring id>` or
    /// `identity:<keyring id>`. The store id comes first so a vault is found
    /// by prefix without knowing its keyring.
    #[must_use]
    pub fn cloudkit_tag(&self) -> String {
        match &self.location {
            EventLogLocation::Vault(store_id) => format!(
                "{VAULT_TAG_PREFIX}{}:{}",
                store_id.as_str(),
                self.keyring.as_str()
            ),
            EventLogLocation::Keyring(keyring) => {
                format!("{KEYRING_TAG_PREFIX}{}", keyring.as_str())
            }
        }
    }

    /// The `CloudKit` tag prefix every record of one vault starts with,
    /// whichever keyring filed it.
    #[must_use]
    pub fn cloudkit_vault_prefix(store_id: &StoreId) -> String {
        format!("{VAULT_TAG_PREFIX}{}:", store_id.as_str())
    }
}

/// Where a vault already sits at a provider, judged from the namespaces found
/// there for its store id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultPlacement {
    /// The provider holds the vault in this keyring's folder.
    Filed(PlacedNamespace),
    /// The provider holds no event of the vault yet.
    Unfiled,
}

impl VaultPlacement {
    /// Judge the placement from every namespace found for `store_id`. A vault
    /// in two keyring folders is an error: choosing one would fork its log.
    pub fn of(store_id: &StoreId, found: Vec<PlacedNamespace>) -> EventResult<Self> {
        let mut filed = found
            .into_iter()
            .filter(|placed| placed.location == EventLogLocation::Vault(store_id.clone()))
            .collect::<Vec<_>>();
        filed.sort();
        filed.dedup();
        match filed.len() {
            0 => Ok(Self::Unfiled),
            1 => Ok(filed.pop().map_or(Self::Unfiled, Self::Filed)),
            _ => Err(EventError::VaultFiledTwice {
                store_id: store_id.as_str().to_owned(),
            }),
        }
    }

    /// The namespace a sync uses: where the vault is filed, or, for a vault
    /// the provider does not hold yet, a new folder under `writer`, the
    /// keyring writing it there first.
    #[must_use]
    pub fn for_writer(self, store_id: StoreId, writer: KeyringId) -> PlacedNamespace {
        match self {
            Self::Filed(placed) => placed,
            Self::Unfiled => PlacedNamespace::vault(writer, store_id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Base64EncodingError;
    use std::error::Error;

    struct Layout {
        store: StoreId,
        keyring: KeyringId,
        event: EventId,
    }

    impl Layout {
        fn fixture() -> anyhow::Result<Self> {
            Ok(Self {
                store: StoreId::parse("store_abcdefghijk")?,
                keyring: KeyringId::parse("idn_abcdefghijk")?,
                event: EventId::parse("sha256u:ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0")?,
            })
        }
    }

    #[test]
    fn vaults_sit_in_their_keyring_folder_beside_its_log() -> anyhow::Result<()> {
        let Layout {
            store,
            keyring,
            event,
        } = Layout::fixture()?;
        let vault = PlacedNamespace::vault(keyring.clone(), store);
        let keyring_log = PlacedNamespace::from(keyring);

        assert_eq!(
            vault.event_path(&event),
            "meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/events/ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0.yaml"
        );
        assert_eq!(
            keyring_log.event_path(&event),
            "meta-secret-nook/idn_abcdefghijk/log/events/ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0.yaml"
        );
        for placed in [&vault, &keyring_log] {
            let path = placed.event_path(&event);
            let EventPath::File(file) = EventPath::try_from(path.as_str())? else {
                anyhow::bail!("canonical event path was outside its namespace")
            };
            assert_eq!(&file.namespace, placed);
            assert!(matches!(EventFile::from(&file), EventFile::Event(id) if id == event));
        }
        Ok(())
    }

    #[test]
    fn only_event_files_directly_under_a_namespace_name_it() -> anyhow::Result<()> {
        let Layout { store, keyring, .. } = Layout::fixture()?;
        let vault = PlacedNamespace::vault(keyring, store);
        let EventPath::File(file) = EventPath::try_from(
            "meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/events/notes.yaml",
        )?
        else {
            anyhow::bail!("a direct file must identify its namespace")
        };
        assert_eq!(file.namespace, vault);
        assert!(matches!(
            EventFile::from(&file),
            EventFile::InvalidDigest(EventDigestError::EncodedLength)
        ));
        let EventPath::File(other) = EventPath::try_from(
            "meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/events/notes.txt",
        )?
        else {
            anyhow::bail!("a direct file must identify its namespace")
        };
        assert_eq!(other.namespace, vault);
        assert!(matches!(EventFile::from(&other), EventFile::Other));
        for path in [
            "meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/notes/a.yaml",
            "meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/events",
            "meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/events/",
            "meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/events/a/b.yaml",
            "meta-secret-nook/not-a-keyring/not-a-vault/notes/a.yaml",
            "nook-log/v1/vaults/store_abcdefghijk/events/a.yaml",
        ] {
            assert!(matches!(
                EventPath::try_from(path)?,
                EventPath::OutsideNamespace
            ));
        }
        Ok(())
    }

    #[test]
    fn event_filenames_preserve_digest_errors_and_trailing_whitespace_recognition()
    -> anyhow::Result<()> {
        assert!(matches!(
            EventFile::from(".yaml"),
            EventFile::InvalidDigest(EventDigestError::EncodedLength)
        ));
        for name in ["event.json", "../event.yaml", "README"] {
            assert!(matches!(EventFile::from(name), EventFile::Other));
        }
        let EventFile::InvalidDigest(error) =
            EventFile::from("!j6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0.yaml")
        else {
            anyhow::bail!("the filename contains an invalid base64 character")
        };
        assert!(matches!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<Base64EncodingError>()),
            Some(Base64EncodingError::InvalidCharacter)
        ));
        assert!(!format!("{error:?} {error}").contains("!j6ZES"));
        let event = Layout::fixture()?.event;
        assert_eq!(
            EventId::parse(" sha256u:ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0 \t")?,
            event
        );
        assert!(matches!(
            EventFile::from("ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0 .yaml"),
            EventFile::Event(id) if id == event
        ));
        Ok(())
    }

    #[test]
    fn invalid_segments_retain_the_validation_cause_without_provider_text() -> anyhow::Result<()> {
        let Err(error @ NamespaceError::Keyring(KeyringSegmentError::Invalid(_))) =
            EventPath::try_from("meta-secret-nook/not-a-keyring/store_abcdefghijk/events/a.yaml")
        else {
            anyhow::bail!("invalid keyring syntax was not reported")
        };
        assert!(matches!(
            error
                .source()
                .and_then(Error::source)
                .and_then(|source| source.downcast_ref::<ValidationError>()),
            Some(ValidationError::StoreIdInvalid)
        ));
        assert!(!format!("{error:?} {error}").contains("not-a-keyring"));
        for tag in [
            "identity:not-a-keyring",
            "vault:store_abcdefghijk:not-a-keyring",
        ] {
            assert!(matches!(
                CloudKitLocation::try_from(tag),
                Err(NamespaceError::Keyring(KeyringSegmentError::Invalid(
                    ValidationError::StoreIdInvalid
                )))
            ));
        }
        assert!(matches!(
            EventPath::try_from("meta-secret-nook/idn_abcdefghijk/not-a-vault/events/a.yaml"),
            Err(NamespaceError::Store(StoreSegmentError::Invalid(
                ValidationError::StoreIdInvalid
            )))
        ));
        let Err(error @ NamespaceError::Store(StoreSegmentError::Invalid(_))) =
            CloudKitLocation::try_from("vault:log:idn_abcdefghijk")
        else {
            anyhow::bail!("the reserved folder cannot name a vault in a tag")
        };
        assert!(matches!(
            error
                .source()
                .and_then(Error::source)
                .and_then(|source| source.downcast_ref::<ValidationError>()),
            Some(ValidationError::StoreIdInvalid)
        ));
        Ok(())
    }

    #[test]
    fn padded_folder_and_tag_segments_are_noncanonical() {
        assert!(matches!(
            EventPath::try_from("meta-secret-nook/idn_abcdefghijk /log/events/a.yaml"),
            Err(NamespaceError::Keyring(KeyringSegmentError::Noncanonical))
        ));
        assert!(matches!(
            CloudKitLocation::try_from("identity: idn_abcdefghijk"),
            Err(NamespaceError::Keyring(KeyringSegmentError::Noncanonical))
        ));
        assert!(matches!(
            EventPath::try_from(
                "meta-secret-nook/idn_abcdefghijk/ store_abcdefghijk/events/a.yaml"
            ),
            Err(NamespaceError::Store(StoreSegmentError::Noncanonical))
        ));
        assert!(matches!(
            CloudKitLocation::try_from("vault:store_abcdefghijk :idn_abcdefghijk"),
            Err(NamespaceError::Store(StoreSegmentError::Noncanonical))
        ));
    }

    #[test]
    fn cloudkit_tags_carry_both_ids_and_find_a_vault_by_prefix() -> anyhow::Result<()> {
        let Layout { store, keyring, .. } = Layout::fixture()?;
        let vault = PlacedNamespace::vault(keyring.clone(), store.clone());
        let keyring_log = PlacedNamespace::from(keyring);

        assert_eq!(
            vault.cloudkit_tag(),
            "vault:store_abcdefghijk:idn_abcdefghijk"
        );
        assert!(
            vault
                .cloudkit_tag()
                .starts_with(&PlacedNamespace::cloudkit_vault_prefix(&store))
        );
        assert_eq!(keyring_log.cloudkit_tag(), "identity:idn_abcdefghijk");
        for placed in [&vault, &keyring_log] {
            assert!(matches!(
                CloudKitLocation::try_from(placed.cloudkit_tag().as_str())?,
                CloudKitLocation::Namespace(actual) if &actual == placed
            ));
        }
        for tag in ["vault:store_abcdefghijk", "vault:"] {
            assert!(matches!(
                CloudKitLocation::try_from(tag)?,
                CloudKitLocation::MissingKeyring
            ));
        }
        assert!(matches!(
            CloudKitLocation::try_from("identity:"),
            Err(NamespaceError::Keyring(KeyringSegmentError::Invalid(_)))
        ));
        assert!(matches!(
            CloudKitLocation::try_from("other")?,
            CloudKitLocation::Unrelated
        ));
        Ok(())
    }

    #[test]
    fn a_vault_stays_where_it_is_filed_and_is_new_only_once() -> anyhow::Result<()> {
        let Layout {
            store,
            keyring: owner,
            ..
        } = Layout::fixture()?;
        let writer = KeyringId::parse("idn_zyxwvutsrqp")?;
        let other = StoreId::parse("store_otherstore1")?;
        let filed = PlacedNamespace::vault(owner.clone(), store.clone());
        let found = vec![
            filed.clone(),
            filed.clone(),
            PlacedNamespace::vault(writer.clone(), other),
            PlacedNamespace::from(writer.clone()),
        ];

        // Another keyring writing the vault keeps it in its owner's folder.
        assert_eq!(
            VaultPlacement::of(&store, found)?.for_writer(store.clone(), writer.clone()),
            filed
        );
        // A vault no folder holds yet is filed under the keyring writing it.
        assert_eq!(
            VaultPlacement::of(&store, Vec::new())?.for_writer(store.clone(), writer.clone()),
            PlacedNamespace::vault(writer.clone(), store.clone())
        );
        // Two folders for one vault would fork its log.
        assert!(matches!(
            VaultPlacement::of(
                &store,
                vec![filed, PlacedNamespace::vault(writer, store.clone())]
            ),
            Err(EventError::VaultFiledTwice { .. })
        ));
        Ok(())
    }
}
