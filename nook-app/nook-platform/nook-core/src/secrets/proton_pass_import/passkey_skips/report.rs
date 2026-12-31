#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! One line of the passkey import report. The browser supplies only the
//! active catalog. A missing template or phrase stays a failed lookup.

use super::{
    ProtonPassPasskeyFormatVersion, ProtonPassPasskeySkipDetail, ProtonPassPasskeySkipLabel,
    ProtonPassPasskeySkipReason, ProtonPassProtocolIdentifier,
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

impl ProtonPassPasskeySkip {
    #[must_use]
    pub fn translation_key(self) -> ImportFeedbackKey {
        match self.reason.label() {
            ProtonPassPasskeySkipLabel::Plain(key)
            | ProtonPassPasskeySkipLabel::Detailed { key, .. } => key,
        }
    }

    /// Only enumerated protocol identifiers, version numbers, and translated
    /// phrases may be interpolated. No decoder text or export content enters.
    #[must_use]
    pub fn message(self, catalog_json: &str) -> TranslationLookup {
        CountedPasskeyReport::render(self, catalog_json)
    }
}

// The count owner can fill the catalog slot but cannot construct a template
// or read a partial report. Only this module publishes a completed line.
pub(in crate::secrets) struct PasskeyReportTemplate(String);
pub(in crate::secrets) struct CountedPasskeyReport(String);

impl PasskeyReportTemplate {
    pub(in crate::secrets) fn fill_count(self, count: &str) -> CountedPasskeyReport {
        let Self(template) = self;
        CountedPasskeyReport(template.replace("{count}", count))
    }
}

impl ProtonPassProtocolIdentifier {
    fn fill_report(self, report: CountedPasskeyReport) -> CountedPasskeyReport {
        let Self(name) = self;
        report.with_detail(name)
    }
}

impl ProtonPassPasskeyFormatVersion {
    fn fill_report(self, report: CountedPasskeyReport) -> CountedPasskeyReport {
        let Self(version) = self;
        report.with_detail(&version.to_string())
    }
}

impl CountedPasskeyReport {
    fn with_detail(self, detail: &str) -> Self {
        let Self(text) = self;
        Self(text.replace("{detail}", detail))
    }

    fn render(skip: ProtonPassPasskeySkip, catalog_json: &str) -> TranslationLookup {
        let lookup = |key| {
            TranslationCatalog::lookup_translation(LookupTranslationRequest { catalog_json, key })
        };
        let template = lookup(skip.translation_key());
        let TranslationLookup::Found(text) = template else {
            return template;
        };
        let report = skip.count.fill_report(PasskeyReportTemplate(text));
        let Self(message) = match skip.reason.label() {
            ProtonPassPasskeySkipLabel::Plain(_) => report,
            ProtonPassPasskeySkipLabel::Detailed { detail, .. } => match detail {
                ProtonPassPasskeySkipDetail::Identifier(id) => id.fill_report(report),
                ProtonPassPasskeySkipDetail::Version(version) => version.fill_report(report),
                ProtonPassPasskeySkipDetail::Phrase(key) => match lookup(key) {
                    TranslationLookup::Found(phrase) => report.with_detail(&phrase),
                    failure @ (TranslationLookup::Missing | TranslationLookup::InvalidCatalog) => {
                        return failure;
                    }
                },
            },
        };
        TranslationLookup::Found(message)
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
