//! Input-independent device identity and membership diagnostics.
use super::{DeviceKeyProtectionError, JsonInputError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DeviceIdentityFailure {
    #[error("Keyring has no protected local key store entry")]
    Unprotected,
    #[error("app key belongs to multiple local keyrings")]
    MultipleKeyrings,
    #[error("app key is already a member of this keyring")]
    AlreadyMember,
    #[error("app key is not a member of this keyring")]
    NotMember,
    #[error("cannot replace a local key store entry with a different app id")]
    ReplacementAppId,
    #[error("cannot replace a wrapped app key owned by a different app id")]
    ReplacementOwner,
    #[error("existing app id has different key material")]
    AppKeyMismatch,
    #[error("keyring already holds a DEK for this vault")]
    VaultKeyExists,
    #[error("keyring directory contains duplicate retired app ids")]
    DuplicateRetiredApps,
    #[error("keyring member key material does not match its identifiers")]
    MemberKeyMismatch,
    #[error("keyring must have at least one app key before creating a vault")]
    VaultNeedsApp,
    #[error("keyring must have at least one app key before vault genesis")]
    GenesisNeedsApp,
    #[error("keyring must keep at least one app key")]
    LastApp,
    #[error("local key store app id does not match the unlocked app key")]
    AppIdMismatch,
    #[error("protected signing seed verification failed")]
    SigningSeed,
    #[error("replicated member has different key material")]
    ReplicatedKeyMismatch,
    #[error("retired app key does not belong to the selected keyring")]
    RetiredApp,
    #[error("unsupported local key store revision")]
    UnsupportedStore,
    #[error("wrapped app key has no local key store owner")]
    MissingOwner,
    #[error("Vault member missing.")]
    VaultMemberMissing,
    #[error("Vault app id does not match its public key")]
    VaultPublicKeyMismatch,
    #[error("Extension device_id does not match its encryption public key.")]
    ExtensionPublicKeyMismatch,
    #[error("the recovery applicant does not match its signing key")]
    ApplicantSignerMismatch,
    #[error("the recovery applicant does not match the active member")]
    ApplicantMemberMismatch,
    #[error("the current app is missing its event signing public key")]
    AppSignerMissing,
    #[error("the current signer does not match the enrolled app")]
    AppSignerMismatch,
    #[error("keyring genesis is missing a member authorization envelope")]
    GenesisEnvelopeMissing,
    #[error("keyring member is missing its event signing public key")]
    MemberSignerMissing,
    #[error("Vault reconciliation requires a complete, consistent signed history.")]
    SignedHistory,
    #[error("keyring member differs from the verified vault")]
    MemberMismatch,
    #[error("Missing event in graph.")]
    MissingEvent,
    #[error("Cannot reconstruct the authorized roster.")]
    AuthorizedRoster,
    #[error("Cannot order vault events.")]
    EventOrder,
    #[error("invalid age PQ identity")]
    Age,
    #[error("invalid wrapped app key metadata")]
    Protection(#[from] DeviceKeyProtectionError),
    #[error("invalid v1 local key store")]
    LocalStore(#[source] JsonInputError),
    #[error("invalid passkey record")]
    PasskeyRecord(#[source] JsonInputError),
}
