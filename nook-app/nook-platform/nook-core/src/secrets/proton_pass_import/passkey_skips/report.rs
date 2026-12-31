#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! One line of the passkey import report. The browser supplies only the
//! active catalog. A missing template or phrase stays a failed lookup.

use super::{
    ProtonPassPasskeySkipDetail, ProtonPassPasskeySkipLabel, ProtonPassPasskeySkipReason,
    ProtonPassProtocolIdentifier,
};
use crate::SecretImportUnsupportedRecordCount;
use nook_i18n::{
    LookupTranslationRequest, TranslationCatalog, TranslationLookup, keys::ImportFeedbackKey,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtonPassPasskeySkip {
    pub reason: ProtonPassPasskeySkipReason,
    pub count: SecretImportUnsupportedRecordCount,
}

impl From<ProtonPassPasskeySkip> for ImportFeedbackKey {
    fn from(skip: ProtonPassPasskeySkip) -> Self {
        match ProtonPassPasskeySkipLabel::from(skip.reason) {
            ProtonPassPasskeySkipLabel::Plain(key)
            | ProtonPassPasskeySkipLabel::Detailed { key, .. } => key,
        }
    }
}

impl ProtonPassPasskeySkip {
    /// Only enumerated protocol identifiers, version numbers, and translated
    /// phrases may be interpolated. No decoder text or export content enters.
    #[must_use]
    pub fn message(self, catalog_json: &str) -> TranslationLookup {
        let lookup = |key| {
            TranslationCatalog::lookup_translation(LookupTranslationRequest { catalog_json, key })
        };
        let template = lookup(ImportFeedbackKey::from(self));
        let TranslationLookup::Found(text) = template else {
            return template;
        };
        let counted = text.replace("{count}", &usize::from(self.count).to_string());
        let ProtonPassPasskeySkipLabel::Detailed { detail, .. } =
            ProtonPassPasskeySkipLabel::from(self.reason)
        else {
            return TranslationLookup::Found(counted);
        };
        let detail = match detail {
            ProtonPassPasskeySkipDetail::Identifier(ProtonPassProtocolIdentifier(name)) => {
                name.to_owned()
            }
            ProtonPassPasskeySkipDetail::Version(version) => u8::from(version).to_string(),
            ProtonPassPasskeySkipDetail::Phrase(key) => match lookup(key) {
                TranslationLookup::Found(phrase) => phrase,
                failure @ (TranslationLookup::Missing | TranslationLookup::InvalidCatalog) => {
                    return failure;
                }
            },
        };
        TranslationLookup::Found(counted.replace("{detail}", &detail))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProtonPassMessagePackFailure, ProtonPassPasskeyKeyParameter};
    use nook_i18n::{CatalogApplication, SupportedAppLocale};

    #[test]
    fn localized_counts_keep_protocol_names_and_translate_phrases() {
        let catalog = CatalogApplication::Simple.catalog(SupportedAppLocale::Russian);
        for (reason, expected) in [
            (
                ProtonPassPasskeySkipReason::MalformedEntry,
                "Нечитаемые записи ключей доступа: 21.",
            ),
            (
                ProtonPassPasskeySkipReason::CredentialDecode(
                    ProtonPassMessagePackFailure::Truncated,
                ),
                "Ключи доступа, данные которых не удалось прочитать (данные обрываются): 21.",
            ),
            (
                ProtonPassPasskeySkipReason::MissingKeyParameter(ProtonPassPasskeyKeyParameter::D),
                "Ключи доступа без параметра ключа d: 21.",
            ),
            (
                ProtonPassPasskeySkipReason::EnvelopeVersion(2.into()),
                "Ключи доступа в неподдерживаемой версии формата 2: 21.",
            ),
        ] {
            let skip = ProtonPassPasskeySkip {
                reason,
                count: 21.into(),
            };
            assert_eq!(
                skip.message(catalog),
                TranslationLookup::Found(expected.to_owned())
            );
        }
    }

    #[test]
    fn missing_detail_and_invalid_catalog_cannot_render_a_partial_message() {
        let skip = ProtonPassPasskeySkip {
            reason: ProtonPassPasskeySkipReason::CredentialDecode(
                ProtonPassMessagePackFailure::Truncated,
            ),
            count: 1.into(),
        };
        assert_eq!(skip.message("!"), TranslationLookup::InvalidCatalog);
        assert_eq!(skip.message("{}"), TranslationLookup::Missing);
        let missing_phrase =
            r#"{"import_feedback":{"passkey_credential_decode":"{detail} {count}"}}"#;
        assert_eq!(skip.message(missing_phrase), TranslationLookup::Missing);
    }
}
