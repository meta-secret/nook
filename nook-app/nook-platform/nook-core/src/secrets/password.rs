#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use serde::{Deserialize, Serialize, Serializer};
use std::{cmp::Ordering, mem};
use tsify::Tsify;
use zeroize::Zeroizing;

use crate::PasswordCharacterCount;
use crate::errors::{PasswordError, PasswordResult};
use wasm_bindgen::prelude::wasm_bindgen;

pub const MIN_PASSWORD_LENGTH: PasswordCharacterCount = PasswordCharacterCount::RECOMMENDED_MINIMUM;
pub const MAX_PASSWORD_LENGTH: PasswordCharacterCount = PasswordCharacterCount::GENERATOR_MAXIMUM;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PasswordGenerationOptions {
    #[tsify(type = "number")]
    pub length: PasswordCharacterCount,
    #[tsify(type = "boolean")]
    pub lowercase: PasswordCharacterSet,
    #[tsify(type = "boolean")]
    pub uppercase: PasswordCharacterSet,
    #[tsify(type = "boolean")]
    pub numbers: PasswordCharacterSet,
    #[tsify(type = "boolean")]
    pub symbols: PasswordCharacterSet,
}

/// Whether a named password alphabet participates in generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(from = "bool", into = "bool")]
pub enum PasswordCharacterSet {
    Included,
    Excluded,
}

impl From<bool> for PasswordCharacterSet {
    fn from(included: bool) -> Self {
        if included {
            Self::Included
        } else {
            Self::Excluded
        }
    }
}
impl From<PasswordCharacterSet> for bool {
    fn from(selection: PasswordCharacterSet) -> Self {
        matches!(selection, PasswordCharacterSet::Included)
    }
}

/// Only a bounded number of random words can be allocated for a password.
struct GeneratorLength(PasswordCharacterCount);

impl TryFrom<PasswordCharacterCount> for GeneratorLength {
    type Error = PasswordError;

    fn try_from(count: PasswordCharacterCount) -> PasswordResult<Self> {
        match count {
            length if (MIN_PASSWORD_LENGTH..=MAX_PASSWORD_LENGTH).contains(&length) => {
                Ok(Self(length))
            }
            _ => Err(PasswordError::LengthOutOfRange {
                min: MIN_PASSWORD_LENGTH,
                max: MAX_PASSWORD_LENGTH,
            }),
        }
    }
}

/// One protected random word per admitted output character.
struct PasswordDraws(Zeroizing<Vec<[u8; 4]>>);

impl GeneratorLength {
    fn draw(self) -> PasswordResult<PasswordDraws> {
        let Self(length) = self;
        let mut words = Zeroizing::new(Vec::new());
        while let Ordering::Less = PasswordCharacterCount::from(words.len()).cmp(&length) {
            words.push([0; 4]);
        }
        getrandom::fill(words.as_flattened_mut())
            .map_err(|error| PasswordError::RandomBytes(error.to_string()))?;
        Ok(PasswordDraws(words))
    }
}

struct NonEmptyAlphabet(String);

impl NonEmptyAlphabet {
    const LOWERCASE: &str = "abcdefghijklmnopqrstuvwxyz";
    const UPPERCASE: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    const NUMBERS: &str = "0123456789";
    const SYMBOLS: &str = "!@#$%^&*()_+-=[]{}|;:,.<>?";

    fn select(&self, draw: u32) -> PasswordResult<char> {
        let Self(characters) = self;
        let index = draw as usize % characters.len();
        characters
            .as_bytes()
            .get(index)
            .copied()
            .map(char::from)
            .ok_or_else(|| {
                PasswordError::RandomBytes(
                    "validated password character set was unavailable".to_owned(),
                )
            })
    }
}

impl PasswordDraws {
    fn sample(self, alphabet: &NonEmptyAlphabet) -> PasswordResult<GeneratedPassword> {
        let Self(words) = self;
        let mut password = Zeroizing::new(String::with_capacity(words.len()));
        for word in words.iter() {
            password.push(alphabet.select(u32::from_le_bytes(*word))?);
        }
        Ok(GeneratedPassword(password))
    }
}

/// Generated text stays guarded until it is sealed in a secret or serialized to the browser.
#[derive(Tsify)]
#[tsify(type = "string")]
pub struct GeneratedPassword(Zeroizing<String>);

impl Serialize for GeneratedPassword {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(password) = self;
        serializer.serialize_str(password)
    }
}

impl GeneratedPassword {
    /// Replace a key without leaving either the previous or generated value unguarded.
    #[must_use]
    pub fn apply_to_api_key(self, mut key: crate::ApiKeySecret) -> crate::ApiKeySecret {
        let Self(mut password) = self;
        mem::swap(&mut *password, &mut key.key);
        key
    }

    #[must_use]
    pub fn character_count(&self) -> PasswordCharacterCount {
        let Self(password) = self;
        PasswordCharacterCount::from(password.chars().count())
    }

    #[must_use]
    pub fn strength(&self) -> PasswordStrengthLevel {
        let Self(password) = self;
        PasswordStrengthLevel::estimate(password)
    }
}

impl TryFrom<PasswordGenerationOptions> for NonEmptyAlphabet {
    type Error = PasswordError;

    fn try_from(options: PasswordGenerationOptions) -> PasswordResult<Self> {
        let mut alphabet = String::new();
        if let PasswordCharacterSet::Included = options.lowercase {
            alphabet.push_str(Self::LOWERCASE);
        }
        if let PasswordCharacterSet::Included = options.uppercase {
            alphabet.push_str(Self::UPPERCASE);
        }
        if let PasswordCharacterSet::Included = options.numbers {
            alphabet.push_str(Self::NUMBERS);
        }
        if let PasswordCharacterSet::Included = options.symbols {
            alphabet.push_str(Self::SYMBOLS);
        }
        match alphabet.len() {
            0 => Err(PasswordError::NoCharacterSet),
            _ => Ok(Self(alphabet)),
        }
    }
}

/// A generator can consume only a checked length and a nonempty alphabet.
pub struct PasswordGeneration {
    alphabet: NonEmptyAlphabet,
    length: GeneratorLength,
}

impl TryFrom<PasswordGenerationOptions> for PasswordGeneration {
    type Error = PasswordError;

    fn try_from(options: PasswordGenerationOptions) -> PasswordResult<Self> {
        let length = GeneratorLength::try_from(options.length)?;
        let alphabet = NonEmptyAlphabet::try_from(options)?;
        Ok(Self { alphabet, length })
    }
}

impl Default for PasswordGenerationOptions {
    fn default() -> Self {
        Self {
            length: 20.into(),
            lowercase: PasswordCharacterSet::Included,
            uppercase: PasswordCharacterSet::Included,
            numbers: PasswordCharacterSet::Included,
            symbols: PasswordCharacterSet::Included,
        }
    }
}

impl PasswordGenerationOptions {
    pub fn generate(self) -> PasswordResult<GeneratedPassword> {
        PasswordGeneration::try_from(self)?.generate()
    }
}

impl PasswordGeneration {
    pub fn generate(self) -> PasswordResult<GeneratedPassword> {
        self.length.draw()?.sample(&self.alphabet)
    }
}

/// Display-only estimate of how hard a stored password is to guess.
///
/// It looks at length and which character classes appear, so it cannot see
/// dictionary words or reuse. It is a nudge shown next to a revealed value,
/// never a policy gate.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordStrengthLevel {
    Weak,
    Fair,
    Strong,
}

impl PasswordStrengthLevel {
    const WEAK_BELOW_BITS: f64 = 45.0;
    const STRONG_FROM_BITS: f64 = 70.0;

    /// Estimate the strength of `password` from its length and alphabet.
    #[must_use]
    pub fn estimate(password: &str) -> Self {
        let mut pool = 0_u32;
        if password.chars().any(|c| c.is_ascii_lowercase()) {
            pool += 26;
        }
        if password.chars().any(|c| c.is_ascii_uppercase()) {
            pool += 26;
        }
        if password.chars().any(|c| c.is_ascii_digit()) {
            pool += 10;
        }
        if password.chars().any(|c| !c.is_ascii_alphanumeric()) {
            pool += 33;
        }
        let length = f64::from(u32::try_from(password.chars().count()).unwrap_or(u32::MAX));
        let bits = length * f64::from(pool.max(2)).log2();
        if bits < Self::WEAK_BELOW_BITS {
            Self::Weak
        } else if bits < Self::STRONG_FROM_BITS {
            Self::Fair
        } else {
            Self::Strong
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secure_defaults_preserve_numeric_json() -> anyhow::Result<()> {
        let options = PasswordGenerationOptions::default();
        assert_eq!(
            options,
            PasswordGenerationOptions {
                length: 20.into(),
                lowercase: PasswordCharacterSet::Included,
                uppercase: PasswordCharacterSet::Included,
                numbers: PasswordCharacterSet::Included,
                symbols: PasswordCharacterSet::Included,
            }
        );
        let encoded = serde_json::to_string(&options)?;
        assert_eq!(
            encoded,
            r#"{"length":20,"lowercase":true,"uppercase":true,"numbers":true,"symbols":true}"#
        );
        assert_eq!(
            serde_json::from_str::<PasswordGenerationOptions>(&encoded)?,
            options
        );
        Ok(())
    }

    #[test]
    fn rejects_empty_charset() -> anyhow::Result<()> {
        let err = PasswordGenerationOptions::generate(PasswordGenerationOptions {
            length: 16.into(),
            lowercase: PasswordCharacterSet::Excluded,
            uppercase: PasswordCharacterSet::Excluded,
            numbers: PasswordCharacterSet::Excluded,
            symbols: PasswordCharacterSet::Excluded,
        })
        .err()
        .ok_or_else(|| anyhow::anyhow!("password test should reject invalid input"))?;
        assert!(matches!(err, PasswordError::NoCharacterSet));
        assert!(err.to_string().contains("at least one character set"));
        Ok(())
    }

    #[test]
    fn rejects_invalid_length() {
        let short = PasswordGenerationOptions {
            length: 7.into(),
            ..PasswordGenerationOptions::default()
        };
        let long = PasswordGenerationOptions {
            length: 129.into(),
            ..short
        };
        assert!(matches!(
            PasswordGeneration::try_from(short),
            Err(error @ PasswordError::LengthOutOfRange { .. }) if error.to_string().contains("between 8 and 128")
        ));
        assert!(matches!(
            PasswordGeneration::try_from(long),
            Err(PasswordError::LengthOutOfRange {
                min: MIN_PASSWORD_LENGTH,
                max: MAX_PASSWORD_LENGTH
            })
        ));
    }

    impl GeneratedPassword {
        fn assert_alphanumeric(&self) {
            let Self(text) = self;
            assert!(
                text.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            );
        }

        fn assert_symbols(&self) {
            let Self(text) = self;
            assert!(text.chars().all(|c| NonEmptyAlphabet::SYMBOLS.contains(c)));
        }
    }

    #[test]
    fn accepts_min_and_max_length() -> anyhow::Result<()> {
        let alphanumeric = PasswordGenerationOptions {
            length: MIN_PASSWORD_LENGTH,
            uppercase: PasswordCharacterSet::Excluded,
            symbols: PasswordCharacterSet::Excluded,
            ..PasswordGenerationOptions::default()
        };
        let min = alphanumeric.generate()?;
        assert_eq!(min.character_count(), MIN_PASSWORD_LENGTH);
        min.assert_alphanumeric();

        let symbols = PasswordGenerationOptions {
            length: MAX_PASSWORD_LENGTH,
            lowercase: PasswordCharacterSet::Excluded,
            numbers: PasswordCharacterSet::Excluded,
            symbols: PasswordCharacterSet::Included,
            ..alphanumeric
        };
        let max = symbols.generate()?;
        assert_eq!(max.character_count(), MAX_PASSWORD_LENGTH);
        max.assert_symbols();
        Ok(())
    }

    #[test]
    fn mixed_character_selections_preserve_boolean_wire() -> anyhow::Result<()> {
        let json =
            r#"{"length":20,"lowercase":true,"uppercase":false,"numbers":true,"symbols":false}"#;
        let options: PasswordGenerationOptions = serde_json::from_str(json)?;
        assert_eq!(options.lowercase, PasswordCharacterSet::Included);
        assert_eq!(options.uppercase, PasswordCharacterSet::Excluded);
        assert_eq!(options.numbers, PasswordCharacterSet::Included);
        assert_eq!(options.symbols, PasswordCharacterSet::Excluded);
        assert_eq!(serde_json::to_string(&options)?, json);
        assert!(serde_json::from_str::<PasswordGenerationOptions>(
        r#"{"length":20,"lowercase":"Included","uppercase":false,"numbers":true,"symbols":false}"#
    ).is_err());
        Ok(())
    }

    #[test]
    fn strength_grows_with_length_and_alphabet() {
        assert_eq!(
            PasswordStrengthLevel::estimate(""),
            PasswordStrengthLevel::Weak
        );
        assert_eq!(
            PasswordStrengthLevel::estimate("password"),
            PasswordStrengthLevel::Weak
        );
        assert_eq!(
            PasswordStrengthLevel::estimate("correcthorse"),
            PasswordStrengthLevel::Fair
        );
        assert_eq!(
            PasswordStrengthLevel::estimate("Tr0ub4dor&3-xkcd-936!"),
            PasswordStrengthLevel::Strong
        );
    }

    #[test]
    fn generated_default_passwords_estimate_strong() -> anyhow::Result<()> {
        let password = PasswordGenerationOptions::default().generate()?;
        assert_eq!(password.character_count(), PasswordCharacterCount::from(20));
        assert_eq!(password.strength(), PasswordStrengthLevel::Strong);
        Ok(())
    }
}
