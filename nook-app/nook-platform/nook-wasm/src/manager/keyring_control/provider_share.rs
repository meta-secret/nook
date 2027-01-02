//! The keyring's sync providers, handed from the web app to its other apps.
//!
//! After its providers change, the web app seals its remote providers to each
//! other app of the keyring (`keyring_provider_shares`), with each member's
//! key from the keyring's log, and posts them to the browser extension. The
//! extension takes the copy sealed to a key it holds
//! (`take_keyring_provider_shares`), locked or not: those providers replace
//! its remote ones, so an added provider arrives and a removed one goes.

use crate::manager::ManagerError;
use crate::{TypedInput, TypedOutput};
use std::mem;

use nook_core::{
    ActiveVaultScope, AppId, AppKeyMembership, AuthProvidersSnapshot, KeyringControlState,
    KeyringId, MultiDeviceError, StorageProvider,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::manager::NookVaultManager;
use crate::storage::auth_providers::{
    PresealedProviderMerge, PresealedProviderSnapshotPublication,
};
use crate::storage::keyring::StoredKeyringProtection;
use crate::{AuthProviderDatabase, NookDatabase, NookError};

/// The keyring's remote providers sealed to one of its apps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookAppProviderShare {
    pub app_id: String,
    pub providers: Vec<StorageProvider>,
}

/// One copy of the keyring's remote providers per other app of the keyring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookKeyringProviderShares {
    pub apps: Vec<NookAppProviderShare>,
}

/// Shares as the extension receives them over the website bridge, decoded
/// here; whatever is left of them is wiped once they are taken.
#[derive(Serialize, Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "unknown")]
pub struct NookKeyringProviderSharesAdmission(pub NookKeyringProviderShares);

#[wasm_bindgen]
impl NookVaultManager {
    /// This app's remote providers sealed to each other app of the keyring
    /// in use. A key with no keyring, or a keyring with no log yet, has no
    /// other apps to hand them to.
    #[wasm_bindgen]
    pub async fn keyring_provider_shares(
        &self,
    ) -> Result<tsify::Ts<NookKeyringProviderShares>, crate::NookRejection> {
        let app_key = self.unlocked_app_key()?;
        let membership = NookDatabase::load_keyring_directory()
            .await?
            .keyring_for_app_key(&app_key)
            .map_err(NookError::from)?;
        let mut apps = Vec::new();
        if let AppKeyMembership::Enrolled(keyring_id) = membership {
            let log = NookDatabase::load_keyring_log(&keyring_id).await?;
            if !log.is_empty() {
                let state = KeyringControlState::project(&log).map_err(crate::NookError::from)?;
                let shares = AuthProviderDatabase::load_auth_providers(&app_key)
                    .await?
                    .shares_for_keyring_apps(&state, app_key.app_id())
                    .map_err(MultiDeviceError::from)?;
                apps = shares
                    .into_iter()
                    .map(|share| NookAppProviderShare {
                        app_id: share.app_id.as_str().to_owned(),
                        providers: share.providers,
                    })
                    .collect();
            }
        }
        Ok(NookKeyringProviderShares { apps }.encode()?)
    }

    /// Take the copies sealed to an app key this installation holds; the
    /// keyring's other apps' copies are not for it. Returns how many
    /// providers it took: none when no copy was for it, or when the keyring
    /// has no remote provider left.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the count of providers taken as a JavaScript Number scalar"
        )
    )]
    pub async fn take_keyring_provider_shares(
        &self,
        shares: &tsify::Ts<NookKeyringProviderSharesAdmission>,
    ) -> Result<u32, crate::NookRejection> {
        let mut shares = shares.decode()?;
        let mut taken = 0_usize;
        for share in &mut shares.0.apps {
            let app_id = AppId::parse(&share.app_id)?;
            if matches!(
                NookDatabase::load_entry_for_app_id(&app_id).await?,
                StoredKeyringProtection::Unprotected
            ) {
                continue;
            }
            let snapshot = AuthProvidersSnapshot {
                providers: mem::take(&mut share.providers),
                active_vault_store_id: ActiveVaultScope::Unselected,
            };
            let provider_count = snapshot.providers.len();
            PresealedProviderSnapshotPublication {
                app_id: &app_id,
                snapshot,
                merge: PresealedProviderMerge::KeyringProviders,
            }
            .save_import()
            .await?;
            taken += provider_count;
        }
        Ok(u32::try_from(taken).map_err(ManagerError::ProviderShareCount)?)
    }

    /// Save sync providers for a keyring added beside the one in use,
    /// sealed to the keyring's own key on this browser as the keyring hands
    /// its providers to another app. The keyring syncs through them once it
    /// is opened, so the sign-in that found it serves it too.
    #[wasm_bindgen]
    pub async fn save_added_keyring_providers(
        &self,
        keyring_id: String,
        snapshot: &tsify::Ts<AuthProvidersSnapshot>,
    ) -> Result<(), crate::NookRejection> {
        let keyring_id = KeyringId::parse(&keyring_id)?;
        let snapshot = snapshot.decode()?;
        let key_store = NookDatabase::load_local_key_store().await?;
        let entry = key_store
            .entry(&keyring_id)
            .require_protected()
            .map_err(NookError::from)?;
        let public_key = NookDatabase::load_keyring_directory()
            .await?
            .keyrings()
            .iter()
            .find(|record| record.keyring_id == keyring_id)
            .and_then(|record| {
                record
                    .members
                    .iter()
                    .find(|member| &member.app_id == entry.app_id())
            })
            .map(|member| member.public_key.clone())
            .ok_or_else(|| {
                crate::NookError::Precondition(nook_core::EnginePrecondition::NotKeyringMember)
            })?;
        let sealed = snapshot
            .seal_credentials_for(&public_key)
            .map_err(MultiDeviceError::from)?;
        PresealedProviderSnapshotPublication {
            app_id: entry.app_id(),
            snapshot: sealed,
            merge: PresealedProviderMerge::KeyringProviders,
        }
        .save()
        .await?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::storage::auth_providers::ProviderSnapshotPublication;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{
        AppKey, ProviderSecretText, ProviderVaultScope, SigningIdentity, StoredProvider,
    };
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    fn github(id: &str, pat: &str) -> anyhow::Result<StorageProvider> {
        Ok(WasmFixture::github_row(id, pat, "nook")?)
    }

    fn local_row() -> StorageProvider {
        StorageProvider::never_synced(
            "local".to_owned(),
            ProviderVaultScope::Unscoped,
            "2026-10-29T00:00:00Z".to_owned(),
            StoredProvider::Local {},
        )
    }

    fn token(rows: &[StorageProvider], index: usize) -> anyhow::Result<&ProviderSecretText> {
        let row = rows
            .get(index)
            .ok_or_else(|| anyhow::anyhow!("expected a row at {index}"))?;
        match row.provider.secrets().as_slice() {
            [secret] => Ok(*secret),
            other => anyhow::bail!("expected one credential, found {}", other.len()),
        }
    }

    async fn unlocked_web_app() -> anyhow::Result<NookVaultManager> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        Ok(manager)
    }

    async fn save(
        manager: &NookVaultManager,
        providers: Vec<StorageProvider>,
    ) -> anyhow::Result<()> {
        ProviderSnapshotPublication {
            identity: &manager.device_identity()?,
            snapshot: &AuthProvidersSnapshot {
                providers,
                active_vault_store_id: ActiveVaultScope::Unselected,
            },
        }
        .save()
        .await?;
        Ok(())
    }

    async fn shares(manager: &NookVaultManager) -> anyhow::Result<NookKeyringProviderShares> {
        Ok(WasmFixture::js(manager.keyring_provider_shares().await)?.decode()?)
    }

    #[wasm_bindgen_test]
    async fn the_web_app_seals_its_remote_providers_to_the_extension_it_added() -> anyhow::Result<()>
    {
        let mut manager = unlocked_web_app().await?;
        save(
            &manager,
            vec![local_row(), github("github", "github_pat_11SHARE")?],
        )
        .await?;
        // A key with no keyring log yet has no other apps.
        assert!(shares(&manager).await?.apps.is_empty());

        WasmFixture::js(manager.ensure_keyring_control_log().await)?;
        let extension = AppKey::generate();
        let (signer, _) = SigningIdentity::generate()?;
        WasmFixture::js(
            manager
                .add_keyring_member(
                    extension.app_id().to_string(),
                    String::from(extension.public_key()),
                    nook_core::DeviceSigningPublicKey::from(&signer).to_string(),
                    "Nook Extension".to_owned(),
                )
                .await,
        )?;

        let shared = shares(&manager).await?;
        assert_eq!(shared.apps.len(), 1);
        let share = &shared.apps[0];
        assert_eq!(share.app_id, extension.app_id().as_str());
        assert_eq!(share.providers.len(), 1);
        let expected = ProviderSecretText::try_from("github_pat_11SHARE".to_owned())?;
        assert_ne!(token(&share.providers, 0)?, &expected);
        let opened = AuthProvidersSnapshot {
            providers: share.providers.clone(),
            active_vault_store_id: ActiveVaultScope::Unselected,
        }
        .open_credentials(&extension)
        .map_err(MultiDeviceError::from)?;
        let opened = AuthProvidersSnapshot::from(opened);
        assert_eq!(token(&opened.providers, 0)?, &expected);
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn the_extension_takes_only_its_own_copy_and_a_removal_reaches_it() -> anyhow::Result<()>
    {
        let mut manager = unlocked_web_app().await?;
        let held = manager.device_identity()?;
        save(
            &manager,
            vec![local_row(), github("old", "github_pat_old")?],
        )
        .await?;
        let other = AppKey::generate();
        let sealed_to = |key: &AppKey, providers: Vec<StorageProvider>| {
            AuthProvidersSnapshot {
                providers,
                active_vault_store_id: ActiveVaultScope::Unselected,
            }
            .seal_credentials_for(&key.public_key())
            .map(|sealed| AuthProvidersSnapshot::from(sealed).providers)
            .map_err(MultiDeviceError::from)
        };
        let handed = NookKeyringProviderShares {
            apps: vec![
                NookAppProviderShare {
                    app_id: other.app_id().as_str().to_owned(),
                    providers: sealed_to(&other, vec![github("drive", "for-the-other-app")?])?,
                },
                NookAppProviderShare {
                    app_id: held.app_id().as_str().to_owned(),
                    providers: sealed_to(&held, vec![github("added", "github_pat_added")?])?,
                },
            ],
        };

        assert_eq!(
            WasmFixture::js(
                manager
                    .take_keyring_provider_shares(&Tsify::into_ts(
                        &NookKeyringProviderSharesAdmission(handed)
                    )?)
                    .await
            )?,
            1
        );

        let stored = AuthProviderDatabase::load_auth_providers(&held).await?;
        let ids: Vec<&str> = stored.providers.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["local", "added"]);
        assert_eq!(
            token(&stored.providers, 1)?,
            &ProviderSecretText::try_from("github_pat_added".to_owned())?
        );
        assert!(
            AuthProviderDatabase::load_auth_providers(&other)
                .await?
                .providers
                .is_empty()
        );

        // The web app removed its last remote provider.
        let removed = NookKeyringProviderShares {
            apps: vec![NookAppProviderShare {
                app_id: held.app_id().as_str().to_owned(),
                providers: Vec::new(),
            }],
        };
        assert_eq!(
            WasmFixture::js(
                manager
                    .take_keyring_provider_shares(&Tsify::into_ts(
                        &NookKeyringProviderSharesAdmission(removed)
                    )?)
                    .await
            )?,
            0
        );
        let stored = AuthProviderDatabase::load_auth_providers(&held).await?;
        let ids: Vec<&str> = stored.providers.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["local"]);
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn plaintext_providers_are_refused() -> anyhow::Result<()> {
        let mut manager = unlocked_web_app().await?;
        let held = manager.device_identity()?;
        let plaintext = NookKeyringProviderShares {
            apps: vec![NookAppProviderShare {
                app_id: held.app_id().as_str().to_owned(),
                providers: vec![github("github", "github_pat_plaintext")?],
            }],
        };

        assert!(
            manager
                .take_keyring_provider_shares(&Tsify::into_ts(
                    &NookKeyringProviderSharesAdmission(plaintext)
                )?)
                .await
                .is_err()
        );
        assert!(
            AuthProviderDatabase::load_auth_providers(&held)
                .await?
                .providers
                .is_empty()
        );
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
