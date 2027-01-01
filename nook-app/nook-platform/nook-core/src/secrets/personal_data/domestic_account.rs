//! US domestic bank account payload: account number with ABA routing number.

use super::personal_text::PersonalText;
use super::sensitive_number::SensitiveNumber;
use crate::ValidationError;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::mem;
use std::ops::RangeInclusive;
use zeroize::{Zeroize, Zeroizing};

/// Encrypted domestic-account plaintext payload (`camelCase` YAML).
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DomesticAccountSecret {
    pub account_holder: String,
    pub bank_name: String,
    /// 4–17 digits without spaces or dashes.
    pub account_number: String,
    /// Nine-digit ABA routing number passing the 3-7-1 checksum.
    pub routing_number: String,
}

impl fmt::Debug for DomesticAccountSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DomesticAccountSecret")
            .finish_non_exhaustive()
    }
}

/// Named values required by `DomesticAccountSecret::try_from`.
#[derive(Clone, Copy)]
pub struct DomesticAccountFields<'a> {
    pub account_holder: &'a str,
    pub bank_name: &'a str,
    pub account_number: &'a str,
    pub routing_number: &'a str,
}

/// US ACH account numbers carry up to 17 digits.
const ACCOUNT_NUMBER_DIGITS: RangeInclusive<usize> = 4..=17;
const ROUTING_NUMBER_DIGITS: usize = 9;
/// ABA checksum weights applied to digits 1–9.
const ROUTING_WEIGHTS: [u32; ROUTING_NUMBER_DIGITS] = [3, 7, 1, 3, 7, 1, 3, 7, 1];

impl TryFrom<DomesticAccountFields<'_>> for DomesticAccountSecret {
    type Error = ValidationError;

    /// Normalize and validate form or import fields into a stored payload.
    fn try_from(request: DomesticAccountFields<'_>) -> Result<Self, Self::Error> {
        let DomesticAccountFields {
            account_holder,
            bank_name,
            account_number,
            routing_number,
        } = request;
        PersonalText::try_from(account_holder)?;
        PersonalText::try_from(bank_name)?;
        let mut account_number = DomesticAccountSecret::normalize_account_number(account_number)?;
        let mut routing_number = DomesticAccountSecret::normalize_routing_number(routing_number)?;
        Ok(Self {
            account_holder: account_holder.trim().to_owned(),
            bank_name: bank_name.trim().to_owned(),
            account_number: mem::take(&mut *account_number),
            routing_number: mem::take(&mut *routing_number),
        })
    }
}

impl<'a> From<&'a DomesticAccountSecret> for DomesticAccountFields<'a> {
    /// Borrow the stored values as validation input.
    fn from(account: &'a DomesticAccountSecret) -> Self {
        Self {
            account_holder: &account.account_holder,
            bank_name: &account.bank_name,
            account_number: &account.account_number,
            routing_number: &account.routing_number,
        }
    }
}

impl DomesticAccountSecret {
    /// Re-validate a deserialized payload (import / decrypt path).
    pub fn normalize(self) -> Result<Self, ValidationError> {
        Self::try_from(DomesticAccountFields::from(&self))
    }

    /// Trailing account-number digits for safe list display.
    #[must_use]
    pub fn last4(&self) -> String {
        SensitiveNumber::from(self.account_number.as_str()).last4()
    }

    /// Masked account number for list rows and default detail (`•••• 6789`).
    #[must_use]
    pub fn masked_number(&self) -> String {
        SensitiveNumber::from(self.account_number.as_str()).masked()
    }

    pub fn zeroize_plaintext(&mut self) {
        self.account_holder.zeroize();
        self.bank_name.zeroize();
        self.account_number.zeroize();
        self.routing_number.zeroize();
    }
}

impl Drop for DomesticAccountSecret {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl Zeroize for DomesticAccountSecret {
    fn zeroize(&mut self) {
        self.zeroize_plaintext();
    }
}

impl DomesticAccountSecret {
    fn normalize_account_number(raw: &str) -> Result<Zeroizing<String>, ValidationError> {
        let digits = Zeroizing::new(DomesticAccountSecret::strip_separators(raw));
        if digits.is_empty() {
            return Err(ValidationError::DomesticAccountNumberRequired);
        }
        if ACCOUNT_NUMBER_DIGITS.contains(&digits.len())
            && digits.bytes().all(|byte| byte.is_ascii_digit())
        {
            Ok(digits)
        } else {
            Err(ValidationError::DomesticAccountNumberInvalid)
        }
    }

    /// Nine digits whose 3-7-1 weighted sum is a multiple of ten.
    fn normalize_routing_number(raw: &str) -> Result<Zeroizing<String>, ValidationError> {
        let digits = Zeroizing::new(DomesticAccountSecret::strip_separators(raw));
        if digits.is_empty() {
            return Err(ValidationError::RoutingNumberRequired);
        }
        let values = Zeroizing::new(
            digits
                .chars()
                .filter_map(|c| c.to_digit(10))
                .collect::<Vec<_>>(),
        );
        let checksum: u32 = values
            .iter()
            .zip(ROUTING_WEIGHTS)
            .map(|(digit, weight)| digit * weight)
            .sum();
        if digits.chars().count() == ROUTING_NUMBER_DIGITS
            && values.len() == ROUTING_NUMBER_DIGITS
            && checksum.is_multiple_of(10)
        {
            Ok(digits)
        } else {
            Err(ValidationError::RoutingNumberInvalid)
        }
    }

    fn strip_separators(raw: &str) -> String {
        raw.chars()
            .filter(|character| !character.is_whitespace() && *character != '-')
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{DomesticAccountFields, DomesticAccountSecret};
    use crate::ValidationError;

    fn fields() -> DomesticAccountFields<'static> {
        DomesticAccountFields {
            account_holder: " Ada Lovelace ",
            bank_name: "Federal Bank",
            account_number: "0001-2345 6789",
            routing_number: "0210-0002-1",
        }
    }

    #[test]
    fn normalizes_separators_and_masks_the_account_number() -> anyhow::Result<()> {
        let account = DomesticAccountSecret::try_from(fields())?;
        assert_eq!(account.account_holder, "Ada Lovelace");
        assert_eq!(account.account_number, "000123456789");
        assert_eq!(account.routing_number, "021000021");
        assert_eq!(account.last4(), "6789");
        assert_eq!(account.masked_number(), "•••• 6789");
        assert_eq!(account.clone().normalize()?, account);
        Ok(())
    }

    #[test]
    fn account_number_requires_4_to_17_digits() -> anyhow::Result<()> {
        for account_number in ["1234", "12345678901234567"] {
            let account = DomesticAccountSecret::try_from(DomesticAccountFields {
                account_number,
                ..fields()
            })?;
            assert_eq!(account.account_number, account_number);
        }
        for account_number in ["123", "123456789012345678", "12345A789", "1234.5678"] {
            assert_eq!(
                DomesticAccountSecret::try_from(DomesticAccountFields {
                    account_number,
                    ..fields()
                }),
                Err(ValidationError::DomesticAccountNumberInvalid),
                "{account_number}"
            );
        }
        assert_eq!(
            DomesticAccountSecret::try_from(DomesticAccountFields {
                account_number: " - ",
                ..fields()
            }),
            Err(ValidationError::DomesticAccountNumberRequired)
        );
        Ok(())
    }

    #[test]
    fn routing_number_requires_nine_digits_with_a_valid_aba_checksum() -> anyhow::Result<()> {
        for routing_number in ["011000015", "021000021", "121000358"] {
            DomesticAccountSecret::try_from(DomesticAccountFields {
                routing_number,
                ..fields()
            })?;
        }
        for routing_number in [
            "021000022",
            "011000016",
            "02100002",
            "0210000210",
            "02100002A",
        ] {
            assert_eq!(
                DomesticAccountSecret::try_from(DomesticAccountFields {
                    routing_number,
                    ..fields()
                }),
                Err(ValidationError::RoutingNumberInvalid),
                "{routing_number}"
            );
        }
        assert_eq!(
            DomesticAccountSecret::try_from(DomesticAccountFields {
                routing_number: "",
                ..fields()
            }),
            Err(ValidationError::RoutingNumberRequired)
        );
        Ok(())
    }

    #[test]
    fn debug_redacts_every_value_and_zeroize_clears_fields() -> anyhow::Result<()> {
        let mut account = DomesticAccountSecret::try_from(fields())?;
        assert_eq!(format!("{account:?}"), "DomesticAccountSecret { .. }");
        account.zeroize_plaintext();
        assert!(account.account_holder.is_empty());
        assert!(account.bank_name.is_empty());
        assert!(account.account_number.is_empty());
        assert!(account.routing_number.is_empty());
        Ok(())
    }
}
