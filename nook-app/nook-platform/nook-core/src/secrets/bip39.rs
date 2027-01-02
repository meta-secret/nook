//! BIP-39 mnemonic validation (word membership + checksum).

use crate::SeedPhraseSecret;

use super::secret_payload::SeedPhraseError;
use bip39::{Language, Mnemonic};

/// A supported BIP-39 mnemonic word count inferred from normalized input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bip39MnemonicWordCount {
    Twelve,
    TwentyFour,
}

impl TryFrom<&str> for Bip39MnemonicWordCount {
    type Error = UnsupportedMnemonicWordCount;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        match text.split_whitespace().count() {
            12 => Ok(Self::Twelve),
            24 => Ok(Self::TwentyFour),
            _ => Err(UnsupportedMnemonicWordCount),
        }
    }
}

/// Maximum number of matching BIP-39 word suggestions to return.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bip39WordSuggestionLimit(usize);

impl Bip39WordSuggestionLimit {
    fn suggestions(self, prefix: &str) -> Vec<&'static str> {
        let Self(limit) = self;
        let needle = zeroize::Zeroizing::new(prefix.trim().to_lowercase());
        match needle.len() {
            0 => Vec::new(),
            _ => Language::English
                .words_by_prefix_iter(&needle)
                .take(limit)
                .collect(),
        }
    }
}

impl From<usize> for Bip39WordSuggestionLimit {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bip39WordSequenceExpectedCount(usize);

impl From<usize> for Bip39WordSequenceExpectedCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

/// Named values required by `SeedPhraseSecret::suggest_bip39_words`.
#[derive(Clone, Copy)]
pub struct Bip39WordSuggestions<'a> {
    pub prefix: &'a str,
    pub limit: Bip39WordSuggestionLimit,
}

/// Named values required by `SeedPhraseSecret::is_bip39_word_sequence_valid`.
#[derive(Clone, Copy)]
pub struct Bip39WordSequence<'a> {
    pub text: &'a str,
    pub expected_word_count: Bip39WordSequenceExpectedCount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("mnemonic word count is unsupported")]
pub struct UnsupportedMnemonicWordCount;

impl SeedPhraseSecret {
    pub fn validate_bip39_mnemonic(mnemonic: &str) -> Result<(), SeedPhraseError> {
        match mnemonic.trim() {
            "" => Err(SeedPhraseError::Empty),
            normalized => Mnemonic::parse_in_normalized(Language::English, normalized)
                .map(|_| ())
                .map_err(SeedPhraseError::Invalid),
        }
    }
}

impl SeedPhraseSecret {
    #[must_use]
    pub fn bip39_english_wordlist() -> Vec<&'static str> {
        Language::English.word_list().to_vec()
    }
}

impl SeedPhraseSecret {
    #[must_use]
    pub fn is_known_bip39_word(word: &str) -> bool {
        let normalized = zeroize::Zeroizing::new(word.trim().to_lowercase());
        if normalized.is_empty() {
            return false;
        }
        Language::English.find_word(&normalized).is_some()
    }
}

impl SeedPhraseSecret {
    #[must_use]
    pub fn suggest_bip39_words(request: Bip39WordSuggestions<'_>) -> Vec<&'static str> {
        request.limit.suggestions(request.prefix)
    }
}

impl SeedPhraseSecret {
    #[must_use]
    pub fn is_bip39_word_sequence_valid(request: Bip39WordSequence<'_>) -> bool {
        let Bip39WordSequence {
            text,
            expected_word_count,
        } = request;
        let words = zeroize::Zeroizing::new(SeedPhraseSecret::parse_bip39_words(text));
        Bip39WordSequenceExpectedCount::from(words.len()) == expected_word_count
            && words
                .iter()
                .all(|word| SeedPhraseSecret::is_known_bip39_word(word))
    }
}

impl SeedPhraseSecret {
    #[must_use]
    pub fn parse_bip39_words(text: &str) -> Vec<String> {
        text.split_whitespace()
            .map(str::trim)
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    }
}

impl SeedPhraseSecret {
    #[must_use]
    pub fn join_bip39_words(words: &[String]) -> String {
        zeroize::Zeroizing::new(
            words
                .iter()
                .map(|word| word.trim().to_lowercase())
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>(),
        )
        .join(" ")
    }
}

impl TryFrom<SeedPhraseSecret> for crate::SecretValue {
    type Error = SeedPhraseError;

    fn try_from(value: SeedPhraseSecret) -> Result<Self, Self::Error> {
        SeedPhraseSecret::validate_bip39_mnemonic(&value.seed)?;
        Ok(Self::SeedPhrase(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SecretPayloadError, SecretType, SecretValue};
    use bip39::{Error as MnemonicError, Mnemonic};
    use std::error::Error;

    const VALID_12: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

    #[test]
    fn accepts_standard_bip39_test_vectors() -> anyhow::Result<()> {
        assert!(SeedPhraseSecret::validate_bip39_mnemonic(VALID_12).is_ok());
        let mnemonic_24 = Mnemonic::from_entropy(&[0u8; 32])?;
        assert!(SeedPhraseSecret::validate_bip39_mnemonic(&mnemonic_24.to_string()).is_ok());
        Ok(())
    }

    #[test]
    fn mnemonic_ingress_distinguishes_blank_unknown_and_short_input() {
        assert!(matches!(
            SeedPhraseSecret::validate_bip39_mnemonic("   "),
            Err(SeedPhraseError::Empty)
        ));
        assert!(matches!(
            SeedPhraseSecret::validate_bip39_mnemonic("abandon abandon abandon"),
            Err(SeedPhraseError::Invalid(MnemonicError::BadWordCount(3)))
        ));
        assert!(matches!(
            SeedPhraseSecret::validate_bip39_mnemonic(&"notaword ".repeat(12)),
            Err(SeedPhraseError::Invalid(MnemonicError::UnknownWord(0)))
        ));
    }

    #[test]
    fn seed_payload_keeps_mnemonic_errors_but_redacts_yaml() {
        let Err(malformed) = SecretValue::from_yaml_str(SecretType::SeedPhrase, "private-input")
        else {
            panic!("expected malformed seed payload");
        };
        assert!(matches!(
            malformed,
            SecretPayloadError::InvalidSeedPhrase(SeedPhraseError::Yaml(_))
        ));
        assert!(!format!("{malformed:?} {malformed}").contains("private-input"));

        let Err(invalid) =
            SecretValue::from_yaml_str(SecretType::SeedPhrase, "name: safe\nseed: private-input")
        else {
            panic!("expected mnemonic rejection");
        };
        let source = invalid.source().and_then(Error::source);
        assert_eq!(
            source.and_then(|cause| cause.downcast_ref::<MnemonicError>()),
            Some(&MnemonicError::BadWordCount(1))
        );
        assert!(!format!("{invalid:?} {invalid}").contains("private-input"));
    }

    #[test]
    fn rejects_valid_words_with_bad_checksum() {
        assert!(
            SeedPhraseSecret::validate_bip39_mnemonic(
                "able able able able able able able able able able able able"
            )
            .is_err()
        );
    }

    #[test]
    fn suggests_words_by_prefix() {
        let words = SeedPhraseSecret::bip39_english_wordlist();
        assert_eq!(words.len(), 2048);
        assert_eq!(words.first().copied(), Some("abandon"));
        assert_eq!(words.last().copied(), Some("zoo"));
        assert_eq!(
            SeedPhraseSecret::suggest_bip39_words(Bip39WordSuggestions {
                prefix: "ab",
                limit: 4.into()
            }),
            vec!["abandon", "ability", "able", "about"]
        );
        assert_eq!(
            SeedPhraseSecret::suggest_bip39_words(Bip39WordSuggestions {
                prefix: "zoo",
                limit: 8.into()
            }),
            vec!["zoo"]
        );
        assert!(
            SeedPhraseSecret::suggest_bip39_words(Bip39WordSuggestions {
                prefix: "missing",
                limit: 8.into()
            })
            .is_empty()
        );
    }

    #[test]
    fn validates_word_sequence_membership_without_checksum() {
        assert!(SeedPhraseSecret::is_bip39_word_sequence_valid(
            Bip39WordSequence {
                text: "abandon ability able about above absent absorb abstract absurd abuse access accident",
                expected_word_count: 12.into()
            }
        ));
        assert!(!SeedPhraseSecret::is_bip39_word_sequence_valid(
            Bip39WordSequence {
                text: "abandon notaword",
                expected_word_count: 12.into()
            }
        ));
        assert!(!SeedPhraseSecret::is_bip39_word_sequence_valid(
            Bip39WordSequence {
                text: "abandon ability",
                expected_word_count: 12.into()
            }
        ));
    }

    #[test]
    fn normalizes_and_joins_mnemonic_words() {
        assert_eq!(
            SeedPhraseSecret::parse_bip39_words("  Abandon   ability\nable "),
            vec!["abandon", "ability", "able"]
        );
        assert_eq!(
            SeedPhraseSecret::join_bip39_words(&[
                " abandon ".to_owned(),
                "ABILITY".to_owned(),
                String::new(),
                "able".to_owned(),
            ]),
            "abandon ability able"
        );
    }

    #[test]
    fn infers_supported_mnemonic_lengths() -> anyhow::Result<()> {
        let twelve_word_length = Bip39MnemonicWordCount::try_from(
            "abandon ability able about above absent absorb abstract absurd abuse access accident",
        )?;
        assert_eq!(twelve_word_length, Bip39MnemonicWordCount::Twelve);
        let twenty_four_word_length = Bip39MnemonicWordCount::try_from(
            "abandon ability able about above absent absorb abstract absurd abuse access accident \
             account accuse achieve acid acoustic acquire across act action actor actress actual",
        )?;
        assert_eq!(twenty_four_word_length, Bip39MnemonicWordCount::TwentyFour);
        assert_eq!(
            Bip39MnemonicWordCount::try_from("abandon ability"),
            Err(super::UnsupportedMnemonicWordCount)
        );
        Ok(())
    }
}
