#[cfg(test)]
use std::fmt::Display;

/// A built-in translation key with a stable, locale-independent catalog path.
///
/// ```
/// use nook_i18n::{keys::LoginKey, TranslateRequest, TranslationCatalog};
/// let request = TranslateRequest { locale: "en", key: LoginKey::NewVaultTitle };
/// assert!(!TranslationCatalog::translate(request).is_empty());
/// ```
///
/// Runtime strings use the explicit dynamic lookup methods.
/// ```compile_fail
/// use nook_i18n::{TranslateRequest, TranslationCatalog};
/// let request = TranslateRequest { locale: "en", key: "an.unknown.path" };
/// let _message = TranslationCatalog::translate(request);
/// ```
pub trait TranslationKey: Copy {
    fn as_str(self) -> &'static str;

    #[cfg(test)]
    fn catalog_paths() -> Vec<&'static str>
    where
        Self: strum::VariantArray + Display,
    {
        Self::VARIANTS
            .iter()
            .map(|&key| {
                let path = key.as_str();
                assert_eq!(key.to_string(), path);
                path
            })
            .collect()
    }
}
