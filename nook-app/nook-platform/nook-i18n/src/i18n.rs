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
impl SupportedAppLocale {
    const fn option(self) -> LocaleOption {
        match self {
            Self::English => LocaleOption::ENGLISH,
            Self::Russian => LocaleOption::RUSSIAN,
        }
    }

    #[must_use]
    pub const fn code(self) -> &'static str {
        self.option().code
    }
    pub fn resolve<'a>(tags: impl IntoIterator<Item = &'a str>) -> Self {
        Self::preferred(None, tags)
    }
}
impl TryFrom<AppLocale> for SupportedAppLocale {
    type Error = &'static str;
    fn try_from(locale: AppLocale) -> Result<Self, Self::Error> {
        match locale {
            AppLocale::English => Ok(Self::English),
            AppLocale::Russian => Ok(Self::Russian),
            AppLocale::Unsupported => {
                Err("unsupported locale does not have an application locale code")
            }
        }
    }
}

/// Parsed translation data; raw JSON is decoded once at the catalog boundary.
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct TranslationCatalog {
    document: TranslationNode,
}

/// Typed recursive catalog wire nodes preserve scalar and array merge semantics.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum TranslationNode {
    Text(String),
    Number(serde_json::Number),
    Boolean(bool),
    Array(Vec<TranslationNode>),
    Null,
    Group(BTreeMap<String, TranslationNode>),
}
impl TranslationNode {
    fn overlay(self, overlay: Self) -> Self {
        match (self, overlay) {
            (Self::Group(mut base), Self::Group(overlay)) => {
                for (key, value) in overlay {
                    let updated = match base.remove(&key) {
                        Some(existing) => existing.overlay(value),
                        None => value,
                    };
                    base.insert(key, updated);
                }
                Self::Group(base)
            }
            (_, overlay) => overlay,
        }
    }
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

/// Named values required by `TranslationCatalog::resolve_error_message`.
#[derive(Clone, Copy)]
pub struct ResolveErrorMessageRequest<'a> {
    pub catalog_json: &'a str,
    pub locale: &'a str,
    pub message: &'a str,
}

/// Named values required by `TranslationCatalog::merge_translation_catalogs`.
#[derive(Clone, Copy)]
pub struct MergeTranslationCatalogsRequest<'a> {
    pub base_json: &'a str,
    pub overlay_json: &'a str,
}

/// Named values required by `TranslationCatalog::resolve_translation_catalog`.
#[derive(Clone, Copy)]
pub enum TranslationCatalogSource<'a> {
    Bundled,
    Supplied(&'a str),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslationLookup {
    Found(String),
    Missing,
    InvalidCatalog,
}
enum TranslationPrefixMatch<'a> {
    Unmatched,
    Remainder(&'a str),
}

#[derive(Clone, Copy)]
pub struct ResolveTranslationCatalogRequest<'a> {
    pub locale: &'a str,
    pub wasm_catalog_json: TranslationCatalogSource<'a>,
}

/// Named values required by `TranslationCatalog::translate`.
#[derive(Clone, Copy)]
pub struct TranslateRequest<'a, K> {
    pub locale: &'a str,
    pub key: K,
}

/// Named values required by `TranslationCatalog::lookup_key`.
#[derive(Clone, Copy)]
struct LookupKeyRequest<'a> {
    json_str: &'a str,
    key: &'a str,
}

#[derive(Clone, Copy)]
struct TranslationPrefix<'a> {
    value: &'a str,
    prefix: &'a str,
}

impl TranslationCatalog {
    /// Parses a typed translation catalog from its JSON representation.
    ///
    /// # Errors
    ///
    /// Returns an error when the supplied JSON is not a translation catalog.
    pub fn parse(catalog_json: &str) -> serde_json::Result<Self> {
        serde_json::from_str(catalog_json).map(|document| Self { document })
    }
    #[must_use]
    pub fn lookup(&self, key: impl TranslationKey) -> TranslationLookup {
        self.lookup_dynamic(key.as_str())
    }

    #[must_use]
    pub fn lookup_dynamic(&self, key: &str) -> TranslationLookup {
        let mut current = &self.document;
        for part in key.split('.') {
            let TranslationNode::Group(group) = current else {
                return TranslationLookup::Missing;
            };
            let Some(next) = group.get(part) else {
                return TranslationLookup::Missing;
            };
            current = next;
        }
        match current {
            TranslationNode::Text(text) => TranslationLookup::Found(text.clone()),
            TranslationNode::Group(_)
            | TranslationNode::Number(_)
            | TranslationNode::Boolean(_)
            | TranslationNode::Array(_)
            | TranslationNode::Null => TranslationLookup::Missing,
        }
    }
}

impl AppLocale {
    #[must_use]
    pub const fn is_supported(self) -> bool {
        !matches!(self, Self::Unsupported)
    }
}

/// Picks the first supported locale from an ordered language tag list.
impl AppLocale {
    #[must_use]
    pub fn resolve_app_locale_from_tags<'a>(
        tags: impl IntoIterator<Item = &'a str>,
    ) -> &'static str {
        SupportedAppLocale::resolve(tags).code()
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
        let LookupTranslationRequest { catalog_json, key } = request;
        TranslationCatalog::lookup_key(LookupKeyRequest {
            json_str: catalog_json,
            key,
        })
    }
}

/// Translates a key from a resolved catalog, with fallback to English if not found.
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
        CatalogApplication::Full.translate_with_replacements_dynamic(
            TranslateWithReplacementsRequest {
                catalog_json: request.catalog_json,
                locale: request.locale,
                replacements: request.replacements,
                key: request.key.as_str(),
            },
        )
    }

    /// Accepts translation paths supplied at runtime.
    #[must_use]
    pub fn translate_with_replacements_dynamic(
        request: TranslateWithReplacementsRequest<'_, &str>,
    ) -> String {
        CatalogApplication::Full.translate_with_legacy_replacements(request)
    }
}

/// Removes stable storage-adapter prefixes and translates error keys.
impl TranslationCatalog {
    #[must_use]
    pub fn resolve_error_message(request: ResolveErrorMessageRequest<'_>) -> String {
        CatalogApplication::Full.resolve_error_message(request)
    }
}

/// Deep-merges two JSON catalogs. Overlay wins on scalar and array conflicts.
///
/// This keeps newer bundled keys available when an older wasm/catalog copy is
/// passed in, while preserving keys that only exist in the base catalog.
///
/// # Errors
///
/// Returns an error when either input is not valid JSON or when the merged
/// catalog cannot be serialized.
impl TranslationCatalog {
    /// Deep-merges two serialized translation catalogs, preferring overlay values.
    ///
    /// # Errors
    ///
    /// Returns an error when either catalog cannot be parsed or the merged catalog
    /// cannot be serialized.
    pub fn merge_translation_catalogs(
        request: MergeTranslationCatalogsRequest<'_>,
    ) -> serde_json::Result<String> {
        let MergeTranslationCatalogsRequest {
            base_json,
            overlay_json,
        } = request;
        let base = Self::parse(base_json)?;
        let overlay = Self::parse(overlay_json)?;
        let base = Self {
            document: base.document.overlay(overlay.document),
        };
        serde_json::to_string(&base)
    }
}

impl TranslationCatalog {
    /// Resolves the active catalog for a locale. The embedded catalog is used as the
    /// overlay so bundled keys win when a caller supplies a stale wasm catalog.
    ///
    /// # Errors
    ///
    /// Returns an error when a supplied catalog cannot be parsed or merged.
    pub fn resolve_translation_catalog(
        request: ResolveTranslationCatalogRequest<'_>,
    ) -> serde_json::Result<String> {
        CatalogApplication::Full.resolve_translation_catalog(request)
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
        TranslationCatalog::translate_from_catalog_dynamic(TranslateFromCatalogRequest {
            catalog_json: AppLocale::get_translation_catalog(locale),
            locale,
            key,
        })
    }
}

impl TranslationCatalog {
    fn lookup_key(request: LookupKeyRequest<'_>) -> TranslationLookup {
        let LookupKeyRequest { json_str, key } = request;
        CatalogApplication::Full.lookup_catalog(json_str, key)
    }
}

impl TranslationCatalog {
    fn strip_prefix_ignore_ascii_case(
        request: TranslationPrefix<'_>,
    ) -> TranslationPrefixMatch<'_> {
        let TranslationPrefix { value, prefix } = request;
        match value.get(..prefix.len()) {
            Some(candidate) if candidate.eq_ignore_ascii_case(prefix) => {
                match value.get(prefix.len()..) {
                    Some(tail) => TranslationPrefixMatch::Remainder(tail),
                    None => TranslationPrefixMatch::Unmatched,
                }
            }
            _ => TranslationPrefixMatch::Unmatched,
        }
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
        for locale in ["en", "ru"] {
            let bundle = AppLocale::get_translation_catalog(locale);
            let catalog = TranslationCatalog::parse(bundle)?;
            let mut leaves = Vec::new();
            collect_paths(&catalog.document, "", &mut leaves);
            leaves.sort_unstable();
            assert_eq!(variants, leaves);
            assert!(matches!(
                catalog.lookup(CommonKey::Back),
                TranslationLookup::Found(_)
            ));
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
    fn test_fallback_to_english() {
        // Test key that exists in English but not in Russian (if we hypothetically added one)
        assert_eq!(
            TranslationCatalog::translate_dynamic(TranslateRequest {
                locale: "ru",
                key: "nonexistent.key.path"
            }),
            "nonexistent.key.path"
        );
    }

    #[test]
    fn test_secret_count_labels() {
        assert_eq!(
            TranslationCatalog::translate(TranslateRequest {
                locale: "en",
                key: VaultKey::SecretCount
            }),
            "Secrets: {count}"
        );
        assert_eq!(
            TranslationCatalog::translate(TranslateRequest {
                locale: "ru",
                key: VaultKey::SecretCount
            }),
            "секретов: {count}"
        );
    }

    #[test]
    fn test_catalog_retrieval() {
        let en_catalog = AppLocale::get_translation_catalog("en");
        let ru_catalog = AppLocale::get_translation_catalog("ru");
        assert!(en_catalog.contains("Unlock your vault"));
        assert!(ru_catalog.contains("Разблокировать сейф"));
    }

    #[test]
    fn resolving_the_current_bundle_reuses_it_for_lookups() -> serde_json::Result<()> {
        for locale in ["en", "ru"] {
            let bundled = AppLocale::get_translation_catalog(locale);
            let resolved = TranslationCatalog::resolve_translation_catalog(
                ResolveTranslationCatalogRequest {
                    locale,
                    wasm_catalog_json: TranslationCatalogSource::Supplied(bundled),
                },
            )?;
            assert_eq!(resolved, bundled);
        }
        Ok(())
    }

    #[test]
    fn test_lookup_translation_reads_nested_catalog_key() {
        assert_eq!(
            TranslationCatalog::lookup_translation(LookupTranslationRequest {
                catalog_json: AppLocale::get_translation_catalog("en"),
                key: ProviderPickerKey::GoogleDrive
            }),
            TranslationLookup::Found("Google Drive".to_owned())
        );
    }

    #[test]
    fn test_translate_from_catalog_falls_back_to_english() {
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
    fn typed_templates_preserve_inserted_text_and_legacy_dynamic_calls_keep_ordered_replacement() {
        let catalog_json = r#"{"common":{"back":"{participant} — {vault}"}}"#;
        let replacements = [
            ("participant".to_owned(), "{vault}".to_owned()),
            ("vault".to_owned(), "Home".to_owned()),
        ];
        assert_eq!(
            TranslationCatalog::translate_with_replacements(TranslateWithReplacementsRequest {
                catalog_json,
                locale: "en",
                key: CommonKey::Back,
                replacements: &replacements,
            }),
            "{vault} — Home"
        );
        assert_eq!(
            TranslationCatalog::translate_with_replacements_dynamic(
                TranslateWithReplacementsRequest {
                    catalog_json,
                    locale: "en",
                    key: CommonKey::Back.as_str(),
                    replacements: &replacements,
                }
            ),
            "Home — Home"
        );
    }

    #[test]
    fn translation_replacements_and_error_messages_are_portable() {
        assert_eq!(
            TranslationCatalog::translate_with_replacements(TranslateWithReplacementsRequest {
                catalog_json: AppLocale::get_translation_catalog("en"),
                locale: "en",
                key: VaultKey::SecretCount,
                replacements: &[("count".to_owned(), "3".to_owned())]
            }),
            "Secrets: 3"
        );
        assert_eq!(
            TranslationCatalog::translate_with_replacements_dynamic(
                TranslateWithReplacementsRequest {
                    catalog_json: r#"{"message":"{value} {value}"}"#,
                    locale: "en",
                    key: "message",
                    replacements: &[("value".to_owned(), "first".to_owned())]
                }
            ),
            // A message that names a value twice shows it both times.
            "first first"
        );
        assert_eq!(
            TranslationCatalog::resolve_error_message(ResolveErrorMessageRequest {
                catalog_json: AppLocale::get_translation_catalog("en"),
                locale: "en",
                message: "GitHub error: Drive error: errors.engine_unavailable"
            }),
            "Vault engine is not available. Refresh the page and try again."
        );
        assert_eq!(
            TranslationCatalog::resolve_error_message(ResolveErrorMessageRequest {
                catalog_json: "{}",
                locale: "en",
                message: "Drive error: unavailable"
            }),
            "Drive error: unavailable"
        );
    }

    #[test]
    fn test_merge_translation_catalogs_overlay_wins_recursively() -> serde_json::Result<()> {
        let base = r#"{"provider_picker":{"this_device":"Это устройство","github":"GitHub"}}"#;
        let overlay =
            r#"{"provider_picker":{"github":"GitHub updated","google_drive":"Google Drive"}}"#;
        let merged =
            TranslationCatalog::merge_translation_catalogs(MergeTranslationCatalogsRequest {
                base_json: base,
                overlay_json: overlay,
            })?;
        assert_eq!(
            TranslationCatalog::lookup_translation(LookupTranslationRequest {
                catalog_json: &merged,
                key: ProviderPickerKey::ThisDevice
            }),
            TranslationLookup::Found("Это устройство".to_owned())
        );
        assert_eq!(
            TranslationCatalog::lookup_translation(LookupTranslationRequest {
                catalog_json: &merged,
                key: ProviderPickerKey::Github
            }),
            TranslationLookup::Found("GitHub updated".to_owned())
        );
        assert_eq!(
            TranslationCatalog::lookup_translation(LookupTranslationRequest {
                catalog_json: &merged,
                key: ProviderPickerKey::GoogleDrive
            }),
            TranslationLookup::Found("Google Drive".to_owned())
        );
        Ok(())
    }

    #[test]
    fn test_resolve_translation_catalog_overlays_bundled_keys() -> serde_json::Result<()> {
        let stale_ru = r#"{"provider_picker":{"this_device":"Это устройство","github":"GitHub"}}"#;
        let resolved =
            TranslationCatalog::resolve_translation_catalog(ResolveTranslationCatalogRequest {
                locale: "ru",
                wasm_catalog_json: TranslationCatalogSource::Supplied(stale_ru),
            })?;
        assert_eq!(
            TranslationCatalog::lookup_translation(LookupTranslationRequest {
                catalog_json: &resolved,
                key: ProviderPickerKey::GoogleDrive
            }),
            TranslationLookup::Found("Google Drive".to_owned())
        );
        assert_eq!(
            TranslationCatalog::lookup_translation(LookupTranslationRequest {
                catalog_json: &resolved,
                key: ProviderPickerKey::ThisDevice
            }),
            TranslationLookup::Found("Это устройство".to_owned())
        );
        Ok(())
    }

    #[test]
    fn test_resolve_translation_catalog_rejects_malformed_supplied_catalog() {
        assert!(
            TranslationCatalog::resolve_translation_catalog(ResolveTranslationCatalogRequest {
                locale: "en",
                wasm_catalog_json: TranslationCatalogSource::Supplied("{"),
            })
            .is_err()
        );
        assert!(
            TranslationCatalog::resolve_translation_catalog(ResolveTranslationCatalogRequest {
                locale: "en",
                wasm_catalog_json: TranslationCatalogSource::Bundled,
            })
            .is_ok()
        );
    }

    #[test]
    fn direct_import_title_uses_the_extension_catalog_and_english_fallback() {
        assert_eq!(
            TranslationCatalog::translate(TranslateRequest {
                locale: "ru",
                key: DirectImportKey::ProtonPassTitle
            }),
            "Импорт из Proton Pass"
        );
        assert_eq!(
            TranslationCatalog::translate_from_catalog(TranslateFromCatalogRequest {
                catalog_json: "{}",
                locale: "ru",
                key: DirectImportKey::ProtonPassTitle
            }),
            "Import from Proton Pass"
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
    fn test_resolve_app_locale_from_tags_respects_preference_order() {
        assert_eq!(
            AppLocale::resolve_app_locale_from_tags(["de-DE", "ru-RU"]),
            "ru"
        );
        assert_eq!(
            AppLocale::resolve_app_locale_from_tags(["de-DE", "fr-FR"]),
            "en"
        );
        assert_eq!(
            AppLocale::resolve_app_locale_from_tags(["en-US", "ru-RU"]),
            "en"
        );
    }
    #[test]
    fn heterogeneous_catalog_merge_preserves_unrelated_translation_nodes() -> serde_json::Result<()>
    {
        let merged = TranslationCatalog::merge_translation_catalogs(
            MergeTranslationCatalogsRequest {
                base_json: r#"{"custom":{"text":"kept","array":[1,true,null]},"number":1,"flag":false,"empty":null,"replace":{"old":"value"}}"#,
                overlay_json: r#"{"custom":{"added":"new"},"number":2,"flag":true,"replace":["replacement"],"text":"visible"}"#,
            },
        )?;
        let catalog = TranslationCatalog::parse(&merged)?;
        assert_eq!(
            catalog.lookup_dynamic("custom.text"),
            TranslationLookup::Found("kept".to_owned())
        );
        assert_eq!(
            catalog.lookup_dynamic("custom.added"),
            TranslationLookup::Found("new".to_owned())
        );
        for key in ["number", "flag", "empty", "replace", "custom.array"] {
            assert_eq!(catalog.lookup_dynamic(key), TranslationLookup::Missing);
        }
        // The exact wire round trip proves non-text nodes were preserved,
        // rather than merely ignored by lookup.
        assert_eq!(
            serde_json::to_string(&catalog)?,
            r#"{"custom":{"added":"new","array":[1,true,null],"text":"kept"},"empty":null,"flag":true,"number":2,"replace":["replacement"],"text":"visible"}"#
        );
        Ok(())
    }
}
