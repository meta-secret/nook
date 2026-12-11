#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use super::window;
use crate::NookError;
use crate::TypedOutput;
use crate::storage::drive_shared::DriveVaultFolderConnection;
use nook_core::{ClientRunMode, RuntimeConfigValue, VaultRuntimePolicy};
use nook_i18n::SupportedAppLocale;
use wasm_bindgen::prelude::wasm_bindgen;

#[tsify::declare]
pub type NookAppLocale = nook_i18n::SupportedAppLocale;

impl NookBrowserLocale {
    fn browser_language_tags() -> Vec<String> {
        let navigator = window().navigator();
        let mut tags = navigator
            .languages()
            .iter()
            .filter_map(|value| value.as_string())
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>();

        if tags.is_empty()
            && let Some(language) = navigator.language()
        {
            let language = language.trim();
            if !language.is_empty() {
                tags.push(language.to_owned());
            }
        }

        tags
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookBrowserLocale {
    language_tags: Vec<String>,
}

#[wasm_bindgen]
impl NookBrowserLocale {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            language_tags: NookBrowserLocale::browser_language_tags(),
        }
    }

    #[wasm_bindgen]
    pub fn from_tags(tags: Vec<String>) -> Self {
        Self {
            language_tags: tags,
        }
    }

    #[wasm_bindgen]
    #[must_use]
    pub fn language_tags(&self) -> Vec<String> {
        self.language_tags.clone()
    }

    #[wasm_bindgen]

    pub fn app_locale(&self) -> Result<tsify::Ts<NookAppLocale>, crate::NookRejection> {
        let result = { SupportedAppLocale::resolve(self.language_tags.iter().map(String::as_str)) };
        Ok(result.encode()?)
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookClientRunMode {
    Local,
    Dev,
    Prod,
}

impl From<NookClientRunMode> for nook_core::ClientRunMode {
    fn from(value: NookClientRunMode) -> Self {
        match value {
            NookClientRunMode::Local => Self::Local,
            NookClientRunMode::Dev => Self::Dev,
            NookClientRunMode::Prod => Self::Prod,
        }
    }
}

impl From<nook_core::ClientRunMode> for NookClientRunMode {
    fn from(value: nook_core::ClientRunMode) -> Self {
        match value {
            ClientRunMode::Local => Self::Local,
            ClientRunMode::Dev => Self::Dev,
            ClientRunMode::Prod => Self::Prod,
        }
    }
}

#[wasm_bindgen]
pub struct NookClientRunModeUtil;

#[wasm_bindgen]
impl NookClientRunModeUtil {
    pub fn parse(mode: &str) -> Result<NookClientRunMode, crate::NookRejection> {
        ClientRunMode::try_from(mode)
            .map(Into::into)
            .map_err(|error| NookError::invariant(&error))
            .map_err(Into::into)
    }
}

#[tsify::declare]
pub type NookStorageConnection = nook_core::StorageConnection;

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookGoogleDriveFolder {
    id: String,
    name: String,
    origin: NookDriveRootOrigin,
}

/// Whether Connect & sync found the account's Nook root or created it.
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookDriveRootOrigin {
    /// Connect & sync created the root.
    Created,
    /// The root existed before; its encrypted events stay.
    Existing,
}

impl NookGoogleDriveFolder {
    pub(crate) fn new(connection: DriveVaultFolderConnection) -> Self {
        Self {
            id: connection.id,
            name: connection.name,
            origin: connection.origin,
        }
    }
}

#[wasm_bindgen]
impl NookGoogleDriveFolder {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn id(&self) -> String {
        self.id.clone()
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn name(&self) -> String {
        self.name.clone()
    }

    /// Whether the root existed before Connect & sync or was created by it.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn origin(&self) -> NookDriveRootOrigin {
        self.origin
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookRuntimeConfig {
    policy: nook_core::VaultRuntimePolicy,
}

/// Thin wasm adapter over portable vault client/session policy. Svelte keeps
/// reactive values; this object owns no browser state and only evaluates core
/// transitions and predicates.
#[wasm_bindgen]
impl NookRuntimeConfig {
    #[wasm_bindgen(constructor)]
    pub fn new(run_mode: NookClientRunMode, e2e_expose_vault: bool) -> Self {
        Self {
            policy: VaultRuntimePolicy::new(run_mode.into(), (e2e_expose_vault).into()),
        }
    }

    #[wasm_bindgen(getter, js_name = runMode)]
    #[must_use]
    pub fn run_mode(&self) -> NookClientRunMode {
        self.policy.run_mode().into()
    }

    #[wasm_bindgen(getter, js_name = isLocal)]
    #[must_use]
    pub fn is_local(&self) -> bool {
        self.policy.run_mode() == ClientRunMode::Local
    }

    #[wasm_bindgen(getter, js_name = isDev)]
    #[must_use]
    pub fn is_dev(&self) -> bool {
        self.policy.run_mode() == ClientRunMode::Dev
    }

    #[wasm_bindgen(getter, js_name = isProd)]
    #[must_use]
    pub fn is_prod(&self) -> bool {
        self.policy.run_mode() == ClientRunMode::Prod
    }

    #[wasm_bindgen(getter, js_name = e2eExposeVault)]
    #[must_use]
    pub fn e2e_expose_vault(&self) -> bool {
        self.policy.expose_test_capabilities()
    }

    #[must_use]
    pub fn allow_fast_idle(&self) -> bool {
        self.policy.allow_fast_idle()
    }

    #[wasm_bindgen]
    #[must_use]
    pub fn allow_fast_sync(&self) -> bool {
        self.policy.allow_fast_sync()
    }

    #[wasm_bindgen]
    #[must_use]
    pub fn expose_debug_hooks(&self) -> bool {
        self.policy.expose_debug_hooks()
    }

    #[wasm_bindgen]
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `resolve_vault_idle_timeout_ms` timestamp or duration through a JavaScript Number scalar"
        )
    )]
    pub fn resolve_vault_idle_timeout_ms(&self, raw_timeout_ms: &str) -> u32 {
        self.policy
            .resolve_vault_idle_timeout_ms(RuntimeConfigValue::Set(raw_timeout_ms))
            .into()
    }

    #[wasm_bindgen]
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `resolve_default_vault_idle_timeout_ms` timestamp or duration through a JavaScript Number scalar"
        )
    )]
    pub fn resolve_default_vault_idle_timeout_ms(&self) -> u32 {
        self.policy
            .resolve_vault_idle_timeout_ms(RuntimeConfigValue::Unset)
            .into()
    }

    #[wasm_bindgen]
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `resolve_vault_idle_warning_ms` timestamp or duration through a JavaScript Number scalar"
        )
    )]
    pub fn resolve_vault_idle_warning_ms(&self, raw_warning_ms: &str) -> u32 {
        self.policy
            .resolve_vault_idle_warning_ms(RuntimeConfigValue::Set(raw_warning_ms))
            .into()
    }

    #[wasm_bindgen]
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `resolve_default_vault_idle_warning_ms` timestamp or duration through a JavaScript Number scalar"
        )
    )]
    pub fn resolve_default_vault_idle_warning_ms(&self) -> u32 {
        self.policy
            .resolve_vault_idle_warning_ms(RuntimeConfigValue::Unset)
            .into()
    }

    #[wasm_bindgen]
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `resolve_vault_sync_interval_ms` timestamp or duration through a JavaScript Number scalar"
        )
    )]
    pub fn resolve_vault_sync_interval_ms(&self, raw_interval_ms: &str) -> u32 {
        self.policy
            .resolve_vault_sync_interval_ms(RuntimeConfigValue::Set(raw_interval_ms))
            .into()
    }

    #[wasm_bindgen]
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `resolve_default_vault_sync_interval_ms` timestamp or duration through a JavaScript Number scalar"
        )
    )]
    pub fn resolve_default_vault_sync_interval_ms(&self) -> u32 {
        self.policy
            .resolve_vault_sync_interval_ms(RuntimeConfigValue::Unset)
            .into()
    }

    #[wasm_bindgen]
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: converts sync durations to and from JavaScript Number scalars"
        )
    )]
    pub fn next_vault_sync_interval_ms(&self, base_ms: u32, current_ms: u32) -> u32 {
        self.policy
            .next_vault_sync_interval_ms(base_ms.into(), current_ms.into())
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn locale_run_modes_and_storage_wrappers_project_successful_values()
    -> Result<(), crate::NookRejection> {
        let locale = NookBrowserLocale::from_tags(vec!["ru-RU".to_owned(), "en-US".to_owned()]);
        assert_eq!(locale.language_tags(), vec!["ru-RU", "en-US"]);
        assert_eq!(locale.app_locale()?.to_rust()?.code(), "ru");

        assert_eq!(
            NookClientRunModeUtil::parse("local")?,
            NookClientRunMode::Local
        );
        assert_eq!(NookClientRunModeUtil::parse("dev")?, NookClientRunMode::Dev);
        assert_eq!(
            NookClientRunModeUtil::parse("prod")?,
            NookClientRunMode::Prod
        );

        let folder = NookGoogleDriveFolder::new(DriveVaultFolderConnection {
            id: "folder-1".to_owned(),
            name: "Vault".to_owned(),
            origin: NookDriveRootOrigin::Existing,
        });
        assert_eq!(folder.id(), "folder-1");
        assert_eq!(folder.name(), "Vault");
        assert_eq!(folder.origin(), NookDriveRootOrigin::Existing);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn runtime_config_projects_each_mode_and_resolved_defaults() {
        let local = NookRuntimeConfig::new(NookClientRunMode::Local, true);
        assert_eq!(local.run_mode(), NookClientRunMode::Local);
        assert!(local.is_local());
        assert!(!local.is_dev());
        assert!(!local.is_prod());
        assert!(local.e2e_expose_vault());

        let dev = NookRuntimeConfig::new(NookClientRunMode::Dev, false);
        assert_eq!(dev.run_mode(), NookClientRunMode::Dev);
        assert!(!dev.is_local());
        assert!(dev.is_dev());
        assert!(!dev.is_prod());
        assert!(!dev.e2e_expose_vault());

        let prod = NookRuntimeConfig::new(NookClientRunMode::Prod, false);
        assert_eq!(prod.run_mode(), NookClientRunMode::Prod);
        assert!(!prod.is_local());
        assert!(!prod.is_dev());
        assert!(prod.is_prod());
        assert_eq!(prod.next_vault_sync_interval_ms(60_000, 120_000), 240_000);
        assert_eq!(
            prod.resolve_vault_idle_timeout_ms("bad"),
            prod.resolve_default_vault_idle_timeout_ms()
        );
        assert_eq!(
            prod.resolve_vault_idle_warning_ms("bad"),
            prod.resolve_default_vault_idle_warning_ms()
        );
        assert_eq!(
            prod.resolve_vault_sync_interval_ms("bad"),
            prod.resolve_default_vault_sync_interval_ms()
        );
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn runtime_adapters_project_all_modes_and_overrides_in_wasm() -> Result<(), crate::NookRejection>
    {
        let locale = NookBrowserLocale::from_tags(vec!["de-DE".into(), "ru-RU".into()]);
        assert_eq!(locale.language_tags(), vec!["de-DE", "ru-RU"]);
        assert_eq!(locale.app_locale()?.to_rust()?.code(), "ru");

        for (raw, expected) in [
            ("local", NookClientRunMode::Local),
            ("dev", NookClientRunMode::Dev),
            ("prod", NookClientRunMode::Prod),
        ] {
            assert_eq!(NookClientRunModeUtil::parse(raw).unwrap(), expected);
        }
        assert!(NookClientRunModeUtil::parse("unknown").is_err());

        let folder = NookGoogleDriveFolder::new(DriveVaultFolderConnection {
            id: "folder".into(),
            name: "Vault".into(),
            origin: NookDriveRootOrigin::Created,
        });
        assert_eq!(folder.id(), "folder");
        assert_eq!(folder.name(), "Vault");
        assert_eq!(folder.origin(), NookDriveRootOrigin::Created);

        for (mode, local, dev, prod) in [
            (NookClientRunMode::Local, true, false, false),
            (NookClientRunMode::Dev, false, true, false),
            (NookClientRunMode::Prod, false, false, true),
        ] {
            let config = NookRuntimeConfig::new(mode, true);
            assert_eq!(config.run_mode(), mode);
            assert_eq!(config.is_local(), local);
            assert_eq!(config.is_dev(), dev);
            assert_eq!(config.is_prod(), prod);
            assert!(config.e2e_expose_vault());
            let _ = config.allow_fast_idle();
            let _ = config.allow_fast_sync();
            let _ = config.expose_debug_hooks();
            let _ = config.resolve_vault_idle_timeout_ms("1200");
            let _ = config.resolve_default_vault_idle_timeout_ms();
            let _ = config.resolve_vault_idle_warning_ms("300");
            let _ = config.resolve_default_vault_idle_warning_ms();
            let _ = config.resolve_vault_sync_interval_ms("500");
            let _ = config.resolve_default_vault_sync_interval_ms();
        }
        Ok(())
    }
}
