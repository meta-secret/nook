//! Localized display forms selected by the vault and its paired applications.
use crate::keys::{SettingsKey, StatusBarKey, WorkspaceKey};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug)]
pub enum VaultCountMessage {
    KeyringKeys,
    Devices,
    SyncProviders,
}

impl VaultCountMessage {
    /// One and other are the two forms supplied by both shipped catalogs.
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: count supplied by the browser"
        )
    )]
    pub fn translation_key(self, count: u32) -> &'static str {
        match (self, count) {
            (Self::KeyringKeys, 1) => WorkspaceKey::CardKeyCountSingular.as_str(),
            (Self::KeyringKeys, _) => WorkspaceKey::CardKeyCountPlural.as_str(),
            (Self::Devices, 1) => SettingsKey::DeviceCountSingular.as_str(),
            (Self::Devices, _) => SettingsKey::DeviceCountPlural.as_str(),
            (Self::SyncProviders, 1) => StatusBarKey::SyncProvidersSingular.as_str(),
            (Self::SyncProviders, _) => StatusBarKey::SyncProvidersPlural.as_str(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::VaultCountMessage;
    use crate::{CatalogApplication, SupportedAppLocale};

    #[test]
    fn key_count_retains_the_locales_existing_one_and_other_forms() {
        for (locale, expected) in [
            (
                SupportedAppLocale::English,
                ["{count} keys", "{count} key", "{count} keys"],
            ),
            (
                SupportedAppLocale::Russian,
                ["Ключей: {count}", "{count} ключ", "Ключей: {count}"],
            ),
        ] {
            for (count, message) in [0, 1, 2].into_iter().zip(expected) {
                let key = VaultCountMessage::KeyringKeys.translation_key(count);
                assert_eq!(
                    CatalogApplication::Simple.translate_key(locale, key),
                    message
                );
            }
        }
    }
}
