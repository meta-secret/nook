//! What a provider already holds, for the setup and import screens.
//!
//! The listing reads transport metadata, plus the events of vaults no keyring
//! here holds to see whether a member granted this device access. Nothing is
//! decrypted: a vault is named only from this browser's own vault registry,
//! and any other vault's name stays sealed under its key.
use crate::DriveStorageClient;
use crate::TypedOutput;
use crate::storage::provider_vault_listing::{DriveVaultListing, ProviderLocation};
use nook_core::{DriveEventParent, DriveVaultFolderSelection, ProviderVaultListing};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

/// What the signed-in Google account's Nook root holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "root", rename_all = "camelCase")]
pub enum NookGoogleDriveVaultListing {
    /// The account has no Nook root yet; Connect & sync creates it.
    Absent,
    /// The account's Nook root and the vaults in its subdirectories.
    Found { listing: ProviderVaultListing },
}

/// Create a new private repository for an explicitly requested backup.
/// An existing or hidden repository cannot satisfy this operation.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn create_github_backup_repository(
    token: &str,
    repo: &str,
) -> Result<(), crate::NookRejection> {
    let token = nook_core::ProviderSecretText::try_from(token.to_owned())?;
    let name = nook_core::GithubRepoName::parse(repo)?;
    Ok(crate::GitHubStorageClient::new(&token)?.create_new_repository(&name).await?)
}

/// Resolve the one existing Nook root without creating one. Missing or
/// ambiguous roots cannot bind an existing vault to this device.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn existing_google_drive_vault_folder_id(
    access_token: &str,
) -> Result<String, crate::NookRejection> {
    let token = DriveStorageClient::access_token(access_token)?;
    Ok(DriveStorageClient::new(&token).existing_nook_root().await?.folder_id)
}

/// List the vaults in the account's Nook root without creating it, each with
/// how this device can open it. A root the user duplicated by hand fails
/// with `GoogleDriveVaultFolderAmbiguous`.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn list_google_drive_vaults(
    access_token: &str,
    session_app_id: &str,
) -> Result<tsify::Ts<NookGoogleDriveVaultListing>, crate::NookRejection> {
    let token = DriveStorageClient::access_token(access_token)?;
    let listing = match DriveStorageClient::new(&token)
        .find_vault_folder()
        .await?
    {
        DriveVaultFolderSelection::Create => NookGoogleDriveVaultListing::Absent,
        DriveVaultFolderSelection::Existing(folder_id) => {
            let root = DriveEventParent::shared_folder_id(folder_id.as_str());
            NookGoogleDriveVaultListing::Found {
                listing: DriveVaultListing {
                    token: &token,
                    root: Cow::Owned(root),
                }
                .listing(session_app_id)
                .await?,
            }
        }
    };
    Ok(listing.encode()?)
}

/// The fixed name of every provider account's Nook root.
#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn nook_provider_root_name() -> String {
    nook_core::NOOK_PROVIDER_ROOT_NAME.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn drive_listings_say_whether_the_root_exists() -> anyhow::Result<()> {
        assert_eq!(nook_provider_root_name(), "meta-secret-nook");
        assert_eq!(
            serde_json::to_value(NookGoogleDriveVaultListing::Absent)?,
            serde_json::json!({ "root": "absent" })
        );
        let found = serde_json::to_value(NookGoogleDriveVaultListing::Found {
            listing: ProviderVaultListing {
                vaults: Vec::new(),
                keyrings: Vec::new(),
            },
        })?;
        assert_eq!(
            found,
            serde_json::json!({
                "root": "found",
                "listing": {
                    "vaults": [],
                    "keyrings": [],
                },
            })
        );
        Ok(())
    }
}
