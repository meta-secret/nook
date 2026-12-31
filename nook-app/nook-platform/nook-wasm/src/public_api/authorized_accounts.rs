//! Shared provider targets and the accounts authorized to reach them.
//!
//! Google Drive and iCloud providers are always shared. These exports open or
//! create the Drive vault folder and manage its authorized accounts; the account
//! lists themselves are the providers' own sharing state.
use crate::DriveStorageClient;
use crate::DriveStorageClientShareFolderWithEmail;
use crate::NookError;
use crate::NookGoogleDriveFolder;
use crate::{TypedInput, TypedOutput};
use nook_core::{AuthorizedAccountEmail, AuthorizedAccountList, JoinerAccountCheck};
use wasm_bindgen::prelude::wasm_bindgen;

impl DriveStorageClient<'_> {
    async fn authorized_accounts(
        &self,
        folder_id: &str,
    ) -> Result<AuthorizedAccountList, crate::NookError> {
        Ok(AuthorizedAccountList::from_drive_permissions(
            &self.list_folder_permissions(folder_id).await?,
        ))
    }
}

/// The typed account list every export returns to the web layer.
struct AccountListOutput<'a>(&'a AuthorizedAccountList);

impl AccountListOutput<'_> {
    fn encode(self) -> Result<tsify::Ts<AuthorizedAccountList>, NookError> {
        Ok(self.0.encode()?)
    }
}

/// Open the signed-in account's one Nook root folder in My Drive: the existing
/// root when there is one, otherwise a new root only that account can reach
/// until accounts are authorized. Every keyring and vault syncs in its own
/// subdirectory of it. A root duplicated by hand fails with
/// `GoogleDriveVaultFolderAmbiguous`.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn connect_google_drive_vault_folder(
    access_token: &str,
) -> Result<NookGoogleDriveFolder, crate::NookRejection> {
    let token = DriveStorageClient::access_token(access_token)?;
    let folder = DriveStorageClient::new(&token)
        .connect_vault_folder()
        .await?;
    Ok(NookGoogleDriveFolder::new(folder))
}

/// The individual Google accounts the vault folder is shared with.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn list_google_drive_authorized_accounts(
    access_token: &str,
    folder_id: &str,
) -> Result<tsify::Ts<AuthorizedAccountList>, crate::NookRejection> {
    let token = DriveStorageClient::access_token(access_token)?;
    let accounts = DriveStorageClient::new(&token)
        .authorized_accounts(folder_id)
        .await?;
    AccountListOutput(&accounts).encode().map_err(Into::into)
}

/// Share the vault folder with one more Google account as a writer, then
/// return the refreshed list.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn add_google_drive_authorized_account(
    access_token: &str,
    folder_id: &str,
    email: &str,
) -> Result<tsify::Ts<AuthorizedAccountList>, crate::NookRejection> {
    let token = DriveStorageClient::access_token(access_token)?;
    let client = DriveStorageClient::new(&token);
    let email = client.authorized_accounts(folder_id).await?.addition(email)?;
    client
        .share_folder_with_email(DriveStorageClientShareFolderWithEmail {
            folder_id,
            email: &email,
        })
        .await?;
    AccountListOutput(&client.authorized_accounts(folder_id).await?).encode().map_err(Into::into)
}

/// Revoke one account's access to the vault folder, then return the
/// refreshed list. The owner's access cannot be revoked.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn remove_google_drive_authorized_account(
    access_token: &str,
    folder_id: &str,
    email: &str,
) -> Result<tsify::Ts<AuthorizedAccountList>, crate::NookRejection> {
    let token = DriveStorageClient::access_token(access_token)?;
    let client = DriveStorageClient::new(&token);
    let accounts = client.authorized_accounts(folder_id).await?;
    let account = accounts.removal(email)?;
    client
        .delete_folder_permission(folder_id, account)
        .await?;
    AccountListOutput(&client.authorized_accounts(folder_id).await?).encode().map_err(Into::into)
}

/// The iCloud accounts a fetched `CloudKit` share names.
#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn icloud_authorized_accounts(
    share: &tsify::Ts<nook_core::ICloudShareObservation>,
) -> Result<tsify::Ts<AuthorizedAccountList>, crate::NookRejection> {
    let share = share.decode()?;
    AccountListOutput(&AuthorizedAccountList::from_icloud_participants(
        &share.participants,
    ))
    .encode()
    .map_err(Into::into)
}

/// The account a device invite names, checked against the provider's list.
#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn authorized_invite_account(
    accounts: &tsify::Ts<AuthorizedAccountList>,
    email: &str,
) -> Result<tsify::Ts<AuthorizedAccountEmail>, crate::NookRejection> {
    let accounts = accounts.decode()?;
    Ok(accounts.invite_account(email)?.encode()?)
}

/// The joining device must be signed in with the account its invite names.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn verify_joiner_account(
    invited: &str,
    signed_in: &str,
) -> Result<(), crate::NookRejection> {
    Ok(JoinerAccountCheck { invited, signed_in }.verify()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{
        DrivePermissionObservation, ICloudParticipantObservation, ICloudShareObservation,
    };
    use tsify::Tsify;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn invites_and_joins_use_the_rust_account_rules() -> Result<(), crate::NookRejection> {
        let accounts =
            AuthorizedAccountList::from_drive_permissions(&[DrivePermissionObservation {
                id: "w".into(),
                permission_type: nook_core::DrivePermissionType::User,
                role: nook_core::DrivePermissionRole::Writer,
                email_address: "member@example.com".into(),
                deleted: false,
            }]);
        assert_eq!(
            authorized_invite_account(
                &AccountListOutput(&accounts).encode()?,
                " MEMBER@example.com "
            )?
            .decode()?,
            AuthorizedAccountEmail::try_from("member@example.com")?
        );
        assert!(
            authorized_invite_account(&AccountListOutput(&accounts).encode()?, "x@example.com")
                .is_err()
        );
        assert!(verify_joiner_account("member@example.com", "Member@Example.com").is_ok());
        assert!(verify_joiner_account("member@example.com", "other@example.com").is_err());

        let icloud = icloud_authorized_accounts(&Tsify::into_ts(&ICloudShareObservation {
            participants: vec![ICloudParticipantObservation {
                participant_id: "p".into(),
                participant_type: nook_core::ICloudParticipantType::Owner,
                permission: nook_core::ICloudParticipantPermission::ReadWrite,
                acceptance_status: nook_core::ICloudAcceptanceStatus::Accepted,
                email_address: "owner@icloud.com".into(),
            }],
        })?)?
        .to_rust()?;
        assert_eq!(icloud.accounts.len(), 1);
        Ok(())
    }
}
