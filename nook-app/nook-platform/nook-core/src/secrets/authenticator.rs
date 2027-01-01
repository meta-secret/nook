//! RFC 6238 TOTP parsing, validation, and code generation.

#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use crate::ValidationError;
use crate::authenticator_issuer_hosts::AuthenticatorHostResolution;
use crate::secrets::authenticator_issuer_hosts::{
    AuthenticatorIssuerHosts, AuthenticatorIssuerHostsError, AuthenticatorWebsiteHostRequest,
};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::time::Duration;
use zeroize::{Zeroize, Zeroizing};

mod backup_codes;
mod enrollment;
mod setup_key;
mod uri;
mod uri_encoding;
use uri::{FormProtocolInput, OtpauthInput, ProtocolParameters};

pub use backup_codes::*;
pub use enrollment::*;
pub use nook_authenticator_domain::{
    BackupCodeAttachMode, TotpAlgorithm, TotpDelivery, TotpDigits, TotpPeriod,
};

/// Non-secret metadata from a validated `otpauth://totp/...` URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtpauthPreview {
    pub issuer: String,
    pub account: String,
    pub website_url: String,
    pub algorithm: TotpAlgorithm,
    pub digits: TotpDigits,
    pub period: TotpPeriod,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct TotpSecret(String);

impl fmt::Debug for TotpSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TotpSecret([REDACTED])")
    }
}

impl TotpSecret {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Zeroize for TotpSecret {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

impl Drop for TotpSecret {
    fn drop(&mut self) {
        self.zeroize();
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthenticatorSecret {
    pub issuer: String,
    pub account: String,
    /// Optional website association for vault clustering and login pairing.
    ///
    /// Services without a browser origin store an empty string. Creation and
    /// import may infer the host from the issuer or the bundled issuer map.
    pub website_url: String,
    pub secret: TotpSecret,
    pub algorithm: TotpAlgorithm,
    pub digits: TotpDigits,
    pub period: TotpPeriod,
    pub backup_codes: Vec<String>,
}

impl fmt::Debug for AuthenticatorSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AuthenticatorSecret([REDACTED])")
    }
}

impl TryFrom<&str> for AuthenticatorSecret {
    type Error = ValidationError;

    /// Parse a complete TOTP URI, including its protocol and issuer requirements.
    fn try_from(uri: &str) -> Result<Self, Self::Error> {
        Self::try_from(OtpauthInput(uri))
    }
}

impl AuthenticatorSecret {
    pub fn validate(&self) -> Result<(), ValidationError> {
        CheckedAuthenticator::try_from(self).map(|_| ())
    }

    /// Every authenticator needs a service name; blank text does not count.
    pub(crate) fn require_issuer(issuer: &str) -> Result<(), ValidationError> {
        match issuer.trim() {
            "" => Err(ValidationError::AuthenticatorIssuerRequired),
            _ => Ok(()),
        }
    }

    pub fn normalize(mut self) -> Result<Self, ValidationError> {
        self.issuer = self.issuer.trim().to_owned();
        self.account = self.account.trim().to_owned();
        self.website_url = self.website_url.trim().to_owned();
        self.secret = self.secret.canonicalize()?;
        let normalized_backup_codes =
            BackupCodeInput::from(self.backup_codes.as_slice()).normalize()?;
        self.backup_codes.zeroize();
        self.backup_codes = normalized_backup_codes;
        Self::require_issuer(&self.issuer)?;
        Ok(self)
    }

    /// Fill [`Self::website_url`] from issuer host text or the popular-issuer map.
    pub fn apply_inferred_website_url_if_empty(
        mut self,
    ) -> Result<Self, AuthenticatorIssuerHostsError> {
        if !self.website_url.trim().is_empty() {
            return Ok(self);
        }
        let request = AuthenticatorWebsiteHostRequest {
            website_url: "",
            issuer: &self.issuer,
        };
        let host = if let AuthenticatorHostResolution::Resolved(host) =
            request.explicit_or_domain_host()
        {
            AuthenticatorHostResolution::Resolved(host)
        } else {
            AuthenticatorIssuerHosts::require_bundled()?.resolve_website_host(request)
        };
        if let AuthenticatorHostResolution::Resolved(host) = host {
            self.website_url = format!("https://{}", host.as_str());
        }
        Ok(self)
    }

    pub fn current_code(&self, unix_seconds: TotpUnixSeconds) -> Result<TotpCode, ValidationError> {
        CheckedAuthenticator::try_from(self)?.current_code(unix_seconds)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_form_fields(
        issuer: &str,
        account: &str,
        secret_or_uri: &str,
        algorithm: &str,
        digits: &str,
        period: &str,
        backup_codes: &str,
        website_url: &str,
    ) -> Result<Self, ValidationError> {
        let mut item = if secret_or_uri.trim().starts_with("otpauth://") {
            Self::try_from(secret_or_uri)?
        } else {
            let secret = TotpSecret::try_from(secret_or_uri)?;
            let protocol = ProtocolParameters::try_from(&FormProtocolInput {
                algorithm,
                digits,
                period,
            })?;
            Self {
                issuer: issuer.to_owned(),
                account: account.to_owned(),
                website_url: website_url.to_owned(),
                secret,
                algorithm: protocol.algorithm,
                digits: protocol.digits,
                period: protocol.period,
                backup_codes: Vec::new(),
            }
        };
        if !issuer.trim().is_empty() {
            issuer.clone_into(&mut item.issuer);
        }
        if !account.trim().is_empty() {
            account.clone_into(&mut item.account);
        }
        if !website_url.trim().is_empty() {
            website_url.clone_into(&mut item.website_url);
        }
        item.backup_codes = backup_codes.lines().map(str::to_owned).collect();
        item.apply_inferred_website_url_if_empty()
            .map_err(|_| ValidationError::AuthenticatorIssuerCatalogInvalid)?
            .normalize()
    }

    /// Validate an `otpauth://totp/...` URI and return non-secret preview fields.
    pub fn preview_otpauth_uri(uri: &str) -> Result<OtpauthPreview, ValidationError> {
        let item = Self::try_from(uri)?;
        Ok(OtpauthPreview {
            issuer: item.issuer.clone(),
            account: item.account.clone(),
            website_url: item.website_url.clone(),
            algorithm: item.algorithm,
            digits: item.digits,
            period: item.period,
        })
    }

    /// Generate the current TOTP for a validated `otpauth://` URI without persisting it.
    pub fn current_code_from_otpauth_uri(
        uri: &str,
        unix_seconds: TotpUnixSeconds,
    ) -> Result<TotpCode, ValidationError> {
        Self::try_from(uri)?.current_code(unix_seconds)
    }
}

impl Zeroize for AuthenticatorSecret {
    fn zeroize(&mut self) {
        self.issuer.zeroize();
        self.account.zeroize();
        self.website_url.zeroize();
        self.secret.zeroize();
        self.backup_codes.zeroize();
    }
}

impl Drop for AuthenticatorSecret {
    fn drop(&mut self) {
        self.zeroize();
    }
}

/// Unix timestamp used to select a time-based one-time-password window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TotpUnixSeconds(u64);

impl From<u64> for TotpUnixSeconds {
    fn from(value: u64) -> Self {
        Self(value)
    }
}

impl TotpUnixSeconds {
    fn window(self, period: TotpPeriod) -> TotpWindow {
        let Self(seconds) = self;
        let duration = Duration::from(period).as_secs();
        TotpWindow {
            counter_bytes: (seconds / duration).to_be_bytes(),
            seconds_remaining: (duration - seconds % duration).into(),
            period,
        }
    }
}

struct TotpWindow {
    period: TotpPeriod,
    counter_bytes: [u8; 8],
    seconds_remaining: TotpRemainingSeconds,
}

/// The decoded bytes never leave the authenticator implementation.
#[derive(PartialEq, Eq)]
struct DecodedSecretKey(Zeroizing<Vec<u8>>);

impl Hash for DecodedSecretKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self(bytes) = self;
        bytes.as_slice().hash(state);
    }
}

/// An issuer, setup key and backup list admitted together for storage or use.
#[derive(Serialize)]
#[serde(transparent)]
pub(super) struct CheckedAuthenticator<'a>(&'a AuthenticatorSecret);

impl<'a> TryFrom<&'a AuthenticatorSecret> for CheckedAuthenticator<'a> {
    type Error = ValidationError;
    fn try_from(value: &'a AuthenticatorSecret) -> Result<Self, Self::Error> {
        AuthenticatorSecret::require_issuer(&value.issuer)?;
        value.secret.canonicalize()?;
        BackupCodeInput::from(value.backup_codes.as_slice()).validate_bounds()?;
        Ok(Self(value))
    }
}

impl CheckedAuthenticator<'_> {
    fn current_code(self, instant: TotpUnixSeconds) -> Result<TotpCode, ValidationError> {
        let Self(credential) = self;
        let key = DecodedSecretKey::try_from(&credential.secret)?;
        let window = instant.window(credential.period);
        key.generate(&TotpChallenge {
            algorithm: credential.algorithm,
            digits: credential.digits,
            window,
        })
    }
}

struct TotpChallenge {
    algorithm: TotpAlgorithm,
    digits: TotpDigits,
    window: TotpWindow,
}

impl DecodedSecretKey {
    fn generate(self, challenge: &TotpChallenge) -> Result<TotpCode, ValidationError> {
        let TotpWindow {
            counter_bytes,
            seconds_remaining,
            period,
        } = challenge.window;
        let Self(key) = self;
        let digest = Zeroizing::new(match challenge.algorithm {
            TotpAlgorithm::Sha1 => {
                let mut mac = Hmac::<Sha1>::new_from_slice(&key)
                    .map_err(|_| ValidationError::AuthenticatorSecretInvalid)?;
                mac.update(&counter_bytes);
                mac.finalize().into_bytes().to_vec()
            }
            TotpAlgorithm::Sha256 => {
                let mut mac = Hmac::<Sha256>::new_from_slice(&key)
                    .map_err(|_| ValidationError::AuthenticatorSecretInvalid)?;
                mac.update(&counter_bytes);
                mac.finalize().into_bytes().to_vec()
            }
            TotpAlgorithm::Sha512 => {
                let mut mac = Hmac::<Sha512>::new_from_slice(&key)
                    .map_err(|_| ValidationError::AuthenticatorSecretInvalid)?;
                mac.update(&counter_bytes);
                mac.finalize().into_bytes().to_vec()
            }
        });
        let Some(last) = digest.last() else {
            return Err(ValidationError::AuthenticatorSecretInvalid);
        };
        let offset = usize::from(last & 0x0f);
        let Some([first, second, third, fourth]) = digest.get(offset..offset + 4) else {
            return Err(ValidationError::AuthenticatorSecretInvalid);
        };
        let binary = (u32::from(first & 0x7f) << 24)
            | (u32::from(*second) << 16)
            | (u32::from(*third) << 8)
            | u32::from(*fourth);
        let (modulus, width) = match challenge.digits {
            TotpDigits::Six => (1_000_000, 6),
            TotpDigits::Seven => (10_000_000, 7),
            TotpDigits::Eight => (100_000_000, 8),
        };
        let code = format!("{:0width$}", binary % modulus, width = width);
        Ok(TotpCode {
            code,
            seconds_remaining,
            period,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TotpRemainingSeconds(u64);

impl From<u64> for TotpRemainingSeconds {
    fn from(value: u64) -> Self {
        Self(value)
    }
}

impl From<TotpRemainingSeconds> for Duration {
    fn from(TotpRemainingSeconds(seconds): TotpRemainingSeconds) -> Self {
        Self::from_secs(seconds)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct TotpCode {
    pub code: String,
    pub seconds_remaining: TotpRemainingSeconds,
    pub period: TotpPeriod,
}

impl Drop for TotpCode {
    fn drop(&mut self) {
        self.code.zeroize();
    }
}

impl fmt::Debug for TotpCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TotpCode([REDACTED])")
    }
}

#[cfg(test)]
mod tests {
    use super::{AuthenticatorSecret, TotpAlgorithm, TotpDigits, TotpPeriod, TotpSecret};
    use crate::errors::SecretPayloadError;
    use crate::{SecretPayloadYaml, SecretType, SecretValue, ValidationError};
    use zeroize::{Zeroize, Zeroizing};

    struct RfcTotpFixture<'a> {
        algorithm: TotpAlgorithm,
        secret: &'a [u8],
    }

    impl TryFrom<RfcTotpFixture<'_>> for AuthenticatorSecret {
        type Error = ValidationError;

        fn try_from(fixture: RfcTotpFixture<'_>) -> Result<Self, Self::Error> {
            let encoded = match fixture.secret.len() {
                20 => "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ",
                32 => "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZA",
                64 => {
                    "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNA"
                }
                _ => return Err(ValidationError::AuthenticatorSecretInvalid),
            };
            Ok(Self {
                issuer: "RFC".to_owned(),
                account: "test".to_owned(),
                website_url: String::new(),
                secret: TotpSecret::try_from(encoded)?,
                algorithm: fixture.algorithm,
                digits: TotpDigits::Eight,
                period: TotpPeriod::default(),
                backup_codes: Vec::new(),
            })
        }
    }

    #[test]
    fn stored_authenticator_requires_explicit_fields_even_when_empty() -> anyhow::Result<()> {
        #[derive(serde::Serialize)]
        struct Incomplete<'a> {
            issuer: &'a str,
            secret: &'a TotpSecret,
        }

        #[derive(serde::Serialize)]
        struct UnexpectedField<'a> {
            #[serde(flatten)]
            item: &'a AuthenticatorSecret,
            obsolete: &'a str,
        }

        let mut item = AuthenticatorSecret::try_from(RfcTotpFixture {
            algorithm: TotpAlgorithm::Sha1,
            secret: b"12345678901234567890",
        })?;
        item.account.clear();
        let incomplete = Zeroizing::new(serde_yaml::to_string(&Incomplete {
            issuer: &item.issuer,
            secret: &item.secret,
        })?);
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::Authenticator, &incomplete),
            Err(SecretPayloadError::InvalidAuthenticator)
        ));
        let unexpected = Zeroizing::new(serde_yaml::to_string(&UnexpectedField {
            item: &item,
            obsolete: "unused",
        })?);
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::Authenticator, &unexpected),
            Err(SecretPayloadError::InvalidAuthenticator)
        ));
        let value = SecretValue::Authenticator(item);
        assert_eq!(
            SecretValue::from_yaml(
                SecretType::Authenticator,
                &SecretPayloadYaml::try_from(&value)?
            )?,
            value
        );
        Ok(())
    }

    #[test]
    fn stored_authenticator_rejects_oversized_recovery_codes() -> anyhow::Result<()> {
        let mut item = AuthenticatorSecret::try_from(RfcTotpFixture {
            algorithm: TotpAlgorithm::Sha1,
            secret: b"12345678901234567890",
        })?;
        item.backup_codes
            .push("x".repeat(super::MAX_AUTHENTICATOR_BACKUP_CODE_LEN + 1));
        let invalid = Zeroizing::new(serde_yaml::to_string(&item)?);
        assert!(matches!(
            SecretPayloadYaml::try_from(&SecretValue::Authenticator(item)),
            Err(SecretPayloadError::Validation(
                ValidationError::AuthenticatorBackupCodesInvalid
            ))
        ));
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::Authenticator, &invalid),
            Err(SecretPayloadError::Validation(
                ValidationError::AuthenticatorBackupCodesInvalid
            ))
        ));
        Ok(())
    }

    #[test]
    fn diagnostics_never_show_otp_material() -> anyhow::Result<()> {
        let mut item =
            AuthenticatorSecret::try_from("otpauth://totp/Example:alice?secret=JBSWY3DPEHPK3PXP")?;
        item.backup_codes.push("sensitive-recovery-code".into());
        let code = item.current_code(59_u64.into())?;
        let diagnostic = format!("{item:?} {:?} {code:?}", item.secret);
        assert!(!diagnostic.contains("JBSWY3DPEHPK3PXP"));
        assert!(!diagnostic.contains("sensitive-recovery-code"));
        assert!(!diagnostic.contains(&code.code));
        item.zeroize();
        assert!(item.secret.as_str().is_empty() && item.backup_codes.is_empty());
        Ok(())
    }

    #[test]
    fn matches_rfc_6238_test_vectors() -> anyhow::Result<()> {
        let sha1 = b"12345678901234567890";
        let sha256 = b"12345678901234567890123456789012";
        let sha512 = b"1234567890123456789012345678901234567890123456789012345678901234";
        let cases = [
            (59, "94287082", "46119246", "90693936"),
            (1_111_111_109, "07081804", "68084774", "25091201"),
            (1_111_111_111, "14050471", "67062674", "99943326"),
            (1_234_567_890, "89005924", "91819424", "93441116"),
            (2_000_000_000, "69279037", "90698825", "38618901"),
            (20_000_000_000, "65353130", "77737706", "47863826"),
        ];
        for (timestamp, expected_sha1, expected_sha256, expected_sha512) in cases {
            assert_eq!(
                AuthenticatorSecret::try_from(RfcTotpFixture {
                    algorithm: TotpAlgorithm::Sha1,
                    secret: sha1
                })?
                .current_code(timestamp.into())?
                .code,
                expected_sha1
            );
            assert_eq!(
                AuthenticatorSecret::try_from(RfcTotpFixture {
                    algorithm: TotpAlgorithm::Sha256,
                    secret: sha256
                })?
                .current_code(timestamp.into())?
                .code,
                expected_sha256
            );
            assert_eq!(
                AuthenticatorSecret::try_from(RfcTotpFixture {
                    algorithm: TotpAlgorithm::Sha512,
                    secret: sha512
                })?
                .current_code(timestamp.into())?
                .code,
                expected_sha512
            );
        }
        Ok(())
    }

    #[test]
    fn parses_google_authenticator_uri_and_normalizes_backup_codes() -> anyhow::Result<()> {
        let mut item = AuthenticatorSecret::from_form_fields(
            "",
            "",
            "otpauth://totp/Example%20Co:alice%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=Example%20Co&algorithm=SHA256&digits=8&period=45",
            "",
            "",
            "",
            " first-code \nsecond-code\nfirst-code\n",
            "",
        )?;
        assert_eq!(item.issuer, "Example Co");
        assert_eq!(item.account, "alice@example.com");
        assert_eq!(item.algorithm, TotpAlgorithm::Sha256);
        assert_eq!(item.digits, TotpDigits::Eight);
        assert_eq!(item.period, TotpPeriod::try_from(45)?);
        assert_eq!(item.backup_codes, ["first-code", "second-code"]);
        item.zeroize();
        assert!(item.secret.as_str().is_empty());
        Ok(())
    }

    #[test]
    fn current_code_from_otpauth_matches_persisted_secret() -> anyhow::Result<()> {
        let uri = "otpauth://totp/Mock%20Auth:alice-2fa%40nook.test?secret=JBSWY3DPEHPK3PXP&issuer=Mock%20Auth";
        let from_uri = AuthenticatorSecret::current_code_from_otpauth_uri(uri, 59.into())?;
        let from_secret = AuthenticatorSecret::try_from(uri)?.current_code(59.into())?;
        assert_eq!(from_uri.code, from_secret.code);
        assert_eq!(from_uri.seconds_remaining, 1.into());
        assert_eq!(from_uri.period, TotpPeriod::default());
        Ok(())
    }

    #[test]
    fn previews_otpauth_without_exposing_secret_fields_elsewhere() -> anyhow::Result<()> {
        let preview = AuthenticatorSecret::preview_otpauth_uri(
            "otpauth://totp/Example%20Co:alice%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=Example%20Co&algorithm=SHA256&digits=8&period=45",
        )?;
        assert_eq!(preview.issuer, "Example Co");
        assert_eq!(preview.account, "alice@example.com");
        assert_eq!(preview.algorithm, TotpAlgorithm::Sha256);
        assert_eq!(preview.digits, TotpDigits::Eight);
        assert_eq!(preview.period, TotpPeriod::try_from(45)?);
        assert!(
            AuthenticatorSecret::preview_otpauth_uri("otpauth://hotp/x?secret=JBSWY3DPEHPK3PXP")
                .is_err()
        );
        assert!(AuthenticatorSecret::preview_otpauth_uri("https://example.com").is_err());
        Ok(())
    }
}
