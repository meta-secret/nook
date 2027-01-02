//! `1PUX` values are untagged and can contain arbitrary nested JSON.
use crate::secrets::import_support::{ExcludedFieldCount, ImportText, NonBlankImportText};
use serde_json::{Map, Value};
use strum::IntoEnumIterator;

#[derive(PartialEq, Eq)]
pub(super) enum OnePasswordValue {
    Text(NonBlankImportText),
    Blank,
    Null,
    Array(ArraySelection),
}

impl From<ImportText> for OnePasswordValue {
    fn from(value: ImportText) -> Self {
        match value {
            ImportText::Present(text) => Self::Text(text),
            ImportText::Blank => Self::Blank,
        }
    }
}

impl From<&mut Value> for OnePasswordValue {
    fn from(raw: &mut Value) -> Self {
        match raw {
            Value::Null => Self::Null,
            Value::String(text) => ImportText::take_nonblank(text).into(),
            Value::Bool(value) => ImportText::from(value.to_string()).into(),
            Value::Number(value) => ImportText::from(value.to_string()).into(),
            Value::Array(values) => Self::Array(values.iter_mut().map(Self::from).collect()),
            Value::Object(fields) => match WrapperSelection::from(fields) {
                WrapperSelection::Selected(text) => Self::Text(text),
                // Both opaque objects and exhausted wrappers keep the original JSON.
                WrapperSelection::NoKnownKey | WrapperSelection::AllExcluded(_) => {
                    ImportText::from(raw.to_string()).into()
                }
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(super) enum ExportFieldExclusion {
    #[error("blank field")]
    Blank,
    #[error("null field")]
    Null,
    #[error("array without text")]
    TextlessArray(ExclusionCounts),
}

impl TryFrom<OnePasswordValue> for NonBlankImportText {
    type Error = ExportFieldExclusion;

    fn try_from(value: OnePasswordValue) -> Result<Self, Self::Error> {
        match value {
            OnePasswordValue::Text(text)
            | OnePasswordValue::Array(ArraySelection::Joined { text, .. }) => Ok(text),
            OnePasswordValue::Blank => Err(ExportFieldExclusion::Blank),
            OnePasswordValue::Null => Err(ExportFieldExclusion::Null),
            OnePasswordValue::Array(ArraySelection::NoText(counts)) => {
                Err(ExportFieldExclusion::TextlessArray(counts))
            }
        }
    }
}

/// Count direct children. A textless nested array is one excluded member.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct ExclusionCounts {
    pub(super) blank: ExcludedFieldCount,
    pub(super) null: ExcludedFieldCount,
    pub(super) textless_array: ExcludedFieldCount,
}

impl ExclusionCounts {
    #[must_use]
    pub(super) fn including(mut self, reason: ExportFieldExclusion) -> Self {
        match reason {
            ExportFieldExclusion::Blank => self.blank = self.blank.including_one(),
            ExportFieldExclusion::Null => self.null = self.null.including_one(),
            ExportFieldExclusion::TextlessArray(_) => {
                self.textless_array = self.textless_array.including_one();
            }
        }
        self
    }
}

#[derive(PartialEq, Eq)]
pub(super) enum ArraySelection {
    Joined {
        text: NonBlankImportText,
        excluded: ExclusionCounts,
    },
    NoText(ExclusionCounts),
}

impl FromIterator<OnePasswordValue> for ArraySelection {
    fn from_iter<I: IntoIterator<Item = OnePasswordValue>>(values: I) -> Self {
        let mut excluded = ExclusionCounts::default();
        let mut fragments = Vec::new();
        for value in values {
            match NonBlankImportText::try_from(value) {
                Ok(next) => fragments.push(next),
                Err(reason) => excluded = excluded.including(reason),
            }
        }
        let mut fragments = fragments.into_iter();
        let Some(first) = fragments.next() else {
            return Self::NoText(excluded);
        };
        Self::Joined {
            text: first.join(fragments.as_slice()),
            excluded,
        }
    }
}

/// Declaration order is `1PUX` wrapper precedence, independent of JSON key order.
#[derive(strum::EnumIter)]
enum WrapperKey {
    Concealed,
    String,
    Email,
    Url,
    Totp,
    OneTimePassword,
    Phone,
    Date,
    MonthYear,
    Menu,
    Reference,
    Address,
    CreditCardNumber,
}

#[derive(PartialEq, Eq)]
enum WrapperSelection {
    Selected(NonBlankImportText),
    NoKnownKey,
    AllExcluded(ExclusionCounts),
}

impl From<&mut Map<String, Value>> for WrapperSelection {
    fn from(fields: &mut Map<String, Value>) -> Self {
        let mut excluded = ExclusionCounts::default();
        for key in WrapperKey::iter() {
            let name = match key {
                WrapperKey::Concealed => "concealed",
                WrapperKey::String => "string",
                WrapperKey::Email => "email",
                WrapperKey::Url => "url",
                WrapperKey::Totp => "totp",
                WrapperKey::OneTimePassword => "oneTimePassword",
                WrapperKey::Phone => "phone",
                WrapperKey::Date => "date",
                WrapperKey::MonthYear => "monthYear",
                WrapperKey::Menu => "menu",
                WrapperKey::Reference => "reference",
                WrapperKey::Address => "address",
                WrapperKey::CreditCardNumber => "creditCardNumber",
            };
            let Some(value) = fields.get_mut(name) else {
                continue;
            };
            match NonBlankImportText::try_from(OnePasswordValue::from(value)) {
                Ok(text) => return Self::Selected(text),
                Err(reason) => excluded = excluded.including(reason),
            }
        }
        match excluded {
            counts if counts == ExclusionCounts::default() => Self::NoKnownKey,
            counts => Self::AllExcluded(counts),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ArraySelection, ExclusionCounts, OnePasswordValue, WrapperSelection};
    use crate::secrets::import_support::ImportText;
    use serde_json::Value;

    #[test]
    fn blank_null_and_textless_arrays_retain_their_own_dispositions() -> serde_json::Result<()> {
        let mut null = Value::Null;
        assert!(matches!(
            OnePasswordValue::from(&mut null),
            OnePasswordValue::Null
        ));
        assert!(matches!(
            OnePasswordValue::from(&mut Value::from("  ")),
            OnePasswordValue::Blank
        ));
        let mut empty: Value = serde_json::from_str("[]")?;
        assert!(
            OnePasswordValue::from(&mut empty)
                == OnePasswordValue::Array(ArraySelection::NoText(ExclusionCounts::default()))
        );
        let mut excluded: Value = serde_json::from_str(r#"[null," ",[]]"#)?;
        assert!(
            OnePasswordValue::from(&mut excluded)
                == OnePasswordValue::Array(ArraySelection::NoText(ExclusionCounts {
                    null: 1.into(),
                    blank: 1.into(),
                    textless_array: 1.into(),
                }))
        );
        Ok(())
    }

    #[test]
    fn array_keeps_order_and_exact_text_and_counts_skips() -> anyhow::Result<()> {
        let mut input: Value =
            serde_json::from_str(r#"[null," ",false,7,{"email":"alice"},["  bob  ",true]]"#)?;
        let OnePasswordValue::Array(ArraySelection::Joined { text, excluded }) =
            OnePasswordValue::from(&mut input)
        else {
            anyhow::bail!("expected joined values")
        };
        assert!(
            ImportText::Present(text)
                == ImportText::from("false, 7, alice,   bob  , true".to_owned())
        );
        assert_eq!(
            excluded,
            ExclusionCounts {
                null: 1.into(),
                blank: 1.into(),
                textless_array: 0.into(),
            }
        );
        Ok(())
    }

    #[test]
    fn multibyte_arrays_keep_long_fragments_and_exact_separators() -> anyhow::Result<()> {
        let long = "é🔑".repeat(128);
        let mut array = serde_json::json!(["a", null, [" 漢字 ", long], " "]);
        let OnePasswordValue::Array(ArraySelection::Joined { text, excluded }) =
            OnePasswordValue::from(&mut array)
        else {
            anyhow::bail!("expected joined fragments")
        };
        assert!(ImportText::Present(text) == ImportText::from(format!("a,  漢字 , {long}")));
        assert_eq!(
            excluded,
            ExclusionCounts {
                blank: 1.into(),
                null: 1.into(),
                textless_array: 0.into(),
            }
        );
        Ok(())
    }

    #[test]
    fn wrapper_priority_skips_only_excluded_members() -> serde_json::Result<()> {
        let mut input: Value =
            serde_json::from_str(r#"{"string":"second","concealed":"  first  "}"#)?;
        assert!(
            OnePasswordValue::from(&mut input)
                == OnePasswordValue::from(ImportText::from("  first  ".to_owned()))
        );
        let mut skipped: Value =
            serde_json::from_str(r#"{"concealed":" ","string":"second","email":"third"}"#)?;
        assert!(
            OnePasswordValue::from(&mut skipped)
                == OnePasswordValue::from(ImportText::from("second".to_owned()))
        );
        Ok(())
    }

    #[test]
    fn unknown_and_exhausted_wrappers_are_distinct_before_opaque_rendering() -> anyhow::Result<()> {
        let mut unknown: Value = serde_json::from_str(r#"{"unknown":"value"}"#)?;
        let Value::Object(fields) = &mut unknown else {
            anyhow::bail!("expected object")
        };
        assert!(matches!(
            WrapperSelection::from(fields),
            WrapperSelection::NoKnownKey
        ));
        assert!(
            OnePasswordValue::from(&mut unknown)
                == OnePasswordValue::from(ImportText::from(r#"{"unknown":"value"}"#.to_owned()))
        );

        let mut exhausted: Value =
            serde_json::from_str(r#"{"concealed":" ","email":null,"string":[]}"#)?;
        let Value::Object(fields) = &mut exhausted else {
            anyhow::bail!("expected object")
        };
        assert!(
            WrapperSelection::from(fields)
                == WrapperSelection::AllExcluded(ExclusionCounts {
                    null: 1.into(),
                    blank: 1.into(),
                    textless_array: 1.into(),
                })
        );
        assert!(
            OnePasswordValue::from(&mut exhausted)
                == OnePasswordValue::from(ImportText::from(
                    r#"{"concealed":" ","email":null,"string":[]}"#.to_owned()
                ))
        );
        Ok(())
    }
}
