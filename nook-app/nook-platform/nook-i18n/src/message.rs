use std::borrow::Cow;

use crate::{
    BundledLookupRequest, CatalogApplication, SupportedAppLocale, TranslationLookup, keys,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

/// An admitted message in the bundled catalog, independent of the display locale.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(try_from = "String")]
#[tsify(type = "string")]
pub struct CatalogMessage(Cow<'static, str>);

include!(concat!(env!("OUT_DIR"), "/message_keys.rs"));

/// The catalog holds no message at a key a host named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the translation catalog holds no message at this key")]
pub struct UnknownMessageKey;

impl TryFrom<String> for CatalogMessage {
    type Error = UnknownMessageKey;

    fn try_from(key: String) -> Result<Self, Self::Error> {
        match CatalogApplication::Full.lookup(BundledLookupRequest {
            locale: SupportedAppLocale::English,
            key: &key,
        }) {
            TranslationLookup::Found(_) => Ok(Self(Cow::Owned(key))),
            TranslationLookup::Missing | TranslationLookup::InvalidCatalog => {
                Err(UnknownMessageKey)
            }
        }
    }
}

impl CatalogMessage {
    #[must_use]
    pub fn lookup(&self, locale: SupportedAppLocale) -> TranslationLookup {
        CatalogApplication::Full.lookup(BundledLookupRequest {
            locale,
            key: &self.0,
        })
    }
}
