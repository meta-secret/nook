//! Borrowed authentication text and its lexical matching vocabulary.
mod one_time_code_progression;

#[derive(serde::Serialize, derive_more::From, PartialEq, Eq)]
#[serde(transparent)]
pub struct AuthenticationControlText<'a> {
    value: &'a str,
}

/// The requested identity phrase found by lexical whole-word matching.
#[derive(PartialEq, Eq)]
pub(super) enum AuthenticationIdentityPhraseEvidence<'a> {
    Found(AuthenticationControlText<'a>),
    Absent,
}
impl AuthenticationControlText<'_> {
    pub(super) fn identity_phrase_evidence<'a>(
        &self,
        phrases: &[&'a str],
    ) -> AuthenticationIdentityPhraseEvidence<'a> {
        match phrases
            .iter()
            .find(|phrase| self.contains_word_phrase(phrase))
        {
            Some(phrase) => AuthenticationIdentityPhraseEvidence::Found(
                AuthenticationControlText::from(*phrase),
            ),
            None => AuthenticationIdentityPhraseEvidence::Absent,
        }
    }
    #[must_use]
    pub fn expand_identity_text(&self) -> String {
        let value = self.value;
        let mut with_breaks = String::with_capacity(value.len() * 2);
        let mut previous: Option<char> = None;
        for current in value.chars() {
            if let Some(prev) = previous {
                let needs_break = (prev.is_ascii_lowercase() && current.is_ascii_uppercase())
                    || (prev.is_ascii_alphabetic() && current.is_ascii_digit())
                    || (prev.is_ascii_digit() && current.is_ascii_alphabetic());
                if needs_break {
                    with_breaks.push(' ');
                }
            }
            if matches!(current, '_' | '-' | '.' | '/' | '#') {
                with_breaks.push(' ');
            } else {
                with_breaks.push(current);
            }
            previous = Some(current);
        }
        with_breaks
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase()
    }
    pub(crate) fn contains_any_word(&self, needles: &[&str]) -> bool {
        self.identity_phrase_evidence(needles) != AuthenticationIdentityPhraseEvidence::Absent
    }
    pub(crate) fn contains_word_phrase(&self, phrase: &str) -> bool {
        let haystack = self.value;
        for (start, _) in haystack.match_indices(phrase) {
            let end = start + phrase.len();
            let before_ok = start == 0
                || !haystack
                    .as_bytes()
                    .get(start - 1)
                    .copied()
                    .is_some_and(Self::is_word_byte);
            let after_ok = end >= haystack.len()
                || !haystack
                    .as_bytes()
                    .get(end)
                    .copied()
                    .is_some_and(Self::is_word_byte);
            if before_ok && after_ok {
                return true;
            }
        }
        false
    }
    const fn is_word_byte(byte: u8) -> bool {
        byte.is_ascii_alphanumeric() || byte == b'_'
    }
}

#[cfg(test)]
impl AuthenticationControlText<'_> {
    pub(super) fn assert_contains_label(&self, labels: &[AuthenticationControlText<'_>]) {
        assert!(
            labels
                .iter()
                .any(|label| self.contains_word_phrase(label.value))
        );
    }

    pub(super) fn assert_contains_instruction(
        &self,
        instructions: &[AuthenticationControlText<'_>],
    ) {
        assert!(
            instructions
                .iter()
                .any(|instruction| self.value.contains(instruction.value))
        );
    }
}
