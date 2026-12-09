//! Locale catalogs, typed translation keys, and portable message lookup.
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_raw_numeric_api_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(raw_numeric_public_api))]

#[cfg(test)]
#[path = "../catalogs.rs"]
mod catalogs;
mod i18n;
mod key;
pub mod keys;
mod language_preference;
pub mod release_routes;

pub use i18n::CatalogApplication;
pub use i18n::SupportedAppLocale;
pub use key::TranslationKey;
pub use language_preference::AppLocale;

pub use i18n::{
    LookupTranslationRequest, MergeTranslationCatalogsRequest, ResolveErrorMessageRequest,
    ResolveTranslationCatalogRequest, TranslateFromCatalogRequest, TranslateRequest,
    TranslateWithReplacementsRequest, TranslationCatalog, TranslationCatalogSource,
    TranslationLookup,
};

mod presentation;
pub use presentation::VaultCountMessage;
