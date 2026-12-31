#[path = "application.rs"]
mod application;
pub use application::CatalogApplication;

use crate::locale_option::LocaleOption;
use crate::{AppLocale, TranslationKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Locale that can be selected and persisted by the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, tsify::Tsify)]
pub enum SupportedAppLocale {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "ru")]
    Russian,
}
impl From<SupportedAppLocale> for LocaleOption {
    fn from(locale: SupportedAppLocale) -> Self {
        match locale {
            SupportedAppLocale::English => Self::ENGLISH,
            SupportedAppLocale::Russian => Self::RUSSIAN,
        }
    }
}

impl SupportedAppLocale {
    #[must_use]
    pub fn code(self) -> &'static str {
        LocaleOption::from(self).code
    }

    pub fn resolve<'a>(tags: impl IntoIterator<Item = &'a str>) -> Self {
        Self::preferred(None, tags)
    }
}
impl From<SupportedAppLocale> for AppLocale {
    fn from(locale: SupportedAppLocale) -> Self {
        match locale {
            SupportedAppLocale::English => Self::English,
            SupportedAppLocale::Russian => Self::Russian,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum AppLocaleError {
    #[error("unsupported locale does not have an application locale code")]
    Unsupported,
}

impl TryFrom<AppLocale> for SupportedAppLocale {
    type Error = AppLocaleError;
    fn try_from(locale: AppLocale) -> Result<Self, Self::Error> {
        match locale {
            AppLocale::English => Ok(Self::English),
            AppLocale::Russian => Ok(Self::Russian),
            AppLocale::Unsupported => Err(AppLocaleError::Unsupported),
        }
    }
}

/// Parsed translation data; raw JSON is decoded once at the catalog boundary.
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct TranslationCatalog {
    document: TranslationNode,
}

/// Catalog JSON uses native strings, arrays and objects without a discriminator.
/// Custom catalogs use this same shape.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum TranslationNode {
    Text(Template),
    Number(serde_json::Number),
    Boolean(bool),
    Array(Vec<TranslationNode>),
    Null,
    Group(BTreeMap<String, TranslationNode>),
}
/// A runtime key in one bundled locale, without an English fallback.
#[derive(Clone, Copy)]
pub struct BundledLookupRequest<'a> {
    pub locale: SupportedAppLocale,
    pub key: &'a str,
}

/// Named values required by `TranslationCatalog::lookup_translation`.
#[derive(Clone, Copy)]
pub struct LookupTranslationRequest<'a, K> {
    pub catalog_json: &'a str,
    pub key: K,
}

/// Named values required by `TranslationCatalog::translate_from_catalog`.
#[derive(Clone, Copy)]
pub struct TranslateFromCatalogRequest<'a, K> {
    pub catalog_json: &'a str,
    pub locale: &'a str,
    pub key: K,
}

/// Named values required by `TranslationCatalog::translate_with_replacements`.
#[derive(Clone, Copy)]
pub struct TranslateWithReplacementsRequest<'a, K> {
    pub catalog_json: &'a str,
    pub locale: &'a str,
    pub key: K,
    pub replacements: &'a [(String, String)],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslationLookup {
    Found(String),
    Missing,
    InvalidCatalog,
}

/// Named values required by `TranslationCatalog::translate`.
#[derive(Clone, Copy)]
pub struct TranslateRequest<'a, K> {
    pub locale: &'a str,
    pub key: K,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
struct Template(String);

/// Parsing can fail at ingress. Searching a parsed catalog cannot fail again.
enum ParsedMessage {
    Found(Template),
    Missing,
}

impl TryFrom<&str> for TranslationCatalog {
    type Error = serde_json::Error;

    fn try_from(catalog_json: &str) -> Result<Self, Self::Error> {
        serde_json::from_str(catalog_json)
    }
}

impl TranslationCatalog {
    fn search(&self, key: &str) -> ParsedMessage {
        let mut current = &self.document;
        for part in key.split('.') {
            let TranslationNode::Group(group) = current else {
                return ParsedMessage::Missing;
            };
            let Some(next) = group.get(part) else {
                return ParsedMessage::Missing;
            };
            current = next;
        }
        match current {
            TranslationNode::Text(text) => ParsedMessage::Found(text.clone()),
            TranslationNode::Group(_)
            | TranslationNode::Number(_)
            | TranslationNode::Boolean(_)
            | TranslationNode::Array(_)
            | TranslationNode::Null => ParsedMessage::Missing,
        }
    }
}

/// Returns the entire JSON catalog for the requested locale.
impl AppLocale {
    #[must_use]
    pub fn get_translation_catalog(locale: &str) -> &'static str {
        CatalogApplication::Full.catalog(SupportedAppLocale::catalog_locale(locale))
    }
}

/// Looks up a string key in a JSON translation catalog.
impl TranslationCatalog {
    #[must_use]
    pub fn lookup_translation<K: TranslationKey>(
        request: LookupTranslationRequest<'_, K>,
    ) -> TranslationLookup {
        Self::lookup_translation_dynamic(LookupTranslationRequest {
            catalog_json: request.catalog_json,
            key: request.key.as_str(),
        })
    }

    /// Accepts translation paths supplied at runtime.
    #[must_use]
    pub fn lookup_translation_dynamic(
        request: LookupTranslationRequest<'_, &str>,
    ) -> TranslationLookup {
        CatalogApplication::Full.lookup_catalog(request)
    }
}

/// Translates a key from a catalog, with fallback to English if not found.
impl TranslationCatalog {
    #[must_use]
    pub fn translate_from_catalog<K: TranslationKey>(
        request: TranslateFromCatalogRequest<'_, K>,
    ) -> String {
        Self::translate_from_catalog_dynamic(TranslateFromCatalogRequest {
            catalog_json: request.catalog_json,
            locale: request.locale,
            key: request.key.as_str(),
        })
    }

    /// Accepts translation paths supplied at runtime.
    #[must_use]
    pub fn translate_from_catalog_dynamic(
        request: TranslateFromCatalogRequest<'_, &str>,
    ) -> String {
        CatalogApplication::Full.translate_from_catalog_dynamic(request)
    }
}

/// Translates a key and fills every occurrence of each named placeholder in
/// the resulting message.
impl TranslationCatalog {
    #[must_use]
    pub fn translate_with_replacements<K: TranslationKey>(
        request: TranslateWithReplacementsRequest<'_, K>,
    ) -> String {
        Self::translate_with_replacements_dynamic(TranslateWithReplacementsRequest {
            catalog_json: request.catalog_json,
            locale: request.locale,
            replacements: request.replacements,
            key: request.key.as_str(),
        })
    }

    /// Accepts translation paths supplied at runtime.
    #[must_use]
    pub fn translate_with_replacements_dynamic(
        request: TranslateWithReplacementsRequest<'_, &str>,
    ) -> String {
        CatalogApplication::Full.translate_with_replacements_dynamic(request)
    }
}

/// Translates a key for the given locale, with fallback to English if not found.
impl TranslationCatalog {
    #[must_use]
    pub fn translate<K: TranslationKey>(request: TranslateRequest<'_, K>) -> String {
        Self::translate_dynamic(TranslateRequest {
            locale: request.locale,
            key: request.key.as_str(),
        })
    }

    /// Accepts translation paths supplied at runtime.
    #[must_use]
    pub fn translate_dynamic(request: TranslateRequest<'_, &str>) -> String {
        let TranslateRequest { locale, key } = request;
        CatalogApplication::Full.translate_key(SupportedAppLocale::catalog_locale(locale), key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::*;

    #[test]
    fn category_variants_cover_each_bundled_leaf_once() -> serde_json::Result<()> {
        fn collect_paths(node: &TranslationNode, prefix: &str, paths: &mut Vec<String>) {
            match node {
                TranslationNode::Text(_) => paths.push(prefix.to_owned()),
                TranslationNode::Group(children) => {
                    for (segment, child) in children {
                        let path = if prefix.is_empty() {
                            segment.clone()
                        } else {
                            format!("{prefix}.{segment}")
                        };
                        collect_paths(child, &path, paths);
                    }
                }
                _ => panic!("bundled translation must be a string: {prefix}"),
            }
        }

        let mut variants: Vec<_> = CATEGORY_PATHS.iter().flat_map(|paths| paths()).collect();
        variants.sort_unstable();
        for (locale, unlock) in [("en", "Unlock your vault"), ("ru", "Разблокировать сейф")]
        {
            let bundle = AppLocale::get_translation_catalog(locale);
            assert!(bundle.contains(unlock));
            let catalog = TranslationCatalog::try_from(bundle)?;
            let mut leaves = Vec::new();
            collect_paths(&catalog.document, "", &mut leaves);
            leaves.sort_unstable();
            assert_eq!(variants, leaves);
        }
        Ok(())
    }

    #[test]
    fn test_lookup_existing_keys() {
        assert_eq!(
            TranslationCatalog::translate(TranslateRequest {
                locale: "en",
                key: CommonKey::Back
            }),
            "Back"
        );
        assert_eq!(
            TranslationCatalog::translate(TranslateRequest {
                locale: "ru",
                key: CommonKey::Back
            }),
            "Назад"
        );
        assert_eq!(
            TranslationCatalog::translate(TranslateRequest {
                locale: "en",
                key: OnboardDeviceKey::SentinelReadinessCount
            }),
            "{ready} of {required} participants ready"
        );
        assert_eq!(
            TranslationCatalog::translate(TranslateRequest {
                locale: "ru",
                key: OnboardDeviceKey::SentinelReadinessLabel
            }),
            "Готовность участников"
        );
    }

    #[test]
    fn test_secret_count_labels() {
        for (locale, expected) in [("en", "Secrets: 3"), ("ru", "секретов: 3")] {
            assert_eq!(
                TranslationCatalog::translate_with_replacements(TranslateWithReplacementsRequest {
                    catalog_json: AppLocale::get_translation_catalog(locale),
                    locale,
                    key: VaultKey::SecretCount,
                    replacements: &[("count".to_owned(), "3".to_owned())],
                }),
                expected
            );
        }
    }

    #[test]
    fn device_passphrase_notice_distinguishes_recovery_and_warns_about_offline_guessing() {
        for (locale, recovery, risk) in [
            (
                "en",
                "separate from your recovery phrase",
                "guess the passphrase offline",
            ),
            (
                "ru",
                "отдельно от фразы восстановления",
                "подбирать парольную фразу без подключения к сети",
            ),
        ] {
            let notice = TranslationCatalog::translate(TranslateRequest {
                locale,
                key: DeviceProtectionKey::DevicePassphraseDescription,
            });
            assert!(notice.contains(recovery));
            assert!(notice.contains(risk));
        }
    }

    #[test]
    fn test_lookup_translation_reads_nested_catalog_key() {
        let lookup = |catalog_json| {
            TranslationCatalog::lookup_translation(LookupTranslationRequest {
                catalog_json,
                key: ProviderPickerKey::GoogleDrive,
            })
        };
        assert_eq!(
            lookup(AppLocale::get_translation_catalog("en")),
            TranslationLookup::Found("Google Drive".to_owned())
        );
        assert_eq!(lookup("{}"), TranslationLookup::Missing);
        assert_eq!(lookup("{"), TranslationLookup::InvalidCatalog);
    }

    #[test]
    fn test_translate_from_catalog_falls_back_to_english() {
        let unknown = "nonexistent.key.path";
        assert_eq!(
            TranslationCatalog::translate_dynamic(TranslateRequest {
                locale: "ru",
                key: unknown
            }),
            unknown
        );
        let stale_ru = r#"{"provider_picker":{"github":"GitHub"}}"#;
        assert_eq!(
            TranslationCatalog::translate_from_catalog(TranslateFromCatalogRequest {
                catalog_json: stale_ru,
                locale: "ru",
                key: ProviderPickerKey::GoogleDrive
            }),
            "Google Drive"
        );
        assert_eq!(
            TranslationCatalog::translate_from_catalog(TranslateFromCatalogRequest {
                catalog_json: stale_ru,
                locale: "en",
                key: ProviderPickerKey::GoogleDrive
            }),
            ProviderPickerKey::GoogleDrive.as_str()
        );
    }

    #[test]
    fn test_extension_catalog_keys_and_english_fallback() {
        assert_eq!(
            TranslationCatalog::translate(TranslateRequest {
                locale: "en",
                key: ExtensionKey::PopupPasswordFields
            }),
            "Password fields"
        );
        assert_eq!(
            TranslationCatalog::translate(TranslateRequest {
                locale: "ru",
                key: ExtensionKey::PopupPasswordFields
            }),
            "Поля пароля"
        );
        assert_eq!(
            TranslationCatalog::translate(TranslateRequest {
                locale: "ru",
                key: ExtensionKey::SetupProfileTitle
            }),
            "Расширение Nook - этот профиль браузера"
        );

        let stale_ru = r#"{"extension":{"popup":{"scan":"Сканировать"}}}"#;
        assert_eq!(
            TranslationCatalog::translate_from_catalog(TranslateFromCatalogRequest {
                catalog_json: stale_ru,
                locale: "ru",
                key: ExtensionKey::PopupSuggestedPassword
            }),
            "Suggested password"
        );
    }

    #[test]
    fn test_import_source_labels_do_not_repeat_the_import_action() {
        fn assert_source(key: impl TranslationKey, expected: &str) {
            assert_eq!(
                TranslationCatalog::translate(TranslateRequest { locale: "en", key }),
                expected
            );
            assert!(
                !TranslationCatalog::translate(TranslateRequest { locale: "en", key })
                    .starts_with("Import from ")
            );
            assert!(
                !TranslationCatalog::translate(TranslateRequest { locale: "ru", key })
                    .starts_with("Импорт из ")
            );
        }
        assert_source(ApplePasswordsImportKey::Source, "Safari / Apple Passwords");
        assert_source(
            ChromePasswordsImportKey::Source,
            "Chrome or another browser",
        );
        assert_source(DashlaneImportKey::Source, "Dashlane");
        assert_source(GoogleAuthenticatorImportKey::Source, "Google Authenticator");
        assert_source(BitwardenImportKey::Source, "Bitwarden");
        assert_source(KeepassxcImportKey::Source, "KeePassXC");
        assert_source(LastpassImportKey::Source, "LastPass");
        assert_source(OnepasswordImportKey::Source, "1Password");
        assert_source(ProtonPassImportKey::Source, "Proton Pass");
        assert_source(KeeperImportKey::Source, "Keeper");
    }

    #[test]
    fn test_parse_app_locale_accepts_exact_supported_values() {
        assert_eq!(AppLocale::parse_app_locale("en"), AppLocale::English);
        assert_eq!(AppLocale::parse_app_locale("ru"), AppLocale::Russian);
        assert_eq!(AppLocale::parse_app_locale("en-US"), AppLocale::Unsupported);
        assert_eq!(AppLocale::parse_app_locale(" de "), AppLocale::Unsupported);
        assert_eq!(
            SupportedAppLocale::try_from(AppLocale::Unsupported),
            Err(AppLocaleError::Unsupported)
        );
    }

    #[test]
    fn test_resolve_app_locale_from_tag_maps_bcp_47_tags() {
        assert_eq!(
            AppLocale::resolve_app_locale_from_tag("ru-RU"),
            AppLocale::Russian
        );
        assert_eq!(
            AppLocale::resolve_app_locale_from_tag("ru_BY"),
            AppLocale::Russian
        );
        assert_eq!(
            AppLocale::resolve_app_locale_from_tag("en-GB"),
            AppLocale::English
        );
        assert_eq!(
            AppLocale::resolve_app_locale_from_tag(" de-DE "),
            AppLocale::Unsupported
        );
    }

    #[test]
    fn only_text_leaves_are_messages_in_a_heterogeneous_catalog() -> serde_json::Result<()> {
        let catalog = TranslationCatalog::try_from(
            r#"{"custom":{"text":"kept","array":[1,true,null]},"number":2,"flag":true,"empty":null,"replace":["replacement"]}"#,
        )?;
        assert!(
            matches!(catalog.search("custom.text"), ParsedMessage::Found(Template(text)) if text == "kept")
        );
        for key in [
            "number",
            "flag",
            "empty",
            "replace",
            "custom",
            "custom.array",
            "custom.text.child",
        ] {
            assert!(matches!(catalog.search(key), ParsedMessage::Missing));
        }
        assert_eq!(
            serde_json::to_string(&catalog)?,
            r#"{"custom":{"array":[1,true,null],"text":"kept"},"empty":null,"flag":true,"number":2,"replace":["replacement"]}"#
        );
        Ok(())
    }
}
