//! Keyring admission and control failures, retaining typed causes at the operation.
use crate::{EventError, KeyringEventInsertStatus, KeyringQuarantineReason};
use nook_auth2::{AppId, AuthKeyId, BlankKeyringName, MultiDeviceError, StoreId};
use std::error::Error as StdError;
use thiserror::Error;
use url::ParseError;

/// Keep uncommon device failures off the stack of every event operation.
#[derive(Debug, strum::Display)]
pub enum KeyringDeviceError {
    #[strum(transparent)]
    SealName(Box<MultiDeviceError>),
    #[strum(transparent)]
    SealVaultKey(Box<MultiDeviceError>),
    #[strum(transparent)]
    GenerateMount(Box<MultiDeviceError>),
    #[strum(transparent)]
    MemberKey(Box<MultiDeviceError>),
}

impl StdError for KeyringDeviceError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        // Expose the concrete cause to downcasting through the allocation.
        match self {
            Self::SealName(cause)
            | Self::SealVaultKey(cause)
            | Self::GenerateMount(cause)
            | Self::MemberKey(cause) => Some(cause.as_ref()),
        }
    }
}

impl From<KeyringDeviceError> for EventError {
    fn from(error: KeyringDeviceError) -> Self {
        KeyringControlError::Device(error).into()
    }
}

#[derive(Debug, Error)]
pub enum KeyringControlError {
    #[error("{0}")]
    BlankName(#[from] BlankKeyringName),
    #[error("{0}")]
    Device(#[source] KeyringDeviceError),
    #[error("invalid creation origin")]
    OriginParse(#[source] ParseError),
    #[error("invalid creation origin")]
    InvalidOrigin,
    #[error("invalid creation RP ID")]
    RpIdParse(#[source] ParseError),
    #[error("invalid creation RP ID")]
    InvalidRpId,
    #[error("provenance requires keyring creation or vault registration")]
    InvalidProvenance,
    #[error("invalid provider mount id")]
    InvalidMount,
    #[error("keyring members require an Ed25519 signing key")]
    SigningKeyRequired,
    #[error("app id {0} does not match its encryption public key")]
    AppIdMismatch(AppId),
    #[error("event belongs to a different keyring")]
    KeyringMismatch,
    #[error("keyring events require at least one operation")]
    MissingOperation,
    #[error("a member cannot share a device with itself")]
    SelfSharedDevice,
    #[error("keyring genesis must be signed by its founder")]
    GenesisSigner,
    #[error("keyring genesis must be one identity-created operation")]
    GenesisOperation,
    #[error("only the parentless genesis may create a keyring")]
    UnexpectedCreation,
    #[error("a join request must be the sole operation, signed by the joiner")]
    InvalidJoinRequest,
    #[error("an invite join must be the sole operation, signed by the joiner")]
    InvalidInviteJoin,
    #[error("vault DEK recipients must be non-empty and unique")]
    InvalidDekRecipients,
    #[error("keyring name recipients must be non-empty and unique")]
    InvalidNameRecipients,
    #[error("a member is granted each vault at most once")]
    DuplicateGrant,
    #[error("divergent signed copies of a keyring event")]
    DivergentCopies,
    #[error("keyring log has no applicable genesis to extend")]
    NoGenesisToExtend,
    #[error("keyring log has no applicable genesis")]
    NoApplicableGenesis,
    #[error("no pending keyring join for app {0}")]
    MissingPendingJoin(AppId),
    #[error("app {0} is already a keyring member")]
    DuplicateMember(AppId),
    #[error("app {app} cannot share the device of app {owner}, which is not a member")]
    DeviceOwnerMissing { app: AppId, owner: AppId },
    #[error("a grant must cover each current vault exactly once")]
    GrantCoverage,
    #[error("app {0} is not an active keyring member")]
    InactiveMember(AppId),
    #[error("a keyring must keep at least one app key")]
    LastAppKey,
    #[error("vault {0} is already registered with this keyring")]
    DuplicateVault(StoreId),
    #[error("vault {0} is not registered with this keyring")]
    MissingVault(StoreId),
    #[error("member approver {0} is not a member of the keyring")]
    UnknownApprover(AuthKeyId),
    #[error("{0} is not a recovery passphrase of this keyring")]
    NotRecoveryPassphrase(AppId),
    #[error("the recovery event did not apply: {0:?}")]
    RecoveryDidNotApply(KeyringEventInsertStatus),
    #[error("the recovery event did not apply: Quarantined {{ reason: {0:?} }}")]
    RecoveryQuarantined(#[source] KeyringQuarantineReason),
    #[error("only an active app can answer joins or enroll a recovery passphrase")]
    ActiveAppRequired,
    #[error("expected a keyring approval")]
    ExpectedApproval,
    #[error("expected a vault registration")]
    ExpectedRegistration,
    #[error("registration does not extend the current keyring")]
    RegistrationDoesNotExtend,
    #[error("registration must apply to the current keyring")]
    RegistrationDoesNotApply,
    #[error("registration must apply to the current keyring")]
    RegistrationQuarantined(#[source] KeyringQuarantineReason),
    #[error("only an active app can register a vault")]
    RegistrationRequiresActiveApp,
    #[error("expected keyring genesis")]
    ExpectedGenesis,
    #[error("expected the founding signer")]
    ExpectedFounder,
    #[error("registration evidence must come from its author")]
    RegistrationWrongAuthor,
    #[error("this browser already belongs to the keyring")]
    AlreadyBound,
    #[error("this app key was removed from the keyring")]
    AppRemoved,
    #[error("the keyring log holds no join request from this app key")]
    JoinNotRequested,
    #[error("the signer does not belong to the key in use")]
    KeyInUseSignerMismatch,
    #[error("the key in use here is not a member of this keyring")]
    KeyInUseNotMember,
    #[error("the addition does not apply to the keyring log")]
    AdditionNotApplied,
    #[error("the addition does not apply to the keyring log")]
    AdditionQuarantined(#[source] KeyringQuarantineReason),
    #[error("the join request does not apply to the keyring log")]
    JoinRequestNotApplied,
    #[error("the join request does not apply to the keyring log")]
    JoinRequestQuarantined(#[source] KeyringQuarantineReason),
    #[error("missing keyring genesis")]
    MissingGenesis,
    #[error("invalid keyring genesis")]
    InvalidGenesis,
    #[error("the provider holds no control log for this keyring")]
    MissingControlLog,
    #[error("this app key is already a member of the keyring")]
    AlreadyMember,
    #[error("the pending join request disappeared")]
    PendingJoinDisappeared,
}
