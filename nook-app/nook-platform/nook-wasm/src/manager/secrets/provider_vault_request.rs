//! Asking the members of a vault the signed-in Google account's Nook folder
//! holds to grant this app access.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_core::{EventLogLocation, StoreId};
use wasm_bindgen::prelude::wasm_bindgen;

use super::NookVaultManager;
use crate::storage::checked_event_write::{CheckedEventWrite, CheckedEventWriteRequest};
use crate::storage::provider_vault_listing::{DriveVaultListing, DriveVaultWrite};

#[wasm_bindgen]
impl NookVaultManager {
    /// Ask the members of a vault in the account's Nook folder to grant this
    /// app access. The request carries this app's public keys only; a member
    /// approves it when its device syncs the vault.
    #[wasm_bindgen]
    pub async fn request_google_drive_vault_access(
        &mut self,
        access_token: String,
        store_id: String,
    ) -> Result<(), crate::NookRejection> {
        let access_token = zeroize::Zeroizing::new(access_token);
        let store_id = StoreId::parse(&store_id)?;
        let token = crate::DriveStorageClient::access_token(&access_token)?;
        drop(access_token);
        let root = crate::DriveStorageClient::new(&token)
            .existing_nook_root()
            .await?;
        let listing = DriveVaultListing {
            token: &token,
            root,
        };
        let events = listing.vault_events(&store_id).await?;
        let app_key = self.unlocked_app_key()?;
        let approved = events.iter().map(|event| event.event_id.clone()).collect();
        let signing = self.ensure_signing_identity().await?;
        let created_at =
            nook_core::IsoTimestamp::parse(&crate::BrowserTimestamp::now().into_iso_string())?;
        let (request, bytes) = nook_core::ProviderVaultAccessRequest {
            store_id: &store_id,
            events,
            app_key: &app_key,
            signing: &signing,
            created_at: &created_at,
        }
        .build()?;
        let event_id = request.id()?;
        let location = EventLogLocation::Vault(store_id);
        let event = CheckedEventWrite::try_from(CheckedEventWriteRequest {
            bytes: std::borrow::Cow::Owned(bytes),
            event_id: &event_id,
            location: &location,
            provider: crate::storage::checked_event_write::EventWriteProvider::Drive,
        })?;
        listing
            .put_vault_event(DriveVaultWrite {
                event,
                approved: &approved,
            })
            .await?;
        Ok(())
    }
}
