//! Canonical setup-key material and edited-key comparison.
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use super::{AuthenticatorSecret, DecodedSecretKey, TotpSecret};
use crate::ValidationError;
use std::mem;
use zeroize::Zeroizing;

const MIN_SECRET_BYTES: usize = 10;

impl TryFrom<&str> for TotpSecret {
    type Error = ValidationError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let mut normalized = Zeroizing::new(String::with_capacity(value.len()));
        normalized.extend(
            value
                .chars()
                .filter(|character| !character.is_ascii_whitespace() && *character != '-')
                .map(|character| character.to_ascii_uppercase()),
        );
        let unpadded_len = normalized.trim_end_matches('=').len();
        normalized.truncate(unpadded_len);
        DecodedSecretKey::try_from(Base32SetupKey(&normalized))?;
        Ok(Self(mem::take(&mut *normalized)))
    }
}

impl TotpSecret {
    pub(super) fn canonicalize(&self) -> Result<Self, ValidationError> {
        let Self(text) = self;
        Self::try_from(text.as_str())
    }

    /// Compare a manual key after canonicalization; a valid URI always replaces setup.
    pub fn replacement_differs(&self, candidate: &str) -> Result<bool, ValidationError> {
        let stored = self.canonicalize()?;
        if candidate.trim().starts_with("otpauth://") {
            AuthenticatorSecret::try_from(candidate)?;
            return Ok(true);
        }
        Ok(stored != Self::try_from(candidate)?)
    }
}

struct Base32SetupKey<'a>(&'a str);

impl TryFrom<&TotpSecret> for DecodedSecretKey {
    type Error = ValidationError;

    fn try_from(TotpSecret(encoded): &TotpSecret) -> Result<Self, Self::Error> {
        Self::try_from(Base32SetupKey(encoded))
    }
}

impl TryFrom<Base32SetupKey<'_>> for DecodedSecretKey {
    type Error = ValidationError;
    fn try_from(Base32SetupKey(encoded): Base32SetupKey<'_>) -> Result<Self, Self::Error> {
        let mut output = Zeroizing::new(Vec::with_capacity(encoded.len() * 5 / 8));
        let mut buffer = 0_u32;
        let mut bits = 0_u8;
        for character in encoded.trim_end_matches('=').chars() {
            let digit = match character {
                'A'..='Z' => u32::from(character) - u32::from('A'),
                '2'..='7' => u32::from(character) - u32::from('2') + 26,
                _ => return Err(ValidationError::AuthenticatorSecretInvalid),
            };
            buffer = (buffer << 5) | digit;
            bits += 5;
            if let 8.. = bits {
                bits -= 8;
                output.push(
                    u8::try_from((buffer >> bits) & 0xff)
                        .map_err(|_| ValidationError::AuthenticatorSecretInvalid)?,
                );
                buffer &= (1_u32 << bits) - 1;
            }
        }
        match output.len() {
            MIN_SECRET_BYTES.. => Ok(Self(output)),
            _ => Err(ValidationError::AuthenticatorSecretInvalid),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Base32SetupKey, DecodedSecretKey};
    use crate::{AuthenticatorSecret, TotpPeriod, TotpSecret, ValidationError};
    use zeroize::{Zeroize, Zeroizing};

    impl DecodedSecretKey {
        fn assert_ten_bytes_and_wipe(mut self) {
            let Self(bytes) = &mut self;
            assert_eq!(bytes.len(), 10);
            bytes.zeroize();
            assert!(bytes.is_empty());
        }
    }

    #[test]
    fn normalization_only_removes_ascii_whitespace_hyphens_and_terminal_padding()
    -> anyhow::Result<()> {
        let normalized = TotpSecret::try_from(" jb-sw\tY3dp\nehpk3pxp==== ")?;
        assert_eq!(normalized, TotpSecret::try_from("JBSWY3DPEHPK3PXP")?);
        assert_eq!(TotpSecret::try_from("JBSWY3DPEHPK3PXP====")?, normalized);
        assert!(matches!(
            TotpSecret::try_from("JBSWY3DP\u{2003}EHPK3PXP"),
            Err(ValidationError::AuthenticatorSecretInvalid)
        ));
        assert!(matches!(
            TotpSecret::try_from("JBSWY3DP=EHPK3PXP"),
            Err(ValidationError::AuthenticatorSecretInvalid)
        ));
        DecodedSecretKey::try_from(&normalized)?.assert_ten_bytes_and_wipe();
        Ok(())
    }

    #[test]
    fn decoder_preserves_discarded_trailing_bits_and_minimum_length() -> anyhow::Result<()> {
        let canonical = TotpSecret::try_from("JBSWY3DPEHPK3PXP")?;
        let trailing = TotpSecret::try_from("JBSWY3DPEHPK3PXP7")?;
        assert!(
            DecodedSecretKey::try_from(&canonical)?.eq(&DecodedSecretKey::try_from(&trailing)?),
            "unused trailing bits changed the decoded key"
        );
        assert_ne!(canonical, trailing);
        assert!(matches!(
            TotpSecret::try_from("JBSWY3DPEHPK3PX"),
            Err(ValidationError::AuthenticatorSecretInvalid)
        ));
        assert!(matches!(
            DecodedSecretKey::try_from(Base32SetupKey("A")),
            Err(ValidationError::AuthenticatorSecretInvalid)
        ));
        Ok(())
    }

    #[test]
    fn decode_failure_does_not_mutate_the_source_and_success_is_zeroizing() -> anyhow::Result<()> {
        let source = Zeroizing::new("JBSWY3DPEHPK3PXP!".to_owned());
        assert!(matches!(
            DecodedSecretKey::try_from(Base32SetupKey(&source)),
            Err(ValidationError::AuthenticatorSecretInvalid)
        ));
        assert!(
            source.eq(&Zeroizing::new("JBSWY3DPEHPK3PXP!".to_owned())),
            "failed decoding changed the input key"
        );
        DecodedSecretKey::try_from(Base32SetupKey("JBSWY3DPEHPK3PXP"))?.assert_ten_bytes_and_wipe();
        Ok(())
    }

    #[test]
    fn manual_key_errors_precede_protocol_errors() {
        assert!(matches!(
            AuthenticatorSecret::from_form_fields(
                "Issuer", "account", "invalid!", "invalid", "5", "10", "", ""
            ),
            Err(ValidationError::AuthenticatorSecretInvalid)
        ));
        assert!(matches!(
            AuthenticatorSecret::from_form_fields(
                "Issuer",
                "account",
                "JBSWY3DPEHPK3PXP",
                "invalid",
                "5",
                "10",
                "",
                ""
            ),
            Err(ValidationError::AuthenticatorUriInvalid)
        ));
    }

    #[test]
    fn uri_form_overrides_metadata_but_preserves_uri_protocol() -> anyhow::Result<()> {
        let item = AuthenticatorSecret::from_form_fields(
            " Override ",
            " manual-account ",
            "otpauth://totp/Original:uri-account?secret=JBSWY3DPEHPK3PXP&algorithm=SHA256&digits=8&period=45",
            "invalid",
            "invalid",
            "invalid",
            " first \nfirst\nsecond",
            " https://manual.example ",
        )?;
        assert_eq!(item.issuer, "Override");
        assert_eq!(item.account, "manual-account");
        assert_eq!(item.website_url, "https://manual.example");
        assert_eq!(item.period, TotpPeriod::try_from(45)?);
        assert_eq!(item.backup_codes, ["first", "second"]);
        Ok(())
    }

    #[test]
    fn comparison_validates_uri_instead_of_treating_any_prefix_as_changed() -> anyhow::Result<()> {
        let stored = TotpSecret::try_from("JBSWY3DPEHPK3PXP")?;
        assert!(matches!(
            stored.replacement_differs("otpauth://hotp/item?secret=JBSWY3DPEHPK3PXP"),
            Err(ValidationError::AuthenticatorUriInvalid)
        ));
        assert!(!stored.replacement_differs("jbsw-y3dp ehpk-3pxp===")?);
        assert!(stored.replacement_differs("KRUGS4ZANFZSAYJA")?);
        assert!(
            stored.replacement_differs("otpauth://totp/Issuer:account?secret=JBSWY3DPEHPK3PXP")?
        );
        Ok(())
    }
}
