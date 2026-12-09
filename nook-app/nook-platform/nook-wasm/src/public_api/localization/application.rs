//! Typed browser adapters for a vault's or extension's localization scope.
use crate::application::ConfiguredVaultApplication;
use crate::types::NookAppLocale;
use crate::{TypedInput, TypedOutput};
use nook_core::VaultApplication;
use nook_i18n::release_routes::ReleaseRoute;
use nook_i18n::{
    CatalogApplication, ResolveErrorMessageRequest, SupportedAppLocale,
    TranslateFromCatalogRequest, TranslateWithReplacementsRequest,
};
use serde::{Deserialize, Serialize};
use tsify::{Ts, Tsify};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

impl ConfiguredVaultApplication {
    fn catalog_application() -> CatalogApplication {
        match Self::configured_vault_application() {
            VaultApplication::Simple => CatalogApplication::Simple,
            VaultApplication::Sentinel => CatalogApplication::Sentinel,
            VaultApplication::Extension => CatalogApplication::Extension,
            VaultApplication::UnifiedDevelopment => CatalogApplication::Full,
        }
    }
}

#[derive(Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NookStoredLocale {
    Missing,
    Saved { value: String },
}

impl NookStoredLocale {
    fn value(&self) -> Option<&str> {
        match self {
            Self::Missing => None,
            Self::Saved { value } => Some(value),
        }
    }
}

#[derive(Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookLocaleOption {
    #[tsify(type = "NookAppLocale")]
    value: SupportedAppLocale,
    label: &'static str,
    display_code: String,
}

#[derive(Serialize, Tsify)]
#[serde(transparent)]
pub struct NookLocaleOptions(Vec<NookLocaleOption>);

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn supported_app_locales() -> Result<Ts<NookLocaleOptions>, JsError> {
    Ok(NookLocaleOptions(
        SupportedAppLocale::ALL
            .into_iter()
            .map(|value| NookLocaleOption {
                value,
                label: value.autonym(),
                display_code: value.code().to_ascii_uppercase(),
            })
            .collect(),
    )
    .encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn resolve_preferred_app_locale(
    saved: &Ts<NookStoredLocale>,
    tags: Vec<String>,
) -> Result<Ts<NookAppLocale>, JsError> {
    Ok(SupportedAppLocale::preferred(saved.decode()?.value(), tags).encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn release_route_locale(relative_path: &str) -> Result<Ts<NookAppLocale>, JsError> {
    let locale = match ReleaseRoute::from_relative_path(relative_path) {
        Some(ReleaseRoute::Russian) => SupportedAppLocale::Russian,
        Some(ReleaseRoute::English) | None => SupportedAppLocale::English,
    };
    Ok(locale.encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn release_locale_suffix(locale: &Ts<NookAppLocale>) -> Result<String, JsError> {
    let route = match locale.decode()? {
        SupportedAppLocale::English => ReleaseRoute::English,
        SupportedAppLocale::Russian => ReleaseRoute::Russian,
    };
    Ok(route.suffix().to_owned())
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn configured_vault_translation_catalog(locale: &Ts<NookAppLocale>) -> Result<String, JsError> {
    Ok(ConfiguredVaultApplication::catalog_application()
        .catalog(locale.decode()?)
        .to_owned())
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn configured_vault_translate_key(
    locale: &Ts<NookAppLocale>,
    key: &str,
) -> Result<String, JsError> {
    Ok(ConfiguredVaultApplication::catalog_application().translate_key(locale.decode()?, key))
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn configured_vault_translate_key_with_replacements(
    locale: &Ts<NookAppLocale>,
    key: &str,
    names: Vec<String>,
    values: Vec<String>,
) -> Result<String, JsError> {
    let replacements = names.into_iter().zip(values).collect::<Vec<_>>();
    Ok(
        ConfiguredVaultApplication::catalog_application().translate_key_with_replacements(
            locale.decode()?,
            key,
            &replacements,
        ),
    )
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn configured_vault_translate_from_catalog(
    catalog_json: &str,
    locale: &Ts<NookAppLocale>,
    key: &str,
) -> Result<String, JsError> {
    Ok(
        ConfiguredVaultApplication::catalog_application().translate_from_catalog_dynamic(
            TranslateFromCatalogRequest {
                catalog_json,
                locale: locale.decode()?.code(),
                key,
            },
        ),
    )
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn configured_vault_translate_with_replacements(
    catalog_json: &str,
    locale: &Ts<NookAppLocale>,
    key: &str,
    names: Vec<String>,
    values: Vec<String>,
) -> Result<String, JsError> {
    let replacements = names.into_iter().zip(values).collect::<Vec<_>>();
    Ok(
        ConfiguredVaultApplication::catalog_application().translate_with_replacements_dynamic(
            TranslateWithReplacementsRequest {
                catalog_json,
                locale: locale.decode()?.code(),
                key,
                replacements: &replacements,
            },
        ),
    )
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn configured_vault_resolve_error_message(
    catalog_json: &str,
    locale: &Ts<NookAppLocale>,
    message: &str,
) -> Result<String, JsError> {
    Ok(
        ConfiguredVaultApplication::catalog_application().resolve_error_message(
            ResolveErrorMessageRequest {
                catalog_json,
                locale: locale.decode()?.code(),
                message,
            },
        ),
    )
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn translate_extension_key(locale: &Ts<NookAppLocale>, key: &str) -> Result<String, JsError> {
    Ok(CatalogApplication::Extension.translate_key(locale.decode()?, key))
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn translate_extension_key_with_replacements(
    locale: &Ts<NookAppLocale>,
    key: &str,
    names: Vec<String>,
    values: Vec<String>,
) -> Result<String, JsError> {
    let replacements = names.into_iter().zip(values).collect::<Vec<_>>();
    Ok(
        CatalogApplication::Extension.translate_key_with_replacements(
            locale.decode()?,
            key,
            &replacements,
        ),
    )
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
#[must_use]
pub fn is_release_route(relative_path: &str) -> bool {
    ReleaseRoute::from_relative_path(relative_path).is_some()
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
#[must_use]
pub fn help_search_text(text: &str) -> String {
    let folded: String = js_sys::JsString::from(text)
        .normalize("NFKC")
        .to_lower_case()
        .into();
    folded.replace('ё', "е")
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn help_search_folds_equivalent_russian_and_fullwidth_text() {
        assert_eq!(help_search_text("Ё Е\u{0308} Ａ"), "е е a");
    }

    #[wasm_bindgen_test]
    fn static_release_aliases_select_the_displayed_locale() -> Result<(), JsError> {
        for path in ["/releases/ru", "/releases/ru.html"] {
            assert!(is_release_route(path));
            let locale = release_route_locale(path)?;
            assert_eq!(locale.decode()?, SupportedAppLocale::Russian);
            assert_eq!(release_locale_suffix(&locale)?, "ru");
        }
        assert!(is_release_route("/releases"));
        assert!(!is_release_route("/releases/rules"));
        assert_eq!(
            release_locale_suffix(&release_route_locale("/releases")?)?,
            ""
        );
        Ok(())
    }
}
