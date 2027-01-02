//! Each application resolves messages against its own bundled vocabulary.
use super::{
    AppLocale, BundledLookupRequest, LookupTranslationRequest, ParsedMessage, SupportedAppLocale,
    Template, TranslateFromCatalogRequest, TranslateWithReplacementsRequest, TranslationCatalog,
    TranslationLookup,
};
use crate::locale_option::LocaleOption;
use flate2::read::ZlibDecoder;
use serde_json::error::Category;
use std::{io::Read, sync::OnceLock};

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
            .get_or_init(|| TranslationCatalog::try_from(self.text()))
    }

    fn lookup(&'static self, key: &str) -> Result<ParsedMessage, InvalidCatalog> {
        self.parsed()
            .as_ref()
            .map(|catalog| catalog.search(key))
            .map_err(InvalidCatalog::Bundled)
    }
}

#[derive(Debug, thiserror::Error)]
enum InvalidCatalog {
    #[error("invalid translation catalog")]
    Bundled(#[source] &'static serde_json::Error),
    #[error("invalid translation catalog")]
    Syntax(#[source] serde_json::Error),
    #[error("invalid translation catalog")]
    Data,
    #[error("invalid translation catalog")]
    Input,
}

impl From<serde_json::Error> for InvalidCatalog {
    fn from(error: serde_json::Error) -> Self {
        // Syntax failures retain safe positions. Data errors may quote a
        // supplied translation, and I/O errors can carry an arbitrary cause.
        match error.classify() {
            Category::Syntax | Category::Eof => Self::Syntax(error),
            Category::Data => Self::Data,
            Category::Io => Self::Input,
        }
    }
}

// TranslationLookup is the existing public presentation contract. Materialize
// its text only when the caller requests a lookup without a fallback.
impl From<Result<ParsedMessage, InvalidCatalog>> for TranslationLookup {
    fn from(outcome: Result<ParsedMessage, InvalidCatalog>) -> Self {
        match outcome {
            Ok(ParsedMessage::Found(template)) => Self::Found(template.render(&[])),
            Ok(ParsedMessage::Missing) => Self::Missing,
            Err(_) => Self::InvalidCatalog,
        }
    }
}

/// A supplied document can only be queried with the key that passed the
/// selected application's ownership check.
enum LookupPlan<'a> {
    Bundled {
        catalog: &'static EmbeddedCatalog,
        key: &'a str,
    },
    Authorized(LookupTranslationRequest<'a, &'a str>),
    OutsideApplication,
}

impl LookupPlan<'_> {
    fn execute(self) -> Result<ParsedMessage, InvalidCatalog> {
        match self {
            Self::Bundled { catalog, key } => catalog.lookup(key),
            Self::OutsideApplication => Ok(ParsedMessage::Missing),
            Self::Authorized(request) => {
                let catalog = TranslationCatalog::try_from(request.catalog_json)?;
                Ok(catalog.search(request.key))
            }
        }
    }
}

struct MessageLocation<'a> {
    locale: AppLocale,
    key: &'a str,
}

enum Fallback<'a> {
    RetryEnglish {
        catalog: &'static EmbeddedCatalog,
        key: &'a str,
    },
    ShowKey(&'a str),
}

impl<'a> MessageLocation<'a> {
    fn fallback(self, application: CatalogApplication) -> Fallback<'a> {
        let Self { locale, key } = self;
        match locale {
            AppLocale::English => Fallback::ShowKey(key),
            AppLocale::Russian | AppLocale::Unsupported => Fallback::RetryEnglish {
                catalog: application.embedded(SupportedAppLocale::English),
                key,
            },
        }
    }
}

impl Fallback<'_> {
    fn resolve(self, outcome: Result<ParsedMessage, InvalidCatalog>) -> Template {
        if let Ok(ParsedMessage::Found(template)) = outcome {
            return template;
        }
        match self {
            Self::ShowKey(key) => Template(key.to_owned()),
            Self::RetryEnglish { catalog, key } => match catalog.lookup(key) {
                Ok(ParsedMessage::Found(template)) => template,
                Ok(ParsedMessage::Missing) | Err(_) => Template(key.to_owned()),
            },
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

static COMPLETE_EN: EmbeddedCatalog = EmbeddedCatalog::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/complete-en.json.zlib"
)));
static COMPLETE_RU: EmbeddedCatalog = EmbeddedCatalog::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/complete-ru.json.zlib"
)));
static SIMPLE_EN: EmbeddedCatalog = EmbeddedCatalog::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/simple-en.json.zlib"
)));
static SIMPLE_RU: EmbeddedCatalog = EmbeddedCatalog::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/simple-ru.json.zlib"
)));
#[cfg(not(nook_shared_vault_catalogs))]
static SENTINEL_EN: EmbeddedCatalog = EmbeddedCatalog::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/sentinel-en.json.zlib"
)));
#[cfg(not(nook_shared_vault_catalogs))]
static SENTINEL_RU: EmbeddedCatalog = EmbeddedCatalog::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/sentinel-ru.json.zlib"
)));
static EXTENSION_EN: EmbeddedCatalog = EmbeddedCatalog::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/extension-en.json.zlib"
)));
static EXTENSION_RU: EmbeddedCatalog = EmbeddedCatalog::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/extension-ru.json.zlib"
)));

impl CatalogApplication {
    fn embedded(self, locale: SupportedAppLocale) -> &'static EmbeddedCatalog {
        match (self, locale) {
            (Self::Full, SupportedAppLocale::English) => &COMPLETE_EN,
            (Self::Full, SupportedAppLocale::Russian) => &COMPLETE_RU,
            (Self::Simple, SupportedAppLocale::English) => &SIMPLE_EN,
            (Self::Simple, SupportedAppLocale::Russian) => &SIMPLE_RU,
            #[cfg(nook_shared_vault_catalogs)]
            (Self::Sentinel, language) => Self::Simple.embedded(language),
            #[cfg(not(nook_shared_vault_catalogs))]
            (Self::Sentinel, SupportedAppLocale::English) => &SENTINEL_EN,
            #[cfg(not(nook_shared_vault_catalogs))]
            (Self::Sentinel, SupportedAppLocale::Russian) => &SENTINEL_RU,
            (Self::Extension, SupportedAppLocale::English) => &EXTENSION_EN,
            (Self::Extension, SupportedAppLocale::Russian) => &EXTENSION_RU,
        }
    }

    #[must_use]
    pub fn catalog(self, locale: SupportedAppLocale) -> &'static str {
        self.embedded(locale).text()
    }

    /// What this application's bundled catalog holds at a runtime key.
    #[must_use]
    pub fn lookup(self, request: BundledLookupRequest<'_>) -> TranslationLookup {
        self.embedded(request.locale).lookup(request.key).into()
    }

    /// Looks up an authored or runtime key in this application's bundled catalog.
    #[must_use]
    pub fn translate_key(self, locale: SupportedAppLocale, key: &str) -> String {
        self.bundled(BundledLookupRequest { locale, key })
            .render(&[])
    }

    /// Format a message directly from the selected application's cached catalog.
    #[must_use]
    pub fn translate_key_with_replacements(
        self,
        locale: SupportedAppLocale,
        key: &str,
        replacements: &[(String, String)],
    ) -> String {
        self.bundled(BundledLookupRequest { locale, key })
            .render(replacements)
    }

    fn bundled(self, request: BundledLookupRequest<'_>) -> Template {
        let result = self.embedded(request.locale).lookup(request.key);
        MessageLocation {
            locale: request.locale.into(),
            key: request.key,
        }
        .fallback(self)
        .resolve(result)
    }

    fn plan<'a>(self, request: LookupTranslationRequest<'a, &'a str>) -> LookupPlan<'a> {
        for locale in SupportedAppLocale::ALL {
            let catalog = self.embedded(locale);
            if catalog
                .json
                .get()
                .is_some_and(|text| text == request.catalog_json)
            {
                return LookupPlan::Bundled {
                    catalog,
                    key: request.key,
                };
            }
        }
        match self {
            Self::Full => LookupPlan::Authorized(request),
            Self::Simple | Self::Sentinel | Self::Extension => self.scoped_plan(request),
        }
    }

    fn scoped_plan<'a>(self, request: LookupTranslationRequest<'a, &'a str>) -> LookupPlan<'a> {
        let english = self.embedded(SupportedAppLocale::English);
        if let Ok(ParsedMessage::Found(_)) = english.lookup(request.key) {
            return LookupPlan::Authorized(request);
        }
        match Self::Full
            .embedded(SupportedAppLocale::English)
            .lookup(request.key)
        {
            Ok(ParsedMessage::Missing) => LookupPlan::Authorized(request),
            Ok(ParsedMessage::Found(_)) | Err(_) => LookupPlan::OutsideApplication,
        }
    }

    pub(super) fn lookup_catalog(
        self,
        request: LookupTranslationRequest<'_, &str>,
    ) -> TranslationLookup {
        self.plan(request).execute().into()
    }

    fn custom(self, request: TranslateFromCatalogRequest<'_, &str>) -> Template {
        let TranslateFromCatalogRequest {
            catalog_json,
            locale,
            key,
        } = request;
        let result = self
            .plan(LookupTranslationRequest { catalog_json, key })
            .execute();
        MessageLocation {
            locale: AppLocale::parse_app_locale(locale),
            key,
        }
        .fallback(self)
        .resolve(result)
    }

    /// Custom catalogs may add keys while canonical keys retain their application ownership.
    #[must_use]
    pub fn translate_from_catalog_dynamic(
        self,
        request: TranslateFromCatalogRequest<'_, &str>,
    ) -> String {
        self.custom(request).render(&[])
    }

    #[must_use]
    pub fn translate_with_replacements_dynamic(
        self,
        request: TranslateWithReplacementsRequest<'_, &str>,
    ) -> String {
        self.custom(TranslateFromCatalogRequest {
            catalog_json: request.catalog_json,
            locale: request.locale,
            key: request.key,
        })
        .render(request.replacements)
    }
}

impl Template {
    fn render(self, replacements: &[(String, String)]) -> String {
        let Self(text) = self;
        let mut message = String::with_capacity(text.len());
        let mut remaining = text.as_str();
        while let Some((prefix, tail)) = remaining.split_once('{') {
            message.push_str(prefix);
            if let Some((value, rest)) = replacements.iter().find_map(|(name, value)| {
                let rest = tail.strip_prefix(name.as_str())?.strip_prefix('}')?;
                Some((value, rest))
            }) {
                message.push_str(value);
                remaining = rest;
            } else {
                message.push('{');
                remaining = tail;
            }
        }
        message.push_str(remaining);
        message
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
    pub fn preferred<S: AsRef<str>>(
        saved: Option<&str>,
        tags: impl IntoIterator<Item = S>,
    ) -> Self {
        let saved = saved.map_or(AppLocale::Unsupported, AppLocale::parse_app_locale);
        let selected = AppLocale::preferred(
            saved,
            tags.into_iter()
                .map(|tag| AppLocale::resolve_app_locale_from_tag(tag.as_ref())),
        );
        match selected {
            AppLocale::Russian => Self::Russian,
            AppLocale::English | AppLocale::Unsupported => Self::English,
        }
    }

    #[must_use]
    pub fn autonym(self) -> &'static str {
        LocaleOption::from(self).autonym
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{CommonKey, ExtensionKey, VaultMigrationKey};
    use serde_json::Error as JsonError;
    use serde_json::json;
    use std::error::Error;

    #[test]
    fn malformed_catalog_retains_safe_json_syntax_failures() -> anyhow::Result<()> {
        let plan = CatalogApplication::Full.plan(LookupTranslationRequest {
            catalog_json: "{",
            key: "custom",
        });
        let Err(error) = plan.execute() else {
            anyhow::bail!("truncated catalog was accepted");
        };
        assert!(
            error
                .source()
                .and_then(|cause| cause.downcast_ref::<JsonError>())
                .is_some_and(JsonError::is_eof)
        );
        let Err(rejected) = serde_json::from_str::<u64>(r#""private-marker""#) else {
            anyhow::bail!("text was accepted as a number");
        };
        let redacted = InvalidCatalog::from(rejected);
        assert!(matches!(redacted, InvalidCatalog::Data));
        assert!(!format!("{redacted:?}").contains("private-marker"));
        assert!(redacted.source().is_none());
        Ok(())
    }

    #[test]
    fn missing_custom_text_only_skips_fallback_for_exact_english() {
        let app = CatalogApplication::Full;
        let key = CommonKey::Back.as_str();
        let missing = |locale| {
            app.translate_from_catalog_dynamic(TranslateFromCatalogRequest {
                catalog_json: "{}",
                locale,
                key,
            })
        };
        let english = app.translate_key(SupportedAppLocale::English, key);
        assert_ne!(english, key);
        assert_eq!(missing("en"), key);
        for locale in ["ru", "ru-RU", "en-GB", "de"] {
            assert_eq!(missing(locale), english);
        }
    }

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
    fn bundled_release_formatting_matches_scoped_lookup_and_keeps_user_text_literal() {
        use crate::keys::ReleaseCatalogKey;
        let key = ReleaseCatalogKey::ObservedVersion.as_str();
        let replacements = [
            ("label".to_owned(), "archive {version}".to_owned()),
            ("version".to_owned(), "3.2.1".to_owned()),
        ];
        for scope in [CatalogApplication::Simple, CatalogApplication::Sentinel] {
            for locale in SupportedAppLocale::ALL {
                let rendered = scope.translate_key_with_replacements(locale, key, &replacements);
                assert_eq!(rendered, "archive {version} 3.2.1");
                assert_eq!(
                    rendered,
                    scope.translate_with_replacements_dynamic(TranslateWithReplacementsRequest {
                        catalog_json: scope.catalog(locale),
                        locale: locale.code(),
                        key,
                        replacements: &replacements,
                    })
                );
            }
        }
    }

    #[test]
    fn custom_templates_respect_application_boundaries() {
        let scope = CatalogApplication::Extension;
        let supplied = json!({
            "vault_migration": { "title": "wrong surface" },
            "runtime": { "greeting": "Hello {name}, {name}" }
        })
        .to_string();
        let key = VaultMigrationKey::Title;
        assert_eq!(
            scope.translate_from_catalog_dynamic(TranslateFromCatalogRequest {
                catalog_json: &supplied,
                locale: "en",
                key: key.as_str(),
            }),
            key.as_str()
        );
        assert_eq!(
            scope.translate_with_replacements_dynamic(TranslateWithReplacementsRequest {
                catalog_json: &supplied,
                key: "runtime.greeting",
                locale: "en",
                replacements: &[("name".to_owned(), "Nook".to_owned())],
            }),
            "Hello Nook, Nook"
        );
    }

    #[test]
    fn repeated_values_are_literal_and_the_first_matching_replacement_wins() {
        let replacements = [
            ("name".to_owned(), "A{other}".to_owned()),
            ("other".to_owned(), "B".to_owned()),
            ("name".to_owned(), "duplicate".to_owned()),
        ];
        let template = "{name}/{name}/{other}/{unknown}";
        let supplied = json!({"common":{"back":template},"template":template}).to_string();
        let request = TranslateWithReplacementsRequest {
            catalog_json: &supplied,
            locale: "en",
            key: CommonKey::Back,
            replacements: &replacements,
        };
        assert_eq!(
            TranslationCatalog::translate_with_replacements(request),
            "A{other}/A{other}/B/{unknown}"
        );
        assert_eq!(
            TranslationCatalog::translate_with_replacements_dynamic(
                TranslateWithReplacementsRequest {
                    key: "template",
                    catalog_json: request.catalog_json,
                    locale: request.locale,
                    replacements: request.replacements,
                }
            ),
            "A{other}/A{other}/B/{unknown}"
        );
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
        assert_eq!(
            SupportedAppLocale::preferred(None, Vec::<String>::new()),
            English
        );
        assert_eq!(SupportedAppLocale::preferred(Some("fr"), ["de"]), English);
    }
}
