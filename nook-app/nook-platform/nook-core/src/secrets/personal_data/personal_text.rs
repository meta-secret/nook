//! Shared single-line text normalization for personal-data fields.

use crate::ValidationError;

/// Admission distinguishes a blank field from a present, single-line value.
/// Keep the actual text on the original form until the whole payload is accepted.
pub(super) enum PersonalText {
    Empty,
    Present,
}

impl TryFrom<&str> for PersonalText {
    type Error = ValidationError;

    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        match raw.trim() {
            "" => Ok(Self::Empty),
            text if text.chars().any(char::is_control) => {
                Err(ValidationError::PersonalDataTextInvalid)
            }
            _ => Ok(Self::Present),
        }
    }
}

impl PersonalText {
    pub(super) fn require(self, missing: ValidationError) -> Result<(), ValidationError> {
        match self {
            Self::Empty => Err(missing),
            Self::Present => Ok(()),
        }
    }
}

/// Trimmed, non-blank text parts joined by one separator
/// (`Ada Augusta Lovelace`, `Flat 3, Building B`).
pub(crate) struct PresentParts<'a> {
    pub(crate) parts: &'a [&'a str],
    pub(crate) separator: &'a str,
}

impl PresentParts<'_> {
    pub(crate) fn joined(&self) -> String {
        self.parts
            .iter()
            .map(|part| part.trim())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(self.separator)
    }
}

#[cfg(test)]
mod tests {
    use super::{PersonalText, PresentParts};
    use crate::ValidationError;

    #[test]
    fn rejects_embedded_control_characters() {
        for raw in ["Ada\nLovelace", "Ada\u{0}", "\u{7}bell", "tab\there"] {
            assert!(matches!(
                PersonalText::try_from(raw),
                Err(ValidationError::PersonalDataTextInvalid)
            ));
        }
    }

    #[test]
    fn present_parts_skip_blank_parts_and_use_the_separator() {
        assert_eq!(
            PresentParts {
                parts: &["Ada", "", " Lovelace "],
                separator: " ",
            }
            .joined(),
            "Ada Lovelace"
        );
        assert_eq!(
            PresentParts {
                parts: &[" Flat 3 ", "", "Building B"],
                separator: ", ",
            }
            .joined(),
            "Flat 3, Building B"
        );
        assert_eq!(
            PresentParts {
                parts: &["", " "],
                separator: " ",
            }
            .joined(),
            ""
        );
    }
}
