#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use nook_core::{
    Bip39MnemonicWordCount, Bip39WordSequence, Bip39WordSuggestions, SeedPhraseSecret,
};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookBip39MnemonicLength {
    Unsupported,
    Words12,
    Words24,
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn validate_bip39_mnemonic(mnemonic: &str) -> bool {
    SeedPhraseSecret::validate_bip39_mnemonic(mnemonic).is_ok()
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn get_bip39_english_wordlist() -> Vec<String> {
    SeedPhraseSecret::bip39_english_wordlist()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn is_known_bip39_word(word: &str) -> bool {
    SeedPhraseSecret::is_known_bip39_word(word)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        raw_numeric_public_api,
        reason = "FFI boundary: projects `suggest_bip39_words` paging values through JavaScript Number scalars"
    )
)]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn suggest_bip39_words(prefix: &str, limit: u32) -> Vec<String> {
    SeedPhraseSecret::suggest_bip39_words(Bip39WordSuggestions {
        prefix,
        limit: (limit as usize).into(),
    })
    .into_iter()
    .map(str::to_owned)
    .collect()
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        raw_numeric_public_api,
        reason = "FFI boundary: projects the `is_bip39_word_sequence_valid` count through a JavaScript Number scalar"
    )
)]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn is_bip39_word_sequence_valid(text: &str, expected_word_count: u32) -> bool {
    SeedPhraseSecret::is_bip39_word_sequence_valid(Bip39WordSequence {
        text,
        expected_word_count: (expected_word_count as usize).into(),
    })
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn parse_bip39_words(text: &str) -> Vec<String> {
    SeedPhraseSecret::parse_bip39_words(text)
}

#[wasm_bindgen]
#[must_use]
#[allow(clippy::needless_pass_by_value)]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn join_bip39_words(words: Vec<String>) -> String {
    SeedPhraseSecret::join_bip39_words(&words)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn infer_bip39_mnemonic_length(text: &str) -> NookBip39MnemonicLength {
    match SeedPhraseSecret::infer_bip39_mnemonic_length(text) {
        Ok(Bip39MnemonicWordCount::WORDS_12) => NookBip39MnemonicLength::Words12,
        Ok(Bip39MnemonicWordCount::WORDS_24) => NookBip39MnemonicLength::Words24,
        Ok(_) | Err(_) => NookBip39MnemonicLength::Unsupported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    const VALID_TWELVE_WORD_MNEMONIC: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

    #[wasm_bindgen_test]
    fn bip39_exports_cover_validation_word_queries_and_composition() {
        assert!(validate_bip39_mnemonic(VALID_TWELVE_WORD_MNEMONIC));
        assert!(!validate_bip39_mnemonic("abandon abandon"));

        let wordlist = get_bip39_english_wordlist();
        assert_eq!(wordlist.len(), 2048);
        assert!(wordlist.iter().any(|word| word == "abandon"));
        assert!(is_known_bip39_word("abandon"));
        assert!(!is_known_bip39_word("not-a-bip39-word"));

        let suggestions = suggest_bip39_words("abou", 2);
        assert!(suggestions.len() <= 2);
        assert!(suggestions.iter().all(|word| word.starts_with("abou")));
        assert!(suggest_bip39_words("abou", 0).is_empty());

        assert!(is_bip39_word_sequence_valid(VALID_TWELVE_WORD_MNEMONIC, 12));
        assert!(!is_bip39_word_sequence_valid(
            VALID_TWELVE_WORD_MNEMONIC,
            24
        ));
        assert_eq!(
            parse_bip39_words(" abandon\t about "),
            vec!["abandon", "about"]
        );
        assert_eq!(
            join_bip39_words(vec!["abandon".into(), "about".into()]),
            "abandon about"
        );
    }

    #[wasm_bindgen_test]
    fn bip39_length_projection_distinguishes_supported_counts() {
        assert_eq!(
            infer_bip39_mnemonic_length(VALID_TWELVE_WORD_MNEMONIC),
            NookBip39MnemonicLength::Words12
        );
        let words = VALID_TWELVE_WORD_MNEMONIC
            .split_whitespace()
            .chain(VALID_TWELVE_WORD_MNEMONIC.split_whitespace())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(
            infer_bip39_mnemonic_length(&words),
            NookBip39MnemonicLength::Words24
        );
        assert_eq!(
            infer_bip39_mnemonic_length("abandon"),
            NookBip39MnemonicLength::Unsupported
        );
    }
}
