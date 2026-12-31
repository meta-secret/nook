//! Portable domain values for TOTP authenticators and recovery-code updates.
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_raw_numeric_api_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(raw_numeric_public_api))]

use serde::{Deserialize, Serialize};
use std::{fmt, time::Duration};

const DEFAULT_PERIOD: u64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AuthenticatorDomainError {
    #[error("authenticator algorithm is invalid")]
    AlgorithmInvalid,
    #[error("authenticator digits are invalid")]
    DigitsInvalid,
    #[error("authenticator period is invalid")]
    PeriodInvalid,
    #[error("authenticator backup-code attachment mode is invalid")]
    BackupCodeAttachModeInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PasskeyDeviceProtectionMode {
    Standard,
    AntiHacker,
}

impl From<PasskeyDeviceProtectionMode> for &'static str {
    fn from(value: PasskeyDeviceProtectionMode) -> Self {
        match value {
            PasskeyDeviceProtectionMode::Standard => "standard",
            PasskeyDeviceProtectionMode::AntiHacker => "anti-hacker",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BackupCodeAttachMode {
    Replace,
    Merge,
}

impl BackupCodeAttachMode {
    /// # Errors
    /// Returns an error when the value is not a supported attachment mode.
    pub fn parse(value: &str) -> Result<Self, AuthenticatorDomainError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "replace" => Ok(Self::Replace),
            "merge" => Ok(Self::Merge),
            _ => Err(AuthenticatorDomainError::BackupCodeAttachModeInvalid),
        }
    }
}

impl From<BackupCodeAttachMode> for &'static str {
    fn from(value: BackupCodeAttachMode) -> Self {
        match value {
            BackupCodeAttachMode::Replace => "replace",
            BackupCodeAttachMode::Merge => "merge",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, tsify::Tsify)]
#[serde(rename_all = "UPPERCASE")]
pub enum TotpAlgorithm {
    #[default]
    Sha1,
    Sha256,
    Sha512,
}

impl TotpAlgorithm {
    /// # Errors
    /// Returns an error when the value is not a supported TOTP algorithm.
    pub fn parse(value: &str) -> Result<Self, AuthenticatorDomainError> {
        match value.trim().to_ascii_uppercase().as_str() {
            "" | "SHA1" => Ok(Self::Sha1),
            "SHA256" => Ok(Self::Sha256),
            "SHA512" => Ok(Self::Sha512),
            _ => Err(AuthenticatorDomainError::AlgorithmInvalid),
        }
    }
}

impl From<TotpAlgorithm> for &'static str {
    fn from(value: TotpAlgorithm) -> Self {
        match value {
            TotpAlgorithm::Sha1 => "SHA1",
            TotpAlgorithm::Sha256 => "SHA256",
            TotpAlgorithm::Sha512 => "SHA512",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, tsify::Tsify)]
#[tsify(type = "number")]
#[serde(try_from = "u32", into = "u32")]
pub enum TotpDigits {
    #[default]
    Six,
    Seven,
    Eight,
}

impl From<TotpDigits> for u32 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the TOTP digit count as the existing numeric authenticator field"
        )
    )]
    fn from(value: TotpDigits) -> Self {
        match value {
            TotpDigits::Six => 6,
            TotpDigits::Seven => 7,
            TotpDigits::Eight => 8,
        }
    }
}

impl fmt::Display for TotpDigits {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        u32::from(*self).fmt(formatter)
    }
}

impl TryFrom<u32> for TotpDigits {
    type Error = AuthenticatorDomainError;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: validates a numeric digit count decoded from authenticator data"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            6 => Ok(Self::Six),
            7 => Ok(Self::Seven),
            8 => Ok(Self::Eight),
            _ => Err(AuthenticatorDomainError::DigitsInvalid),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Deserialize, tsify::Tsify)]
#[serde(try_from = "u64")]
pub struct TotpPeriod(u64);

impl Default for TotpPeriod {
    fn default() -> Self {
        Self(DEFAULT_PERIOD)
    }
}

impl fmt::Display for TotpPeriod {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl TryFrom<u64> for TotpPeriod {
    type Error = AuthenticatorDomainError;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: validates a numeric period decoded from authenticator data"
        )
    )]
    fn try_from(value: u64) -> Result<Self, Self::Error> {
        if (15..=300).contains(&value) {
            Ok(Self(value))
        } else {
            Err(AuthenticatorDomainError::PeriodInvalid)
        }
    }
}

impl TotpPeriod {
    /// Time to wait before generating a code for delivery to a website.
    #[must_use]
    pub fn autofill_delay(self, since_epoch: Duration) -> Duration {
        // Reserve the final second for transport and page revalidation.
        let elapsed = Duration::new(since_epoch.as_secs() % self.0, since_epoch.subsec_nanos());
        let remaining = Duration::from(self).saturating_sub(elapsed);
        if remaining <= Duration::from_secs(1) {
            remaining
        } else {
            Duration::ZERO
        }
    }
}

impl From<TotpPeriod> for Duration {
    fn from(TotpPeriod(seconds): TotpPeriod) -> Self {
        Self::from_secs(seconds)
    }
}

impl From<TotpPeriod> for u64 {
    fn from(value: TotpPeriod) -> Self {
        value.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autofill_waits_for_rollover_in_the_final_second() -> Result<(), AuthenticatorDomainError> {
        let period = TotpPeriod::try_from(45)?;
        assert_eq!(
            period.autofill_delay(Duration::from_millis(43_999)),
            Duration::ZERO
        );
        assert_eq!(
            period.autofill_delay(Duration::from_secs(44)),
            Duration::from_secs(1)
        );
        assert_eq!(
            period.autofill_delay(Duration::from_millis(89_994)),
            Duration::from_millis(6)
        );
        assert_eq!(
            period.autofill_delay(Duration::from_secs(90)),
            Duration::ZERO
        );
        Ok(())
    }

    #[test]
    fn parses_closed_authenticator_vocabularies() {
        assert_eq!(
            BackupCodeAttachMode::parse("replace"),
            Ok(BackupCodeAttachMode::Replace)
        );
        assert_eq!(
            BackupCodeAttachMode::parse("MERGE"),
            Ok(BackupCodeAttachMode::Merge)
        );
        assert_eq!(TotpAlgorithm::parse(""), Ok(TotpAlgorithm::Sha1));
        assert_eq!(TotpAlgorithm::parse("sha256"), Ok(TotpAlgorithm::Sha256));
        assert_eq!(TotpAlgorithm::parse("SHA512"), Ok(TotpAlgorithm::Sha512));
        assert!(BackupCodeAttachMode::parse("append").is_err());
        assert!(TotpAlgorithm::parse("MD5").is_err());
    }

    #[test]
    fn renders_closed_authenticator_values_for_wire_boundaries() -> serde_json::Result<()> {
        assert_eq!(
            <&str>::from(PasskeyDeviceProtectionMode::AntiHacker),
            "anti-hacker"
        );
        assert_eq!(<&str>::from(BackupCodeAttachMode::Replace), "replace");
        assert_eq!(<&str>::from(BackupCodeAttachMode::Merge), "merge");
        assert_eq!(<&str>::from(TotpAlgorithm::Sha512), "SHA512");
        for digits in [TotpDigits::Six, TotpDigits::Seven, TotpDigits::Eight] {
            let encoded = serde_json::to_string(&digits)?;
            assert_eq!(encoded, digits.to_string());
            assert_eq!(serde_json::from_str::<TotpDigits>(&encoded)?, digits);
        }
        assert_eq!(TotpDigits::Eight.to_string(), "8");
        assert_eq!(TotpPeriod::try_from(300).map(u64::from), Ok(300));
        Ok(())
    }

    #[test]
    fn bounds_authenticator_numbers() {
        assert_eq!(TotpDigits::try_from(6), Ok(TotpDigits::Six));
        assert_eq!(TotpDigits::try_from(7), Ok(TotpDigits::Seven));
        assert_eq!(TotpDigits::try_from(8), Ok(TotpDigits::Eight));
        for digits in [0, 5, 9, u32::MAX] {
            assert!(TotpDigits::try_from(digits).is_err());
        }
        for period in [15, 30, 300] {
            assert_eq!(
                TotpPeriod::try_from(period).map(Duration::from),
                Ok(Duration::from_secs(period))
            );
        }
        for period in [0, 14, 301, u64::MAX] {
            assert!(TotpPeriod::try_from(period).is_err());
        }
    }

    #[test]
    fn deserialization_enforces_authenticator_number_bounds() {
        assert!(matches!(
            serde_json::to_string(&TotpDigits::Six),
            Ok(value) if value == "6"
        ));
        assert!(matches!(
            serde_json::to_string(&TotpPeriod::default()),
            Ok(value) if value == "30"
        ));
        assert!(matches!(
            serde_json::from_str::<TotpDigits>("6"),
            Ok(TotpDigits::Six)
        ));
        assert!(matches!(
            serde_json::from_str::<TotpPeriod>("300"),
            Ok(value) if Duration::from(value) == Duration::from_mins(5)
        ));
        assert!(serde_json::from_str::<TotpDigits>("9").is_err());
        assert!(serde_json::from_str::<TotpPeriod>("301").is_err());
    }
}
