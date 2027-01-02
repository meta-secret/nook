//! Custom fields are optional metadata. A bad field does not reject its item.
use crate::secrets::import_support::{
    ExcludedFieldCount, ImportFieldPosition, ImportMetadataEntry, ImportMetadataKey, ImportText,
};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Number;
use strum::ParseError;

#[derive(strum::EnumString)]
#[strum(serialize_all = "lowercase")]
enum FieldKind {
    Totp,
    Timestamp,
    Text,
    Hidden,
}

#[derive(Default, Deserialize)]
#[serde(from = "String")]
enum ProtonPassFieldKind {
    Known(FieldKind),
    #[default]
    Unsupported,
}

impl From<String> for ProtonPassFieldKind {
    fn from(value: String) -> Self {
        match value.parse() {
            Ok(kind) => Self::Known(kind),
            Err(ParseError::VariantNotFound) => Self::Unsupported,
        }
    }
}

#[derive(Default, Deserialize, zeroize::ZeroizeOnDrop)]
#[serde(transparent)]
struct FieldLabel(String);

impl FieldLabel {
    fn key(&self, position: ImportFieldPosition) -> ImportMetadataKey {
        let Self(label) = self;
        match label.trim() {
            "" => position.numbered_key(),
            name => ["field.", name].concat().into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProtonPassField {
    #[serde(default)]
    field_name: FieldLabel,
    #[serde(rename = "type", default)]
    field_type: ProtonPassFieldKind,
    #[serde(default)]
    data: ProtonPassFieldContent,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ProtonPassFieldContent {
    // Serde accepts positional sequences for structs. Only JSON objects are fields.
    Array(Vec<IgnoredAny>),
    Object(ProtonPassFieldData),
    Unsupported(IgnoredAny),
}

impl Default for ProtonPassFieldContent {
    fn default() -> Self {
        Self::Unsupported(IgnoredAny)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProtonPassFieldData {
    #[serde(default)]
    content: ProtonPassFieldScalar,
    #[serde(default)]
    totp_uri: ProtonPassFieldScalar,
    #[serde(default)]
    timestamp: ProtonPassFieldScalar,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ProtonPassFieldScalar {
    Text(ImportText),
    Number(Number),
    Unsupported(IgnoredAny),
}

impl Default for ProtonPassFieldScalar {
    fn default() -> Self {
        Self::Unsupported(IgnoredAny)
    }
}

enum ProtonFieldDecision {
    Include(ImportMetadataEntry),
    UnsupportedKind,
    InvalidShape,
    UnsupportedValue,
    Blank,
}

impl ProtonPassField {
    fn decision(self, position: ImportFieldPosition) -> ProtonFieldDecision {
        let ProtonPassFieldKind::Known(kind) = self.field_type else {
            return ProtonFieldDecision::UnsupportedKind;
        };
        let data = match self.data {
            ProtonPassFieldContent::Object(data) => data,
            ProtonPassFieldContent::Array(_elements) => return ProtonFieldDecision::InvalidShape,
            ProtonPassFieldContent::Unsupported(_scalar) => {
                return ProtonFieldDecision::InvalidShape;
            }
        };
        let scalar = match kind {
            FieldKind::Totp => data.totp_uri,
            FieldKind::Timestamp => data.timestamp,
            FieldKind::Text | FieldKind::Hidden => data.content,
        };
        let text = match scalar {
            ProtonPassFieldScalar::Text(text) => text,
            ProtonPassFieldScalar::Number(number) => ImportText::from(number.to_string()),
            ProtonPassFieldScalar::Unsupported(_) => return ProtonFieldDecision::UnsupportedValue,
        };
        match text {
            ImportText::Present(value) => ProtonFieldDecision::Include(ImportMetadataEntry {
                key: self.field_name.key(position),
                value: ImportText::Present(value),
            }),
            ImportText::Blank => ProtonFieldDecision::Blank,
        }
    }
}

/// Even fields excluded from the notes indicate an associated login in the export.
pub(super) enum FieldAdmission {
    NoFields,
    ExcludedOnly,
    Included,
}

impl From<&ExtraFieldMetadata> for FieldAdmission {
    fn from(metadata: &ExtraFieldMetadata) -> Self {
        let zero = ExcludedFieldCount::default();
        match metadata.entries.as_slice() {
            [_, ..] => Self::Included,
            [] if metadata.unsupported_kind == zero
                && metadata.invalid_shape == zero
                && metadata.unsupported_value == zero
                && metadata.blank == zero =>
            {
                Self::NoFields
            }
            [] => Self::ExcludedOnly,
        }
    }
}

/// Admission precedes the login decision. Only included entries become notes.
#[derive(Default, Deserialize)]
#[serde(from = "Vec<ProtonPassField>")]
pub(super) struct ExtraFieldMetadata {
    pub(super) entries: Vec<ImportMetadataEntry>,
    unsupported_kind: ExcludedFieldCount,
    invalid_shape: ExcludedFieldCount,
    unsupported_value: ExcludedFieldCount,
    blank: ExcludedFieldCount,
}

impl From<Vec<ProtonPassField>> for ExtraFieldMetadata {
    fn from(fields: Vec<ProtonPassField>) -> Self {
        let mut selected = Self::default();
        for (index, field) in fields.into_iter().enumerate() {
            match field.decision(index.into()) {
                ProtonFieldDecision::Include(entry) => selected.entries.push(entry),
                ProtonFieldDecision::UnsupportedKind => {
                    selected.unsupported_kind = selected.unsupported_kind.including_one();
                }
                ProtonFieldDecision::InvalidShape => {
                    selected.invalid_shape = selected.invalid_shape.including_one();
                }
                ProtonFieldDecision::UnsupportedValue => {
                    selected.unsupported_value = selected.unsupported_value.including_one();
                }
                ProtonFieldDecision::Blank => selected.blank = selected.blank.including_one(),
            }
        }
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::{ExtraFieldMetadata, FieldAdmission, ProtonFieldDecision, ProtonPassField};
    use crate::secrets::import_support::{ImportFieldPosition, ImportMetadataEntry};

    #[test]
    fn custom_fields_decode_the_selected_member_and_preserve_exact_text() -> serde_json::Result<()>
    {
        let fields: Vec<ProtonPassField> = serde_json::from_str(
            r#"[
            {"type":"hidden","data":{"content":"  secret  "}},
            {"type":"totp","data":{"content":"ignored","totpUri":"otp"}},
            {"type":"timestamp","data":{"content":"ignored","timestamp":123}},
            {"fieldName":" name ","type":"text","data":{"content":" name ","timestamp":456}},
            {"type":"text","data":{"content":42}}
        ]"#,
        )?;
        let selected = ExtraFieldMetadata::from(fields);
        assert!(
            selected.entries
                == [
                    ImportMetadataEntry {
                        key: "field[1]".to_owned().into(),
                        value: "  secret  ".to_owned().into()
                    },
                    ImportMetadataEntry {
                        key: "field[2]".to_owned().into(),
                        value: "otp".to_owned().into()
                    },
                    ImportMetadataEntry {
                        key: "field[3]".to_owned().into(),
                        value: "123".to_owned().into()
                    },
                    ImportMetadataEntry {
                        key: "field.name".to_owned().into(),
                        value: " name ".to_owned().into()
                    },
                    ImportMetadataEntry {
                        key: "field[5]".to_owned().into(),
                        value: "42".to_owned().into()
                    },
                ]
        );
        Ok(())
    }

    #[test]
    fn custom_field_exclusions_preserve_kind_shape_value_and_blank() -> serde_json::Result<()> {
        let position = ImportFieldPosition::from(0);
        for json in [
            r#"{"type":"unknown","data":{"content":"secret"}}"#,
            r#"{"type":"Text","data":null}"#,
            r#"{"data":{"content":"missing kind"}}"#,
        ] {
            let field: ProtonPassField = serde_json::from_str(json)?;
            assert!(matches!(
                field.decision(position),
                ProtonFieldDecision::UnsupportedKind
            ));
        }
        for json in [
            r#"{"type":"text","data":null}"#,
            r#"{"type":"text","data":42}"#,
            r#"{"type":"text","data":true}"#,
            r#"{"type":"text","data":"ignored"}"#,
            r#"{"type":"text","data":[]}"#,
            r#"{"type":"text","data":["not an object"]}"#,
            r#"{"type":"text"}"#,
        ] {
            let field: ProtonPassField = serde_json::from_str(json)?;
            assert!(matches!(
                field.decision(position),
                ProtonFieldDecision::InvalidShape
            ));
        }
        for json in [
            r#"{"type":"text","data":{"content":false}}"#,
            r#"{"type":"hidden","data":{"content":[]}}"#,
            r#"{"type":"totp","data":{"content":"ignored"}}"#,
            r#"{"type":"timestamp","data":{"timestamp":{},"content":5}}"#,
        ] {
            let field: ProtonPassField = serde_json::from_str(json)?;
            assert!(matches!(
                field.decision(position),
                ProtonFieldDecision::UnsupportedValue
            ));
        }
        let blank: ProtonPassField =
            serde_json::from_str(r#"{"type":"text","data":{"content":" "}}"#)?;
        assert!(matches!(
            blank.decision(position),
            ProtonFieldDecision::Blank
        ));
        Ok(())
    }

    #[test]
    fn custom_field_counts_leave_original_field_positions_intact() -> serde_json::Result<()> {
        let empty: ExtraFieldMetadata = serde_json::from_str("[]")?;
        assert!(matches!(
            FieldAdmission::from(&empty),
            FieldAdmission::NoFields
        ));
        for json in [
            r#"[{"type":"unknown"}]"#,
            r#"[{"type":"text","data":[1]}]"#,
            r#"[{"type":"text","data":{"content":false}}]"#,
            r#"[{"type":"totp","data":{"totpUri":" "}}]"#,
        ] {
            let excluded: ExtraFieldMetadata = serde_json::from_str(json)?;
            assert!(matches!(
                FieldAdmission::from(&excluded),
                FieldAdmission::ExcludedOnly
            ));
        }
        let fields: Vec<ProtonPassField> = serde_json::from_str(
            r#"[
            {"type":"unknown","data":{"content":"ignored"}},
            {"type":"text","data":null},
            {"type":"text","data":{"content":false}},
            {"type":"totp","data":{"totpUri":" "}},
            {"type":"hidden","data":{"content":"kept"}}
        ]"#,
        )?;
        let selected = ExtraFieldMetadata::from(fields);
        assert!(matches!(
            FieldAdmission::from(&selected),
            FieldAdmission::Included
        ));
        assert_eq!(selected.unsupported_kind, 1.into());
        assert_eq!(selected.invalid_shape, 1.into());
        assert_eq!(selected.unsupported_value, 1.into());
        assert_eq!(selected.blank, 1.into());
        assert!(
            selected.entries
                == [ImportMetadataEntry {
                    key: "field[5]".to_owned().into(),
                    value: "kept".to_owned().into()
                },]
        );
        Ok(())
    }
}
