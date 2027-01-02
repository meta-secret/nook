//! Section labels select either a credential or an ordered note entry.
use super::values::{ExclusionCounts, ExportFieldExclusion, OnePasswordValue};
use super::{OnePasswordField, OnePasswordSection};
use crate::secrets::import_support::{
    ExcludedFieldCount, ImportFieldPosition, ImportMetadataEntry, ImportMetadataKey, ImportText,
    NonBlankImportText,
};
use serde::Deserialize;
use strum::ParseError;
use zeroize::Zeroize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumString)]
#[strum(ascii_case_insensitive)]
pub(super) enum LoginFieldRole {
    Username,
    Password,
}

#[derive(Clone, Copy, PartialEq, Eq, strum::EnumString)]
#[strum(ascii_case_insensitive)]
pub(super) enum CardFieldRole {
    #[strum(
        serialize = "cardholder",
        serialize = "cardholder name",
        serialize = "name on card"
    )]
    Cardholder,
    #[strum(
        serialize = "number",
        serialize = "card number",
        serialize = "credit card number",
        serialize = "ccnum"
    )]
    Number,
    #[strum(
        serialize = "expiry",
        serialize = "expires",
        serialize = "expiration",
        serialize = "expiry date",
        serialize = "valid thru"
    )]
    Expiry,
    #[strum(
        serialize = "cvv",
        serialize = "cvc",
        serialize = "security code",
        serialize = "verification number"
    )]
    Cvv,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SectionRole {
    Login(LoginFieldRole),
    Card(CardFieldRole),
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub(super) enum FieldLabel {
    Credential(SectionRole),
    #[default]
    Metadata,
}

impl From<String> for FieldLabel {
    fn from(mut name: String) -> Self {
        let label = Self::from(name.trim());
        name.zeroize();
        label
    }
}

impl From<&str> for FieldLabel {
    fn from(name: &str) -> Self {
        let role = match name.parse::<LoginFieldRole>() {
            Ok(login) => SectionRole::Login(login),
            // Email is a field label, never a 1PUX designation.
            Err(ParseError::VariantNotFound) if name.eq_ignore_ascii_case("email") => {
                SectionRole::Login(LoginFieldRole::Username)
            }
            Err(ParseError::VariantNotFound) => match name.parse::<CardFieldRole>() {
                Ok(card) => SectionRole::Card(card),
                Err(ParseError::VariantNotFound) => return Self::Metadata,
            },
        };
        Self::Credential(role)
    }
}

pub(super) enum SectionCredential {
    Absent,
    Blank,
    Unsupported,
    Present(NonBlankImportText),
}

impl SectionRole {
    /// Stop on the first matching label, including blank and unsupported values.
    pub(super) fn credential(self, sections: &mut [OnePasswordSection]) -> SectionCredential {
        let Some(field) = sections
            .iter_mut()
            .flat_map(|section| &mut section.fields)
            .find(|field| field.label == FieldLabel::Credential(self))
        else {
            return SectionCredential::Absent;
        };
        match NonBlankImportText::try_from(OnePasswordValue::from(&mut field.value)) {
            Ok(text) => SectionCredential::Present(text),
            Err(ExportFieldExclusion::Blank | ExportFieldExclusion::TextlessArray(_)) => {
                SectionCredential::Blank
            }
            Err(ExportFieldExclusion::Null) => SectionCredential::Unsupported,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum MetadataPolicy {
    OmitCredentials,
    AllFields,
}

enum MetadataDecision {
    Include(ImportMetadataEntry),
    CredentialOmitted,
    Excluded(ExportFieldExclusion),
}

#[derive(Default)]
pub(super) struct SectionMetadata {
    pub(super) entries: Vec<ImportMetadataEntry>,
    excluded: ExclusionCounts,
    omitted_credentials: ExcludedFieldCount,
}

struct MetadataField<'a> {
    field: &'a mut OnePasswordField,
    section: &'a str,
    position: ImportFieldPosition,
}

impl MetadataField<'_> {
    fn key(&self) -> ImportMetadataKey {
        let name = match self.field.title.trim() {
            "" => self.field.id.trim(),
            title => title,
        };
        let key = match name {
            "" => self.position.numbered_key(),
            label => ImportMetadataKey::from(label.to_owned()),
        };
        key.in_section(self.section)
    }

    fn decision(self, policy: MetadataPolicy) -> MetadataDecision {
        match policy {
            MetadataPolicy::OmitCredentials => {
                if let FieldLabel::Credential(_) = self.field.label {
                    return MetadataDecision::CredentialOmitted;
                }
            }
            MetadataPolicy::AllFields => {}
        }
        match NonBlankImportText::try_from(OnePasswordValue::from(&mut self.field.value)) {
            Ok(text) => MetadataDecision::Include(ImportMetadataEntry {
                key: self.key(),
                value: ImportText::Present(text),
            }),
            Err(reason) => MetadataDecision::Excluded(reason),
        }
    }
}

impl SectionMetadata {
    #[must_use]
    fn including(mut self, decision: MetadataDecision) -> Self {
        match decision {
            MetadataDecision::Include(entry) => self.entries.push(entry),
            MetadataDecision::CredentialOmitted => {
                self.omitted_credentials = self.omitted_credentials.including_one();
            }
            MetadataDecision::Excluded(reason) => self.excluded = self.excluded.including(reason),
        }
        self
    }
}

impl MetadataPolicy {
    pub(super) fn collect(self, sections: Vec<OnePasswordSection>) -> SectionMetadata {
        let mut selected = SectionMetadata::default();
        for mut section in sections {
            let name = match section.title.trim() {
                "" => section.name.trim(),
                title => title,
            };
            for (index, field) in section.fields.iter_mut().enumerate() {
                let source = MetadataField {
                    section: name,
                    field,
                    position: index.into(),
                };
                selected = selected.including(source.decision(self));
            }
        }
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::super::OnePasswordSection;
    use super::{CardFieldRole, LoginFieldRole, MetadataPolicy, SectionCredential, SectionRole};
    use crate::secrets::import_support::{ImportMetadataEntry, ImportText};

    #[test]
    fn the_first_label_decides_even_when_its_value_is_excluded() -> serde_json::Result<()> {
        let mut sections: Vec<OnePasswordSection> = serde_json::from_str(
            r#"[
            {"fields":[{"title":" EMail ","value":" "},{"id":"PASSWORD","value":null}]},
            {"fields":[{"title":"username","value":"later"},{"title":"Password","value":"later"}]}
        ]"#,
        )?;
        assert!(matches!(
            SectionRole::Login(LoginFieldRole::Username).credential(&mut sections),
            SectionCredential::Blank
        ));
        assert!(matches!(
            SectionRole::Login(LoginFieldRole::Password).credential(&mut sections),
            SectionCredential::Unsupported
        ));
        assert!(matches!(
            SectionRole::Card(CardFieldRole::Number).credential(&mut sections),
            SectionCredential::Absent
        ));
        Ok(())
    }

    #[test]
    fn card_aliases_use_the_title_before_the_id_and_preserve_bytes() -> anyhow::Result<()> {
        let mut sections: Vec<OnePasswordSection> = serde_json::from_str(
            r#"[{"fields":[
            {"title":"Cardholder Name","id":"number","value":"  name  "},
            {"title":"  ","id":"CCNUM","value":"123"},
            {"title":"VALID THRU","value":[]},
            {"title":"expiry","value":203012},
            {"title":"security code","value":null}
        ]}]"#,
        )?;
        let SectionCredential::Present(name) =
            SectionRole::Card(CardFieldRole::Cardholder).credential(&mut sections)
        else {
            anyhow::bail!("expected cardholder")
        };
        assert!(ImportText::Present(name) == ImportText::from("  name  ".to_owned()));
        let SectionCredential::Present(number) =
            SectionRole::Card(CardFieldRole::Number).credential(&mut sections)
        else {
            anyhow::bail!("expected number")
        };
        assert!(ImportText::Present(number) == ImportText::from("123".to_owned()));
        assert!(matches!(
            SectionRole::Card(CardFieldRole::Expiry).credential(&mut sections),
            SectionCredential::Blank
        ));
        assert!(matches!(
            SectionRole::Card(CardFieldRole::Cvv).credential(&mut sections),
            SectionCredential::Unsupported
        ));
        Ok(())
    }

    #[test]
    fn section_metadata_preserves_positions_and_only_counts_exclusions() -> serde_json::Result<()> {
        let sections: Vec<OnePasswordSection> = serde_json::from_str(
            r#"[{"name":" details ","fields":[
            {"title":"username","value":"first"},
            {"title":"number","value":null},
            {"title":"blank","value":" "},
            {"title":"null","value":null},
            {"title":"array","value":[]},
            {"value":" one "},
            {"id":"second","value":42}
        ]}]"#,
        )?;
        let result = MetadataPolicy::OmitCredentials.collect(sections);
        assert_eq!(result.omitted_credentials, 2.into());
        assert_eq!(result.excluded.blank, 1.into());
        assert_eq!(result.excluded.null, 1.into());
        assert_eq!(result.excluded.textless_array, 1.into());
        assert!(
            result.entries
                == [
                    ImportMetadataEntry {
                        key: "details.field[6]".to_owned().into(),
                        value: " one ".to_owned().into()
                    },
                    ImportMetadataEntry {
                        key: "details.second".to_owned().into(),
                        value: "42".to_owned().into()
                    },
                ]
        );
        Ok(())
    }

    #[test]
    fn secure_note_metadata_includes_credential_labels() -> serde_json::Result<()> {
        let sections: Vec<OnePasswordSection> = serde_json::from_str(
            r#"[{"fields":[
            {"title":"Password","value":" original "},
            {"title":"cvc","value":123}
        ]}]"#,
        )?;
        let result = MetadataPolicy::AllFields.collect(sections);
        assert_eq!(result.omitted_credentials, 0.into());
        assert!(
            result.entries
                == [
                    ImportMetadataEntry {
                        key: "Password".to_owned().into(),
                        value: " original ".to_owned().into()
                    },
                    ImportMetadataEntry {
                        key: "cvc".to_owned().into(),
                        value: "123".to_owned().into()
                    },
                ]
        );
        Ok(())
    }
}
