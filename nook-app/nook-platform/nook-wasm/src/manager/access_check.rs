//! Where the manager reads a provider's keyrings and vaults from, and the
//! access checks against them. The current provider (iCloud, GitHub, Google
//! Drive, S3, or a local folder this session is connected to or has staged for
//! a recovery) is read with the session's credentials; a Drive account, a
//! folder, or an S3 location can also be read on its own. Checks write nothing.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::{TypedInput, TypedOutput};
use nook_core::{CredentialCheckReport, KeyringId};
use nook_i18n::keys;
use std::mem;
use wasm_bindgen::prelude::wasm_bindgen;

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::{NookVaultManager, PreparedProvider};
use crate::NookError;
use crate::public_api::{CheckedPasskey, DerivedPasskey, NookRemoteSource};
use crate::storage::opened_location::OpenedLocation;
use crate::storage::provider_vault_listing::SourceContents;

/// Where a keyring operation or a check reads keyrings and vaults from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", content = "source", rename_all = "camelCase")]
pub enum NookProviderSource {
    /// The provider this session is connected to or has staged for a
    /// recovery, read with the credentials the session already holds.
    CurrentProvider,
    /// One provider location the page names.
    Remote(NookRemoteSource),
}

#[derive(Default)]
pub(in crate::manager) enum KeyringCheck {
    #[default]
    Unchecked,
    Opened(Box<CheckedKeyring>),
}

/// The latest user-selected passkey that proved keyring membership on the
/// open provider list. Only the intended source and keyring may consume it.
pub(in crate::manager) struct CheckedKeyring {
    source: NookProviderSource,
    keyring_id: KeyringId,
    passkey: DerivedPasskey,
}

impl NookVaultManager {
    pub(in crate::manager) fn take_checked_keyring(
        &mut self,
        source: &NookProviderSource,
        keyring_id: &KeyringId,
    ) -> Result<DerivedPasskey, NookError> {
        match mem::take(&mut self.checked_keyring) {
            KeyringCheck::Opened(checked)
                if &checked.source == source && &checked.keyring_id == keyring_id =>
            {
                Ok(checked.passkey)
            }
            KeyringCheck::Unchecked | KeyringCheck::Opened(_) => Err(NookError::invariant(
                keys::ProviderIdentitiesKey::AddFailed.as_str(),
            )),
        }
    }

    pub(in crate::manager) fn check_keyring_with(
        &mut self,
        source: NookProviderSource,
        contents: SourceContents,
        passkey: DerivedPasskey,
    ) -> Result<tsify::Ts<CredentialCheckReport>, NookError> {
        let report = contents.access_check(&passkey).keyring_report()?;
        let encoded = report.encode()?;
        if let Some(keyring_id) = report.opened_keyring() {
            self.checked_keyring = KeyringCheck::Opened(Box::new(CheckedKeyring {
                source,
                keyring_id: keyring_id.clone(),
                passkey,
            }));
        }
        Ok(encoded)
    }

    /// A source's keyring logs and vaults, read without any key.
    pub(crate) async fn provider_source_contents(
        &self,
        source: &NookProviderSource,
    ) -> Result<SourceContents, NookError> {
        match (source, &self.storage.provider) {
            // This browser's own store is no provider: nothing to check.
            (NookProviderSource::CurrentProvider, PreparedProvider::ThisBrowser) => {
                Ok(SourceContents::empty())
            }
            (NookProviderSource::CurrentProvider, PreparedProvider::Remote(remote)) => {
                OpenedLocation::from(remote).contents().await
            }
            (NookProviderSource::Remote(source), _) => source.open().await?.contents().await,
        }
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// The recovery picker may show member details for the keyring opened
    /// by this check. The key stays on this manager only for a match.
    pub async fn check_keyring_passkey(
        &mut self,
        source: &tsify::Ts<NookProviderSource>,
        rp_id: &str,
    ) -> Result<tsify::Ts<CredentialCheckReport>, crate::NookRejection> {
        self.clear_keyring_passkey_check();
        let source = source.decode()?;
        let contents = self.provider_source_contents(&source).await?;
        let passkey = CheckedPasskey { rp_id }.derive().await?;
        self.check_keyring_with(source, contents, passkey)
            .map_err(Into::into)
    }

    /// Closing or refreshing the recovery list discards its checked key.
    pub fn clear_keyring_passkey_check(&mut self) {
        self.checked_keyring = KeyringCheck::Unchecked;
    }

    /// Ask for one passkey and report which of the source's keyrings and
    /// vaults it opens, each proven by decrypting its key and name.
    pub async fn check_passkey_access_from(
        &self,
        source: &tsify::Ts<NookProviderSource>,
        rp_id: &str,
    ) -> Result<tsify::Ts<CredentialCheckReport>, crate::NookRejection> {
        let source = source.decode()?;
        self.provider_source_contents(&source)
            .await?
            .check_passkey(rp_id)
            .await
            .map_err(Into::into)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::manager::PreparedProvider;
    use crate::public_api::{NookAccessCheckSource, NookRemoteSource};
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::test_fixtures::WasmFixture;
    use nook_core::ProviderSecretText;
    use nook_core::{DriveVaultFolderLookup, S3Connection, StoreId};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn a_drive_root_without_keyrings_holds_nothing_and_writes_nothing() -> anyhow::Result<()>
    {
        const LIST: &str = "drive/v3/files?";
        let root = format!(
            r#"{{"files":[{{"id":"nook-root","name":"{}","mimeType":"application/vnd.google-apps.folder"}}]}}"#,
            DriveVaultFolderLookup::root_name()
        );
        let empty = r#"{"files":[]}"#;
        let stub = FetchStub::install(vec![
            FetchRoute::ok("GET", LIST, &root),
            FetchRoute::ok("GET", LIST, empty),
            FetchRoute::ok("GET", LIST, empty),
            FetchRoute::ok("GET", LIST, empty),
        ])?;
        let contents = NookAccessCheckSource::Remote(NookRemoteSource::GoogleDrive {
            access_token: ProviderSecretText::try_from("drive-access-token".to_owned())?,
        })
        .contents()
        .await?;

        assert!(contents.keyring_logs.is_empty());
        assert!(contents.vaults.is_empty());
        let calls = stub.calls();
        assert!(!calls.is_empty());
        assert!(calls.iter().all(|call| call.starts_with("GET ")));
        Ok(())
    }

    /// Decision 3: Check access lists every keyring the provider holds,
    /// one that keeps no vault there included.
    #[wasm_bindgen_test]
    async fn the_current_provider_reports_a_keyring_that_files_no_vault() -> anyhow::Result<()> {
        let mut draft = WasmFixture::s3_draft();
        draft.key_prefix = StoreId::generate()?.to_string();
        let prefix = format!("{}/meta-secret-nook/", draft.key_prefix);
        let query = format!("prefix={}%2Fmeta-secret-nook%2F", draft.key_prefix);
        let connection = S3Connection::try_from(draft)?;
        let keyring = KeyringId::parse("idn_abcdefghijk")?;
        let folder = format!("{prefix}{}/", keyring.as_str());
        let root = format!(
            "<ListBucketResult><IsTruncated>false</IsTruncated>\
             <CommonPrefixes><Prefix>{folder}</Prefix></CommonPrefixes>\
             </ListBucketResult>"
        );
        let keyring_folder = format!(
            "<ListBucketResult><IsTruncated>false</IsTruncated>\
             <CommonPrefixes><Prefix>{folder}log/</Prefix></CommonPrefixes>\
             </ListBucketResult>"
        );
        let mut routes = Vec::new();
        // Check access lists the vault and keyring namespaces independently.
        for _ in 0..2 {
            routes.push(FetchRoute::ok("GET", &query, &root));
            routes.push(FetchRoute::ok("GET", "idn_abcdefghijk%2F", &keyring_folder));
        }
        routes.extend(WasmFixture::s3_keyring_routes(&connection, &keyring)?);
        let stub = FetchStub::install(routes)?;
        let mut manager = NookVaultManager::new();
        manager.storage.provider = PreparedProvider::from(connection);
        let contents = manager
            .provider_source_contents(&NookProviderSource::CurrentProvider)
            .await?;
        assert!(contents.vaults.is_empty());
        let keyrings: Vec<&str> = contents
            .keyring_logs
            .iter()
            .map(|log| log.keyring_id.as_str())
            .collect();
        assert_eq!(keyrings, ["idn_abcdefghijk"]);
        assert!(stub.calls().iter().all(|call| call.starts_with("GET ")));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn a_session_without_a_sync_provider_has_nothing_to_check() -> anyhow::Result<()> {
        let manager = NookVaultManager::new();

        let contents = manager
            .provider_source_contents(&NookProviderSource::CurrentProvider)
            .await?;

        assert!(contents.keyring_logs.is_empty());
        assert!(contents.vaults.is_empty());
        Ok(())
    }
}
