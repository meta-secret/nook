//! Each application resolves messages against its own bundled vocabulary.
use super::{
    AppLocale, MergeTranslationCatalogsRequest, ResolveErrorMessageRequest,
    ResolveTranslationCatalogRequest, SupportedAppLocale, TranslateFromCatalogRequest,
    TranslateWithReplacementsRequest, TranslationCatalog, TranslationCatalogSource,
    TranslationLookup, TranslationNode, TranslationPrefix, TranslationPrefixMatch,
};
use flate2::read::ZlibDecoder;
use serde::de::Error as DecodeError;
use std::{collections::BTreeMap, io::Read, sync::OnceLock};

struct EmbeddedCatalog {
    compressed: &'static [u8],
    json: OnceLock<String>,
    parsed: OnceLock<serde_json::Result<TranslationCatalog>>,
}

impl EmbeddedCatalog {
    const fn new(compressed: &'static [u8]) -> Self {
        Self {
            compressed,
            json: OnceLock::new(),
            parsed: OnceLock::new(),
        }
    }

    fn text(&self) -> &str {
        self.json.get_or_init(|| {
            // These bytes come exclusively from the crate's build script.
            let mut text = String::new();
            if let Err(error) = ZlibDecoder::new(self.compressed).read_to_string(&mut text) {
                panic!("invalid embedded translation catalog: {error}");
            }
            text
        })
    }

    fn parsed(&self) -> &serde_json::Result<TranslationCatalog> {
        self.parsed
            .get_or_init(|| TranslationCatalog::parse(self.text()))
    }

    fn lookup(&self, key: &str) -> TranslationLookup {
        match self.parsed() {
            Ok(catalog) => catalog.lookup_dynamic(key),
            Err(_) => TranslationLookup::InvalidCatalog,
        }
    }
}

/// Catalog compositions built from the same owned locale sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogApplication {
    Full,
    Simple,
    Sentinel,
    Extension,
}

impl CatalogApplication {
    fn embedded(self, locale: SupportedAppLocale) -> &'static EmbeddedCatalog {
        macro_rules! bundled {
            ($file:literal) => {{
                static CATALOG: EmbeddedCatalog = EmbeddedCatalog::new(include_bytes!(concat!(
                    env!("OUT_DIR"),
                    "/",
                    $file,
                    ".json.zlib"
                )));
                &CATALOG
            }};
        }
        match (self, locale) {
            (Self::Full, SupportedAppLocale::English) => bundled!("complete-en"),
            (Self::Full, SupportedAppLocale::Russian) => bundled!("complete-ru"),
            (Self::Simple, SupportedAppLocale::English) => bundled!("simple-en"),
            (Self::Simple, SupportedAppLocale::Russian) => bundled!("simple-ru"),
            #[cfg(nook_shared_vault_catalogs)]
            (Self::Sentinel, language) => Self::Simple.embedded(language),
            #[cfg(not(nook_shared_vault_catalogs))]
            (Self::Sentinel, SupportedAppLocale::English) => bundled!("sentinel-en"),
            #[cfg(not(nook_shared_vault_catalogs))]
            (Self::Sentinel, SupportedAppLocale::Russian) => bundled!("sentinel-ru"),
            (Self::Extension, SupportedAppLocale::English) => bundled!("extension-en"),
            (Self::Extension, SupportedAppLocale::Russian) => bundled!("extension-ru"),
        }
    }

    #[must_use]
    pub fn catalog(self, locale: SupportedAppLocale) -> &'static str {
        self.embedded(locale).text()
    }

    /// Looks up an authored or runtime key in this application's bundled catalog.
    #[must_use]
    pub fn translate_key(self, locale: SupportedAppLocale, key: &str) -> String {
        match self.embedded(locale).lookup(key) {
            TranslationLookup::Found(text) => text,
            TranslationLookup::Missing | TranslationLookup::InvalidCatalog => {
                self.english_fallback(locale.code(), key)
            }
        }
    }

    fn english_fallback(self, locale: &str, key: &str) -> String {
        if locale != "en"
            && let TranslationLookup::Found(text) =
                self.embedded(SupportedAppLocale::English).lookup(key)
        {
            return text;
        }
        key.to_owned()
    }

    fn permits_custom_lookup(self, key: &str) -> bool {
        self == Self::Full
            || matches!(
                self.embedded(SupportedAppLocale::English).lookup(key),
                TranslationLookup::Found(_)
            )
            || matches!(
                Self::Full.embedded(SupportedAppLocale::English).lookup(key),
                TranslationLookup::Missing
            )
    }

    pub(super) fn lookup_catalog(self, catalog_json: &str, key: &str) -> TranslationLookup {
        for locale in SupportedAppLocale::ALL {
            let embedded = self.embedded(locale);
            if embedded.json.get().is_some_and(|text| text == catalog_json) {
                return embedded.lookup(key);
            }
        }
        if !self.permits_custom_lookup(key) {
            return TranslationLookup::Missing;
        }
        match TranslationCatalog::parse(catalog_json) {
            Ok(custom) => custom.lookup_dynamic(key),
            Err(_) => TranslationLookup::InvalidCatalog,
        }
    }

    /// Custom catalogs may add keys while canonical keys retain their application ownership.
    #[must_use]
    pub fn translate_from_catalog_dynamic(
        self,
        request: TranslateFromCatalogRequest<'_, &str>,
    ) -> String {
        let TranslateFromCatalogRequest {
            catalog_json,
            locale,
            key,
        } = request;
        if let TranslationLookup::Found(text) = self.lookup_catalog(catalog_json, key) {
            return text;
        }
        self.english_fallback(locale, key)
    }

    #[must_use]
    pub fn translate_with_replacements_dynamic(
        self,
        request: TranslateWithReplacementsRequest<'_, &str>,
    ) -> String {
        let text = self.translate_from_catalog_dynamic(TranslateFromCatalogRequest {
            catalog_json: request.catalog_json,
            locale: request.locale,
            key: request.key,
        });
        request
            .replacements
            .iter()
            .fold(text, |message, (name, value)| {
                message.replace(&format!("{{{name}}}"), value)
            })
    }

    #[must_use]
    pub fn resolve_error_message(self, request: ResolveErrorMessageRequest<'_>) -> String {
        let stripped = ["GitHub error:", "Drive error:", "Database error:"]
            .into_iter()
            .fold(request.message, |current, prefix| {
                match TranslationCatalog::strip_prefix_ignore_ascii_case(TranslationPrefix {
                    value: current,
                    prefix,
                }) {
                    TranslationPrefixMatch::Unmatched => current,
                    TranslationPrefixMatch::Remainder(tail) => tail.trim_start(),
                }
            })
            .trim();
        let key = if stripped.starts_with("errors.") {
            stripped
        } else if request.message.starts_with("errors.") {
            request.message
        } else {
            return request.message.to_owned();
        };
        self.translate_from_catalog_dynamic(TranslateFromCatalogRequest {
            catalog_json: request.catalog_json,
            locale: request.locale,
            key,
        })
    }

    /// Bundled text wins, older and custom leaves survive, and foreign canonical leaves are discarded.
    ///
    /// # Errors
    /// Returns an error for malformed supplied catalog JSON.
    pub fn resolve_translation_catalog(
        self,
        request: ResolveTranslationCatalogRequest<'_>,
    ) -> serde_json::Result<String> {
        let locale = SupportedAppLocale::catalog_locale(request.locale);
        let bundled = self.catalog(locale);
        let TranslationCatalogSource::Supplied(supplied) = request.wasm_catalog_json else {
            return Ok(bundled.to_owned());
        };
        if supplied == bundled {
            return Ok(bundled.to_owned());
        }
        if self == Self::Full {
            return TranslationCatalog::merge_translation_catalogs(
                MergeTranslationCatalogsRequest {
                    base_json: supplied,
                    overlay_json: bundled,
                },
            );
        }
        let custom = TranslationCatalog::parse(supplied)?;
        let complete = Self::Full
            .embedded(locale)
            .parsed()
            .as_ref()
            .map_err(<serde_json::Error as DecodeError>::custom)?;
        let owned = TranslationCatalog::parse(bundled)?.document;
        let document = match custom.document.custom_descendants(&complete.document) {
            Some(additions) => additions.overlay(owned),
            None => owned,
        };
        serde_json::to_string(&TranslationCatalog { document })
    }
}

impl TranslationNode {
    fn custom_descendants(self, complete: &Self) -> Option<Self> {
        let (Self::Group(custom), Self::Group(known)) = (self, complete) else {
            return None;
        };
        let additions: BTreeMap<_, _> = custom
            .into_iter()
            .filter_map(|(name, value)| {
                let value = match known.get(&name) {
                    Some(field) => value.custom_descendants(field)?,
                    None => value,
                };
                Some((name, value))
            })
            .collect();
        (!additions.is_empty()).then_some(Self::Group(additions))
    }
}

impl SupportedAppLocale {
    pub const ALL: [Self; 2] = [Self::English, Self::Russian];

    pub(super) fn catalog_locale(locale: &str) -> Self {
        match locale {
            "ru" | "ru-RU" => Self::Russian,
            _ => Self::English,
        }
    }

    /// A saved application code takes precedence over ordered host language tags.
    pub fn preferred<'a>(saved: Option<&str>, tags: impl IntoIterator<Item = &'a str>) -> Self {
        let saved = saved.map_or(AppLocale::Unsupported, AppLocale::parse_app_locale);
        let selected = AppLocale::preferred(
            saved,
            tags.into_iter().map(AppLocale::resolve_app_locale_from_tag),
        );
        match selected {
            AppLocale::Russian => Self::Russian,
            AppLocale::English | AppLocale::Unsupported => Self::English,
        }
    }

    #[must_use]
    pub const fn autonym(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Russian => "Русский",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{CommonKey, ExtensionKey, VaultMigrationKey};
    use serde_json::json;

    #[cfg(nook_shared_vault_catalogs)]
    #[test]
    fn identical_vault_compositions_share_the_decoded_buffer() {
        use std::ptr;
        for locale in SupportedAppLocale::ALL {
            assert!(ptr::eq(
                CatalogApplication::Simple.catalog(locale),
                CatalogApplication::Sentinel.catalog(locale),
            ));
        }
    }

    #[test]
    fn scoped_catalogs_and_their_fallbacks_only_offer_owned_messages() {
        let shared = CommonKey::Back.as_str();
        let vault = VaultMigrationKey::Title.as_str();
        let extension = ExtensionKey::WidgetOpenVault.as_str();
        for (app, owned, other) in [
            (CatalogApplication::Simple, vault, extension),
            (CatalogApplication::Sentinel, vault, extension),
            (CatalogApplication::Extension, extension, vault),
        ] {
            for locale in SupportedAppLocale::ALL {
                assert_ne!(app.translate_key(locale, owned), owned);
                assert_ne!(app.translate_key(locale, shared), shared);
                assert_eq!(app.translate_key(locale, other), other);
            }
            let lookup = |key| {
                app.translate_from_catalog_dynamic(TranslateFromCatalogRequest {
                    catalog_json: "{}",
                    locale: "ru",
                    key,
                })
            };
            assert_eq!(
                lookup(shared),
                app.translate_key(SupportedAppLocale::English, shared)
            );
            assert_eq!(lookup(other), other);
            assert_ne!(
                CatalogApplication::Full.translate_key(SupportedAppLocale::English, other),
                other
            );
        }
    }

    #[test]
    fn older_full_catalogs_keep_custom_leaves_and_cannot_reintroduce_foreign_text()
    -> serde_json::Result<()> {
        let scope = CatalogApplication::Extension;
        let supplied = json!({
            "common": { "back": "stale", "extra": "older data" },
            "vault_migration": { "title": "wrong surface", "custom": "plugin data" },
            "runtime": { "greeting": "Hello {name}, {name}" }
        })
        .to_string();
        let resolved = scope.resolve_translation_catalog(ResolveTranslationCatalogRequest {
            locale: "ru",
            wasm_catalog_json: TranslationCatalogSource::Supplied(&supplied),
        })?;
        let parsed = TranslationCatalog::parse(&resolved)?;
        let key = VaultMigrationKey::Title;
        assert_eq!(parsed.lookup(key), TranslationLookup::Missing);
        assert_eq!(
            scope.translate_from_catalog_dynamic(TranslateFromCatalogRequest {
                catalog_json: &supplied,
                locale: "en",
                key: key.as_str(),
            }),
            key.as_str()
        );
        assert_eq!(
            parsed.lookup(CommonKey::Back),
            TranslationLookup::Found(
                scope.translate_key(SupportedAppLocale::Russian, CommonKey::Back.as_str())
            )
        );
        assert_eq!(
            parsed.lookup_dynamic("common.extra"),
            TranslationLookup::Found("older data".to_owned())
        );
        assert_eq!(
            parsed.lookup_dynamic("vault_migration.custom"),
            TranslationLookup::Found("plugin data".to_owned())
        );
        assert_eq!(
            scope.translate_with_replacements_dynamic(TranslateWithReplacementsRequest {
                catalog_json: &resolved,
                key: "runtime.greeting",
                locale: "en",
                replacements: &[("name".to_owned(), "Nook".to_owned())],
            }),
            "Hello Nook, Nook"
        );
        assert!(
            scope
                .resolve_translation_catalog(ResolveTranslationCatalogRequest {
                    locale: "en",
                    wasm_catalog_json: TranslationCatalogSource::Supplied("{"),
                })
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn selected_locale_prefers_a_supported_stored_code_and_then_ordered_browser_tags() {
        use SupportedAppLocale::{English, Russian};
        assert_eq!(
            SupportedAppLocale::preferred(Some("ru"), ["en-US"]),
            Russian
        );
        assert_eq!(
            SupportedAppLocale::preferred(Some("en-US"), ["de", " RU_by ", "en"]),
            Russian
        );
        assert_eq!(SupportedAppLocale::preferred(None, ["en", "ru"]), English);
        assert_eq!(SupportedAppLocale::preferred(None, []), English);
        assert_eq!(SupportedAppLocale::preferred(Some("fr"), ["de"]), English);
    }
}
