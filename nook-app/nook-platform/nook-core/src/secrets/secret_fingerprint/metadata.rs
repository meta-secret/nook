#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Provider metadata recognition and note enrichment retain exact source rules.
use zeroize::Zeroizing;
#[derive(Clone, Copy, PartialEq, Eq, strum::IntoStaticStr)]
enum ImportHeading {
    #[strum(serialize = "## Bitwarden")]
    Bitwarden,
    #[strum(serialize = "## 1Password")]
    OnePassword,
    #[strum(serialize = "## LastPass")]
    LastPass,
    #[strum(serialize = "## Proton Pass")]
    ProtonPass,
    #[strum(serialize = "## Browser password manager")]
    Browser,
    #[strum(serialize = "## Apple Passwords")]
    ApplePasswords,
}

struct ImportMetadataMarker {
    heading: ImportHeading,
    key_prefixes: &'static [&'static str],
}

const BITWARDEN_METADATA: ImportMetadataMarker = ImportMetadataMarker {
    heading: ImportHeading::Bitwarden,
    key_prefixes: &["totp:", "uri[", "field.", "field["],
};
const ONEPASSWORD_METADATA: ImportMetadataMarker = ImportMetadataMarker {
    heading: ImportHeading::OnePassword,
    key_prefixes: &[
        "format: 1PUX",
        "vault:",
        "state:",
        "tags:",
        "url.",
        "url[",
        "field[",
    ],
};
const LASTPASS_METADATA: ImportMetadataMarker = ImportMetadataMarker {
    heading: ImportHeading::LastPass,
    key_prefixes: &["group:", "favorite:", "totp:"],
};
const PROTON_PASS_METADATA: ImportMetadataMarker = ImportMetadataMarker {
    heading: ImportHeading::ProtonPass,
    key_prefixes: &[
        "vault:",
        "state:",
        "pinned:",
        "email:",
        "totp:",
        "url[",
        "field.",
        "field[",
        "passkeys_skipped:",
        "attachments_skipped:",
    ],
};
const BROWSER_METADATA: ImportMetadataMarker = ImportMetadataMarker {
    heading: ImportHeading::Browser,
    key_prefixes: &["name:"],
};
const APPLE_PASSWORDS_METADATA: ImportMetadataMarker = ImportMetadataMarker {
    heading: ImportHeading::ApplePasswords,
    key_prefixes: &["title:"],
};

const IMPORT_METADATA_MARKERS: [&ImportMetadataMarker; 4] = [
    &BITWARDEN_METADATA,
    &ONEPASSWORD_METADATA,
    &LASTPASS_METADATA,
    &PROTON_PASS_METADATA,
];
const LOGIN_IMPORT_METADATA_MARKERS: [&ImportMetadataMarker; 6] = [
    &BITWARDEN_METADATA,
    &ONEPASSWORD_METADATA,
    &LASTPASS_METADATA,
    &PROTON_PASS_METADATA,
    &BROWSER_METADATA,
    &APPLE_PASSWORDS_METADATA,
];

#[derive(Clone, Copy)]
pub(super) enum ImportMetadataPolicy {
    General,
    Login,
}
struct ProviderSections<'a> {
    body: &'a str,
    metadata: &'a str,
}

impl ImportMetadataPolicy {
    fn sections(self, normalized: &str) -> ProviderSections<'_> {
        // The byte offset and the slice must come from the exact same text.
        // Normalizing repeated carriage returns can change UTF-8 boundaries.
        match self
            .markers()
            .iter()
            .flat_map(|marker| marker.section_indices(normalized))
            .min()
        {
            Some(index) => {
                let (body, metadata) = normalized.split_at(index);
                ProviderSections {
                    body: body.trim_end(),
                    metadata: metadata.trim(),
                }
            }
            None => ProviderSections {
                body: normalized,
                metadata: "",
            },
        }
    }

    fn markers(self) -> &'static [&'static ImportMetadataMarker] {
        match self {
            Self::General => &IMPORT_METADATA_MARKERS,
            Self::Login => &LOGIN_IMPORT_METADATA_MARKERS,
        }
    }
}
pub(super) struct FingerprintText<'a> {
    value: &'a str,
}
impl<'a> FingerprintText<'a> {
    pub(super) fn new(value: &'a str) -> Self {
        Self { value }
    }
    pub(super) fn normalized(&self) -> Zeroizing<String> {
        let replaced = Zeroizing::new(self.value.replace("\r\n", "\n"));
        Zeroizing::new(replaced.trim().to_owned())
    }
}
impl ImportMetadataMarker {
    fn recognizes(&self, bullet: &str) -> bool {
        let is_dotted_onepassword_field = self.heading == ImportHeading::OnePassword
            && bullet
                .split_once(':')
                .is_some_and(|(key, _)| key.contains('.'));
        is_dotted_onepassword_field
            || self
                .key_prefixes
                .iter()
                .any(|prefix| bullet.starts_with(prefix))
    }
    fn section_indices<'a>(&'a self, normalized: &'a str) -> impl Iterator<Item = usize> + 'a {
        let heading: &'static str = self.heading.into();
        normalized
            .match_indices(heading)
            .filter_map(move |(index, _)| {
                let prefix = normalized.get(..index)?;
                if index != 0 && !prefix.ends_with("\n\n") {
                    return None;
                }
                let metadata = normalized
                    .get(index + heading.len()..)?
                    .strip_prefix('\n')?;
                let first_bullet = metadata.strip_prefix("- ")?.lines().next()?;
                self.recognizes(first_bullet).then_some(index)
            })
    }
}
pub(super) struct ProviderNotes<'a> {
    pub(super) text: &'a str,
    pub(super) policy: ImportMetadataPolicy,
}
impl ProviderNotes<'_> {
    pub(super) fn neutral(&self) -> Zeroizing<String> {
        let normalized = FingerprintText::new(self.text).normalized();
        match self.policy.sections(&normalized) {
            ProviderSections { metadata: "", .. } => normalized,
            sections => Zeroizing::new(sections.body.to_owned()),
        }
    }
    pub(super) fn merge(&self, incoming: &str) -> String {
        let existing = FingerprintText::new(self.text).normalized();
        let incoming = FingerprintText::new(incoming).normalized();
        if incoming.is_empty() || existing == incoming || existing.contains(incoming.as_str()) {
            existing.as_str().to_owned()
        } else if existing.is_empty() || incoming.contains(existing.as_str()) {
            incoming.as_str().to_owned()
        } else {
            let local_text = FingerprintText::new(&existing).normalized();
            let imported_text = FingerprintText::new(&incoming).normalized();
            let local = self.policy.sections(&local_text);
            let imported = self.policy.sections(&imported_text);
            if local.body == imported.body {
                let incoming_metadata = imported.metadata;
                if incoming_metadata.is_empty() || existing.contains(incoming_metadata) {
                    existing.as_str().to_owned()
                } else {
                    format!("{}\n\n{incoming_metadata}", existing.as_str())
                }
            } else {
                format!("{}\n\n{}", existing.as_str(), incoming.as_str())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FingerprintText, ImportMetadataPolicy, ProviderNotes};

    #[test]
    fn normalization_changes_crlf_and_edge_whitespace_only() {
        assert_eq!(
            FingerprintText::new(" \r\nA\r\nB\rC \t")
                .normalized()
                .as_str(),
            "A\nB\rC"
        );
        assert_eq!(
            FingerprintText::new("Mixed CASE\t inside")
                .normalized()
                .as_str(),
            "Mixed CASE\t inside"
        );
    }

    #[test]
    fn recognition_requires_a_heading_boundary_and_the_first_generated_bullet() {
        for text in [
            "user ## LastPass\n- group: Work",
            "user\n## LastPass\n- group: Work",
            "user\n\n## LastPass suffix\n- group: Work",
            "user\n\n## LastPass\nparagraph\n- group: Work",
            "user\n\n## LastPass\n- diary: first\n- group: Work",
            "user\n\n## lastpass\n- group: Work",
        ] {
            assert_eq!(
                (ProviderNotes {
                    text,
                    policy: ImportMetadataPolicy::General
                })
                .neutral()
                .as_str(),
                text
            );
        }
        for text in [
            "user\n\n## LastPass\n- group: Work",
            "user\n\n## LastPass\n- group: Work\nuser tail",
        ] {
            assert_eq!(
                (ProviderNotes {
                    text,
                    policy: ImportMetadataPolicy::General
                })
                .neutral()
                .as_str(),
                "user"
            );
        }
    }

    #[test]
    fn earliest_recognized_section_wins_independently_of_marker_list_order() {
        let text = "note\n\n## Proton Pass\n- vault: first\n\n## Bitwarden\n- field.PIN: second";
        assert_eq!(
            (ProviderNotes {
                text,
                policy: ImportMetadataPolicy::General
            })
            .neutral()
            .as_str(),
            "note"
        );
        let text = "## LastPass\n- group: Work";
        assert_eq!(
            (ProviderNotes {
                text,
                policy: ImportMetadataPolicy::General
            })
            .neutral()
            .as_str(),
            ""
        );
    }

    #[test]
    fn dotted_fields_are_recognized_only_for_onepassword_and_require_a_colon() {
        for (text, expected) in [
            ("note\n\n## 1Password\n- Security.TOTP: value", "note"),
            (
                "note\n\n## 1Password\n- Security.TOTP",
                "note\n\n## 1Password\n- Security.TOTP",
            ),
            (
                "note\n\n## LastPass\n- Security.TOTP: value",
                "note\n\n## LastPass\n- Security.TOTP: value",
            ),
        ] {
            assert_eq!(
                (ProviderNotes {
                    text,
                    policy: ImportMetadataPolicy::General
                })
                .neutral()
                .as_str(),
                expected
            );
        }
    }

    #[test]
    fn browser_and_apple_markers_are_login_specific() {
        for text in [
            "note\n\n## Browser password manager\n- name: Example",
            "note\n\n## Apple Passwords\n- title: Example",
        ] {
            assert_eq!(
                (ProviderNotes {
                    text,
                    policy: ImportMetadataPolicy::General
                })
                .neutral()
                .as_str(),
                text
            );
            assert_eq!(
                (ProviderNotes {
                    text,
                    policy: ImportMetadataPolicy::Login
                })
                .neutral()
                .as_str(),
                "note"
            );
        }
    }

    #[test]
    fn merge_preserves_containment_rules_and_incoming_order() {
        for (existing, incoming, expected) in [
            (" A ", "", "A"),
            ("A", " A ", "A"),
            ("ABC", "B", "ABC"),
            ("", " B ", "B"),
            ("B", "ABC", "ABC"),
            ("A", "B", "A\n\nB"),
            ("A\r\nline", "B", "A\nline\n\nB"),
        ] {
            assert_eq!(
                (ProviderNotes {
                    text: existing,
                    policy: ImportMetadataPolicy::General
                })
                .merge(incoming),
                expected
            );
        }
    }

    #[test]
    fn matching_bases_append_only_new_metadata_and_remain_idempotent() {
        let existing = "note\n\n## LastPass\n- group: Work";
        let incoming = "note\n\n## Proton Pass\n- vault: Personal";
        let merged = (ProviderNotes {
            text: existing,
            policy: ImportMetadataPolicy::General,
        })
        .merge(incoming);
        assert_eq!(
            merged,
            "note\n\n## LastPass\n- group: Work\n\n## Proton Pass\n- vault: Personal"
        );
        assert_eq!(
            (ProviderNotes {
                text: &merged,
                policy: ImportMetadataPolicy::General
            })
            .merge(incoming),
            merged
        );
        assert_eq!(
            (ProviderNotes {
                text: existing,
                policy: ImportMetadataPolicy::General
            })
            .merge("note"),
            existing
        );
    }
}
