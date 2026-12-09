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
}

/// Generate each category from a single exhaustive list of variants and wire paths.
macro_rules! category_keys {
    ($name:ident { $($variant:ident => $path:literal,)+ }) => {
        use std::fmt;

        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($variant,)+ }

        impl $name {
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $path,)+ }
            }

            #[cfg(test)]
            pub(crate) fn catalog_paths() -> Vec<&'static str> {
                [$(Self::$variant,)+]
                    .into_iter()
                    .map(|key| {
                        let path = $crate::TranslationKey::as_str(key);
                        assert_eq!(key.to_string(), path);
                        path
                    })
                    .collect()
            }
        }

        impl $crate::TranslationKey for $name {
            fn as_str(self) -> &'static str {
                self.as_str()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}
pub(crate) use category_keys;
