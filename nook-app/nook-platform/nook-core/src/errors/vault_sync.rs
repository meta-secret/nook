//! Vault sync and revision comparison errors.

use super::vault_format::VaultFormatError;
use crate::StoreId;
use thiserror::Error;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(VaultSyncErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why a vault synchronization failed, without its identifiers.")]
pub enum VaultSyncError {
    #[error("Vault store_id mismatch: local {local_store}, remote {remote_store}")]
    StoreIdMismatch {
        local_store: StoreId,
        remote_store: StoreId,
    },

    #[error("Non-empty vault is missing required store_id")]
    MissingStoreId,

    #[error("sync provider {provider_id} disappeared during fan-out")]
    ProviderDisappeared { provider_id: String },

    #[error("Remote vault changed during write; sync conflict required.")]
    RemoteChangedDuringWrite,

    #[error(transparent)]
    VaultFormat(#[from] VaultFormatError),
}
