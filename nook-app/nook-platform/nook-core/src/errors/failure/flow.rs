//! Multi-step flows keep the failure of the step that stopped them, the step
//! itself, and what they did to clean up, so no failure is lost in a
//! transition.

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::NookFailure;
use crate::StorageMode;

/// A step of a multi-step flow failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum FlowFailure {
    InviteJoin(InviteJoinFailure),
    ProviderSync(ProviderSyncFailure),
}

impl<'a> From<&'a FlowFailure> for &'a NookFailure {
    /// The failure of the step that stopped the flow.
    fn from(flow: &'a FlowFailure) -> Self {
        match flow {
            FlowFailure::InviteJoin(failure) => &failure.source,
            FlowFailure::ProviderSync(failure) => &failure.source,
        }
    }
}

/// Redeeming an invite stopped at one step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InviteJoinFailure {
    pub grant: InviteGrant,
    pub step: InviteJoinStep,
    /// Whether the provider this device used before the join was restored.
    pub switch_back: ProviderSwitchBack,
    pub source: Box<NookFailure>,
}

/// Synchronizing one provider failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderSyncFailure {
    pub provider: StorageMode,
    pub origin: ProviderSyncOrigin,
    pub source: Box<NookFailure>,
}

/// How an invite grants this device access to its provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum InviteGrant {
    /// The join stopped before the grant was read.
    Undecided,
    /// The invite carries the provider's own key or token.
    ProviderKey { provider: StorageMode },
    /// The device signs in to a provider the inviter shared with it.
    SharedSignIn {
        provider: StorageMode,
        token: TokenSource,
    },
}

/// Where a shared sign-in's token came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum TokenSource {
    /// The person signed in for this join.
    FreshSignIn,
    /// A provider this device already saves supplied it.
    SavedProvider,
    /// An existing browser sign-in supplied the provider session.
    BrowserSession,
}

/// The step of an invite join that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum InviteJoinStep {
    PayloadDecryption,
    ProviderPlan,
    ProviderGrant,
    DeviceIdentity,
    InvitationBinding,
    /// The call did not return a typed provider step to the host.
    ProviderCall,
    Provider(ProviderJoinStep),
    ProviderSave,
    OtherProvidersSave,
    InviteFollow,
}

/// The step of joining the invite's provider that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum ProviderJoinStep {
    TokenValidation,
    RemoteKeyringFetch,
    #[serde(rename = "identityJoin")]
    KeyringJoin,
    LocalSave,
    JoinConfirmation,
}

/// Whether a failed join restored the provider the device used before it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum ProviderSwitchBack {
    /// The engine stopped before it could report whether it restored storage.
    Unknown,
    /// The join had not switched providers.
    NotRequired,
    Restored,
    /// Restoring failed too; the join's own failure stays the source.
    Failed(Box<NookFailure>),
}

/// What started a provider synchronization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum ProviderSyncOrigin {
    Periodic,
    Resume,
    Requested,
    Connect,
}
