//! Session operations retain their typed causes through the last Rust caller.
//! Only the stable failure category crosses the browser boundary.

use super::companion_pairing::CompanionPairingPreparationFailure;
use crate::NookError;
use nook_companion_core::CompanionPairingError;
use nook_core::JsonInputError;
use nook_core::{
    BackupCodeAttachMode, EngineFailure, EnginePrecondition, FocusedLoginFillError, FormatFailure,
    MultiDeviceError, MultiDeviceErrorKind, NookFailure, PasskeyRefusal, PersonalFillError,
    Refusal, ValidationError, VaultFailure,
};
use std::fmt;
use std::num::TryFromIntError;
use std::str::Utf8Error;
use std::time::TryFromFloatSecsError;

#[derive(Debug, thiserror::Error)]
pub enum ManagerError {
    #[error(
        "Database error: Could not clear all local browser databases: {first}{}",
        RemainingCleanup(remaining)
    )]
    BrowserCleanup {
        #[source]
        first: Box<NookError>,
        remaining: Vec<NookError>,
    },
    #[error("{merge}")]
    ExtensionCleanup {
        #[source]
        merge: Box<NookError>,
        cleanup: Box<NookError>,
    },
    #[error("{restore}")]
    ExtensionRestore {
        #[source]
        restore: Box<NookError>,
        merge: Box<NookError>,
    },
    #[error("{operation}")]
    ProviderReturn {
        #[source]
        operation: Box<NookError>,
        restore: Box<NookError>,
    },
    #[error("{restore}")]
    ProviderRestore {
        #[source]
        restore: Box<NookError>,
        operation: Box<NookError>,
    },
    #[error("{restore}")]
    ListedVaultRestore {
        #[source]
        restore: Box<NookError>,
        opening: Box<NookError>,
    },
    #[error("{retry}")]
    PublicationRetry {
        #[source]
        retry: Box<NookError>,
        conflict: Box<NookError>,
    },
    #[error("{inventory}")]
    ResumeInventory {
        #[source]
        inventory: Box<NookError>,
        read: Box<NookError>,
    },
    #[error("Engine precondition failed: VaultNotAtProvider")]
    VaultProvider(#[source] nook_core::ProviderRowNotFound),
    #[error("{abort}")]
    EpochAbort {
        #[source]
        abort: Box<NookError>,
        append: Box<NookError>,
    },
    #[error(
        "Database error: Vault changed before security rotation committed; retry the operation: {0}"
    )]
    EpochAppend(#[source] Box<NookError>),
    #[error("Serialization error: {}", EnvelopeMessage(source))]
    EpochEnvelope { source: MultiDeviceError },
    #[error("Serialization error: {0}")]
    EventDocument(#[source] Utf8Error),
    #[error("Serialization error: Event storage content is not UTF-8: {0}")]
    EventStorageUtf8(#[source] Utf8Error),
    #[error("Engine precondition failed: KeyringEventInvalid")]
    KeyringUtf8(#[source] Utf8Error),
    #[error("Engine precondition failed: KeyringEventMismatched")]
    KeyringMismatch(#[source] nook_core::EventError),
    #[error("Database error: Vault changed before the event could commit.")]
    ConflictParents(#[source] nook_core::EventError),
    #[error("Database error: Catalog scope did not match.")]
    CatalogScope(#[source] ValidationError),
    #[error("Database error: Choose a vault before syncing its events.")]
    SyncTarget(#[source] ValidationError),
    #[error("Database error: imported event count exceeds the browser contract")]
    EventCount(#[source] TryFromIntError),
    #[error("Typed WASM output could not be encoded.")]
    ProviderShareCount(#[source] TryFromIntError),
    #[error("Engine precondition failed: StatusChannelClosed")]
    StatusChannel(#[source] flume::RecvError),
    #[error("Database error: Invalid system time.")]
    SystemTime(#[source] TryFromFloatSecsError),
    #[error("{}", ValidationError::AuthenticatorBackupCodesInvalid)]
    BackupAttachment(#[source] <BackupCodeAttachMode as TryFrom<&'static str>>::Error),
    #[error("Database error: {0}")]
    RecoveryIdentity(#[source] ValidationError),
    #[error("Refused: Passkey(InvalidRequest)")]
    PasskeyRequest(#[source] JsonInputError),
    #[error("Database error: Invalid Sentinel delivery.")]
    SentinelDelivery(#[source] JsonInputError),
    #[error("Database error: Invalid Sentinel finalization.")]
    SentinelFinalization(#[source] JsonInputError),
    #[error("Invalid sentinel unlock payload.")]
    SentinelUnlock(#[source] MultiDeviceError),
    #[error("Engine precondition failed: {:?}", Self::login_precondition(source))]
    FocusedLogin { source: FocusedLoginFillError },
    #[error(
        "Engine precondition failed: {:?}",
        Self::personal_precondition(source)
    )]
    PersonalFill { source: PersonalFillError },
    #[error("Database error: {0}")]
    LoginForm(#[source] nook_core::SecretPayloadError),
    #[error("Database error: Failed to create the website login.")]
    CreateLogin(#[source] Box<NookError>),
    #[error("Database error: Failed to replace the website login.")]
    ReplaceLogin(#[source] Box<NookError>),
    #[error("Database error: {0}")]
    BitwardenImport(#[source] nook_core::BitwardenImportError),
    #[error("Database error: {0}")]
    LastPassImport(#[source] nook_core::LastPassImportError),
    #[error("Database error: {0}")]
    OnePasswordImport(#[source] nook_core::OnePasswordImportError),
    #[error("Database error: {0}")]
    ApplePasswordsImport(#[source] nook_core::ApplePasswordsImportError),
    #[error("Database error: {0}")]
    ChromePasswordsImport(#[source] nook_core::ChromePasswordsImportError),
    #[error("Database error: {0}")]
    DashlaneImport(#[source] nook_core::DashlaneImportError),
    #[error("Database error: {0}")]
    GoogleAuthenticatorImport(#[source] nook_core::GoogleAuthenticatorImportError),
    #[error("{}", CompanionPairingError::InstallationMismatch)]
    InstallationIdentity(#[source] Box<NookError>),
    #[error("{}", CompanionPairingError::InstallationMismatch)]
    InstallationKey(#[source] ValidationError),
    #[error("{}", CompanionPairingError::ProviderManifestMismatch)]
    ProviderManifest(#[source] serde_json::Error),
    #[error("{}", CompanionPairingError::ProviderRecipientMismatch)]
    ProviderCredential(#[source] nook_core::ProviderCredentialAdmissionError),
    #[error("{}", CompanionPairingError::ProviderRecipientMismatch)]
    ProviderRecipient(#[source] MultiDeviceError),
    #[error("Database error: pairing event authorization rejected")]
    PairingGraph(#[source] CompanionPairingPreparationFailure),
}

struct RemainingCleanup<'a>(&'a [NookError]);

impl fmt::Display for RemainingCleanup<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(remaining) = self;
        for error in *remaining {
            write!(formatter, "; {error}")?;
        }
        Ok(())
    }
}

struct EnvelopeMessage<'a>(&'a MultiDeviceError);

impl fmt::Display for EnvelopeMessage<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(error) = self;
        match error {
            MultiDeviceError::AuthEnvelopesSerialize(cause) => write!(formatter, "{cause}"),
            other => write!(formatter, "{other}"),
        }
    }
}

impl ManagerError {
    fn login_precondition(source: &FocusedLoginFillError) -> EnginePrecondition {
        match source {
            FocusedLoginFillError::NotLogin => EnginePrecondition::LoginExpected,
            FocusedLoginFillError::OriginMismatch => EnginePrecondition::LoginOriginMismatch,
        }
    }

    fn personal_precondition(source: &PersonalFillError) -> EnginePrecondition {
        match source {
            PersonalFillError::GroupMismatch { .. } => EnginePrecondition::PersonalGroupMismatch,
            PersonalFillError::KindOutsideGroup { .. } => EnginePrecondition::PersonalFieldMismatch,
            PersonalFillError::StoredBirthDateInvalid(_) => {
                EnginePrecondition::StoredBirthDateInvalid
            }
        }
    }
}

impl From<&ManagerError> for NookFailure {
    fn from(error: &ManagerError) -> Self {
        let precondition = match error {
            ManagerError::ExtensionCleanup { merge, .. } => return Self::from(merge.as_ref()),
            ManagerError::ExtensionRestore { restore, .. } => return Self::from(restore.as_ref()),
            ManagerError::EpochAbort { abort, .. } => return Self::from(abort.as_ref()),
            ManagerError::ProviderReturn { operation, .. } => {
                return Self::from(operation.as_ref());
            }
            ManagerError::ProviderRestore { restore, .. }
            | ManagerError::ListedVaultRestore { restore, .. } => {
                return Self::from(restore.as_ref());
            }
            ManagerError::PublicationRetry { retry, .. } => return Self::from(retry.as_ref()),
            ManagerError::ResumeInventory { inventory, .. } => {
                return Self::from(inventory.as_ref());
            }
            ManagerError::VaultProvider(_) => EnginePrecondition::VaultNotAtProvider,
            ManagerError::EpochEnvelope { .. }
            | ManagerError::EventDocument(_)
            | ManagerError::EventStorageUtf8(_) => {
                return Self::Format(FormatFailure::Serialization);
            }
            ManagerError::KeyringUtf8(_) => EnginePrecondition::KeyringEventInvalid,
            ManagerError::KeyringMismatch(_) => EnginePrecondition::KeyringEventMismatched,
            ManagerError::StatusChannel(_) => EnginePrecondition::StatusChannelClosed,
            ManagerError::FocusedLogin { source } => ManagerError::login_precondition(source),
            ManagerError::PersonalFill { source } => ManagerError::personal_precondition(source),
            ManagerError::ProviderShareCount(_) => return Self::Engine(EngineFailure::Output),
            ManagerError::BackupAttachment(_) => {
                return Self::from(&ValidationError::AuthenticatorBackupCodesInvalid);
            }
            ManagerError::SentinelUnlock(_) => {
                return Self::Vault(VaultFailure::MultiDevice(
                    MultiDeviceErrorKind::InvalidSentinelUnlockPayload,
                ));
            }
            ManagerError::PasskeyRequest(_) => {
                return Self::Refusal(Refusal::Passkey(PasskeyRefusal::InvalidRequest));
            }
            ManagerError::InstallationIdentity(_) | ManagerError::InstallationKey(_) => {
                return Self::from(&CompanionPairingError::InstallationMismatch);
            }
            ManagerError::ProviderManifest(_) => {
                return Self::from(&CompanionPairingError::ProviderManifestMismatch);
            }
            ManagerError::ProviderCredential(_) | ManagerError::ProviderRecipient(_) => {
                return Self::from(&CompanionPairingError::ProviderRecipientMismatch);
            }
            ManagerError::BrowserCleanup { .. }
            | ManagerError::ConflictParents(_)
            | ManagerError::CatalogScope(_)
            | ManagerError::EpochAppend(_)
            | ManagerError::SyncTarget(_)
            | ManagerError::EventCount(_)
            | ManagerError::SystemTime(_)
            | ManagerError::RecoveryIdentity(_)
            | ManagerError::SentinelDelivery(_)
            | ManagerError::SentinelFinalization(_)
            | ManagerError::LoginForm(_)
            | ManagerError::CreateLogin(_)
            | ManagerError::ReplaceLogin(_)
            | ManagerError::BitwardenImport(_)
            | ManagerError::LastPassImport(_)
            | ManagerError::OnePasswordImport(_)
            | ManagerError::ApplePasswordsImport(_)
            | ManagerError::ChromePasswordsImport(_)
            | ManagerError::DashlaneImport(_)
            | ManagerError::GoogleAuthenticatorImport(_)
            | ManagerError::PairingGraph(_) => EnginePrecondition::StateInvariant,
        };
        Self::Engine(EngineFailure::Precondition(precondition))
    }
}
