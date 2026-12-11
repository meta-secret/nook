#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

mod application;
mod presentation;
pub use application::*;
pub use presentation::*;

use crate::NookError;
#[cfg(all(test, target_arch = "wasm32"))]
use crate::TypedInput;
use crate::TypedOutput;
use crate::types::NookAppLocale;
use crate::{
    NookAuthenticationOutcomeObservation, NookAuthenticationOutcomeVerdict,
    NookAuthenticationPageObservations, NookAuthenticationWorkflowMatch,
    NookBrowserExtensionInstallation, NookBrowserExtensionMembership, NookIdentityHealth,
};
use nook_core::AuthenticationWorkflowMatch;
use nook_core::{IdentityHealth, IdentityHealthAssessment};
use nook_i18n::{AppLocale, SupportedAppLocale};
use nook_i18n::{
    LookupTranslationRequest, MergeTranslationCatalogsRequest, ResolveTranslationCatalogRequest,
    TranslateFromCatalogRequest, TranslateRequest, TranslateWithReplacementsRequest,
    TranslationCatalog,
};
use nook_i18n::{TranslationCatalogSource, TranslationLookup};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookAppLocaleParse {
    Unsupported,
    English,
    Russian,
}

impl From<nook_i18n::AppLocale> for NookAppLocaleParse {
    fn from(locale: nook_i18n::AppLocale) -> Self {
        match locale {
            AppLocale::English => Self::English,
            AppLocale::Russian => Self::Russian,
            AppLocale::Unsupported => Self::Unsupported,
        }
    }
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn translate_key(locale: &str, key: &str) -> String {
    TranslationCatalog::translate_dynamic(TranslateRequest {
        locale,
        key,
    })
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn device_protection_status_name(status: nook_core::DeviceProtectionStatus) -> String {
    status.as_str().to_owned()
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        raw_numeric_public_api,
        reason = "FFI boundary: projects the `assess_identity_health` counts through JavaScript Number scalars"
    )
)]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn assess_identity_health(
    copy_provider_count: u32,
    device_join_provider_count: u32,
    device_count: u32,
    stored_item_count: u32,
    extension_installation: NookBrowserExtensionInstallation,
    extension_membership: NookBrowserExtensionMembership,
) -> NookIdentityHealth {
    NookIdentityHealth::from_core(IdentityHealth::assess(IdentityHealthAssessment {
        copy_provider_count: (copy_provider_count as usize).into(),
        device_join_provider_count: (device_join_provider_count as usize).into(),
        device_count: (device_count as usize).into(),
        stored_item_count: (stored_item_count as usize).into(),
        extension_installation: extension_installation.to_core(),
        extension_membership: extension_membership.to_core(),
    }))
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn authentication_workflow_snapshot(
    observations: &NookAuthenticationPageObservations,
) -> NookAuthenticationWorkflowMatch {
    NookAuthenticationWorkflowMatch::from_core(
        AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(
            observations.as_core(),
        ),
    )
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        raw_numeric_public_api,
        reason = "FFI boundary: projects the `classify_authentication_outcome` timestamp or duration through a JavaScript Number scalar"
    )
)]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn classify_authentication_outcome(
    observation: &NookAuthenticationOutcomeObservation,
    timeout_ms: u32,
) -> NookAuthenticationOutcomeVerdict {
    NookAuthenticationOutcomeVerdict::from_core(
        (observation.to_core()).classify_authentication_outcome(timeout_ms.into()),
    )
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn classify_authentication_outcome_with_default_timeout(
    observation: &NookAuthenticationOutcomeObservation,
) -> NookAuthenticationOutcomeVerdict {
    NookAuthenticationOutcomeVerdict::from_core(
        (observation.to_core())
            .classify_authentication_outcome(nook_core::DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
    )
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn parse_app_locale(value: &str) -> NookAppLocaleParse {
    AppLocale::parse_app_locale(value).into()
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn resolve_app_locale_from_tag(tag: &str) -> NookAppLocaleParse {
    AppLocale::resolve_app_locale_from_tag(tag).into()
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn resolve_app_locale_from_tags(
    tags: Vec<String>,
) -> Result<tsify::Ts<NookAppLocale>, crate::NookRejection> {
    let result = { SupportedAppLocale::resolve(tags.iter().map(String::as_str)) };
    Ok(result.encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn supported_app_locale_code(
    locale: NookAppLocaleParse,
) -> Result<tsify::Ts<NookAppLocale>, crate::NookRejection> {
    let result = match locale {
        NookAppLocaleParse::English => Ok(SupportedAppLocale::English),
        NookAppLocaleParse::Russian => Ok(SupportedAppLocale::Russian),
        NookAppLocaleParse::Unsupported => Err(NookError::invariant(
            "unsupported locale does not have an application locale code",
        )),
    }?;
    Ok(result.encode()?)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn get_translation_catalog(locale: &str) -> String {
    AppLocale::get_translation_catalog(locale).to_owned()
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn lookup_translation(catalog_json: &str, key: &str) -> Result<String, crate::NookRejection> {
    match TranslationCatalog::lookup_translation_dynamic(LookupTranslationRequest {
        catalog_json,
        key,
    }) {
        TranslationLookup::Found(value) => Ok(value),
        TranslationLookup::Missing | TranslationLookup::InvalidCatalog => {
            Err(NookError::invariant(&format!("missing translation key: {key}")).into())
        }
    }
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn translate_from_catalog(catalog_json: &str, locale: &str, key: &str) -> String {
    TranslationCatalog::translate_from_catalog_dynamic(TranslateFromCatalogRequest {
        catalog_json,
        locale,
        key,
    })
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn translate_with_replacements(
    catalog_json: &str,
    locale: &str,
    key: &str,
    replacement_names: Vec<String>,
    replacement_values: Vec<String>,
) -> String {
    let replacements = replacement_names
        .into_iter()
        .zip(replacement_values)
        .collect::<Vec<_>>();
    TranslationCatalog::translate_with_replacements_dynamic(TranslateWithReplacementsRequest {
        catalog_json,
        locale,
        key,
        replacements: &replacements,
    })
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn merge_translation_catalogs(
    base_json: &str,
    overlay_json: &str,
) -> Result<String, crate::NookRejection> {
    TranslationCatalog::merge_translation_catalogs(MergeTranslationCatalogsRequest {
        base_json,
        overlay_json,
    })
    .map_err(Into::into)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn resolve_translation_catalog(locale: &str, wasm_catalog_json: &str) -> Result<String, crate::NookRejection> {
    TranslationCatalog::resolve_translation_catalog(ResolveTranslationCatalogRequest {
        locale,
        wasm_catalog_json: TranslationCatalogSource::Supplied(wasm_catalog_json),
    })
    .map_err(Into::into)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn default_translation_catalog(locale: &str) -> String {
    AppLocale::get_translation_catalog(locale).to_owned()
}

#[cfg(test)]
#[allow(unused_imports)]
mod tests {
    use super::*;
    use crate::NookError;
    use nook_i18n::keys;
    use tsify::Tsify;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    fn localization_adapters_project_locales_and_catalog_operations()
    -> Result<(), crate::NookRejection> {
        assert_eq!(parse_app_locale("en"), NookAppLocaleParse::English);
        assert_eq!(parse_app_locale("ru"), NookAppLocaleParse::Russian);
        assert_eq!(parse_app_locale("xx"), NookAppLocaleParse::Unsupported);
        assert_eq!(
            resolve_app_locale_from_tag("en-US"),
            NookAppLocaleParse::English
        );
        assert_eq!(
            resolve_app_locale_from_tag("ru-RU"),
            NookAppLocaleParse::Russian
        );
        assert_eq!(
            resolve_app_locale_from_tags(vec!["xx".into(), "ru".into()])
                .and_then(|value| Ok(value.decode()?))?
                .code(),
            "ru"
        );
        assert_eq!(
            supported_app_locale_code(NookAppLocaleParse::English)
                .and_then(|value| Ok(value.decode()?))?
                .code(),
            "en"
        );
        assert_eq!(
            supported_app_locale_code(NookAppLocaleParse::Russian)
                .and_then(|value| Ok(value.decode()?))?
                .code(),
            "ru"
        );
        assert!(
            supported_app_locale_code(NookAppLocaleParse::Unsupported)
                .and_then(|value| Ok(value.decode()?))
                .is_err()
        );

        let catalog = get_translation_catalog("en");
        assert!(!catalog.is_empty());
        assert!(lookup_translation(&catalog, "missing.translation.key").is_err());
        assert!(!translate_key("en", "missing.translation.key").is_empty());
        assert!(!translate_from_catalog(&catalog, "en", "missing.translation.key").is_empty());
        assert!(
            !translate_with_replacements(
                &catalog,
                "en",
                "missing.translation.key",
                vec!["name".into()],
                vec!["Alice".into()],
            )
            .is_empty()
        );
        assert!(merge_translation_catalogs("{}", "{}").is_ok());
        assert!(resolve_translation_catalog("en", &catalog).is_ok());
        assert!(resolve_translation_catalog("en", "{").is_err());
        assert!(!default_translation_catalog("en").is_empty());
        Ok(())
    }
}
