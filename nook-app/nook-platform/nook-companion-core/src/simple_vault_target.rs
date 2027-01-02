#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! The one Simple vault an extension build pairs with.
//!
//! A build names a known Simple vault deployment, or supplies an explicit
//! absolute URL for PR previews and local test servers. Both resolve to one
//! normalized Simple vault base URL.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;
use url::Url;
use wasm_bindgen::prelude::wasm_bindgen;

pub use crate::vault_host_policy::SimpleVaultBaseUrl;
use crate::vault_host_policy::{SentinelVaultMatch, VaultHostPolicyError};

mod extension_package;
pub use extension_package::{
    ExtensionIdentityDisplayQualifier, ExtensionIdentityScope, ExtensionIdentitySeedQualifier,
    ExtensionMetadataFileName, ExtensionPackageHost, ProductionSimpleVaultTargetError,
    SimpleVaultHost,
};

/// Production Sentinel vault that serves every named production Simple vault.
const NOKEY_SENTINEL_VAULT_URL: &str = "https://sentinel.nokey.sh/";

/// How a build's extension package reaches users.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionPackageDistribution {
    /// Chrome Web Store on the production channel; a manual ZIP elsewhere.
    StoreOnProductionChannel,
    /// A manual ZIP download on every channel.
    ManualZip,
}

/// Simple vault deployment a build can select by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownSimpleVault {
    /// Production Simple vault on `simple.nokey.sh`.
    Nokey,
    /// Production Simple vault on `simple.meta-secret.io`, for organizations
    /// that block `.sh` domains.
    MetaSecret,
    /// Local HTTPS development server.
    Localhost,
}

impl KnownSimpleVault {
    /// Target a build pairs with when it names none.
    pub const DEFAULT: Self = Self::Nokey;

    /// Every named target, in the order diagnostics list them.
    pub const ALL: [Self; 3] = [Self::Nokey, Self::MetaSecret, Self::Localhost];

    /// Name a build uses to select this target.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Nokey => "nokey",
            Self::MetaSecret => "meta-secret",
            Self::Localhost => "localhost",
        }
    }

    /// Normalized Simple vault base URL of this target.
    #[must_use]
    pub const fn base_url(self) -> &'static str {
        match self {
            Self::Nokey => "https://simple.nokey.sh/",
            Self::MetaSecret => "https://simple.meta-secret.io/",
            Self::Localhost => "https://localhost:5173/",
        }
    }
}

/// Sentinel vault deployed beside this Simple vault.
///
/// `meta-secret.io` has no Sentinel deployment; its Simple vault shares the
/// production Sentinel on `sentinel.nokey.sh`.
impl From<KnownSimpleVault> for SentinelVaultMatch {
    fn from(known: KnownSimpleVault) -> Self {
        match known {
            KnownSimpleVault::Nokey | KnownSimpleVault::MetaSecret => {
                Self::MatchingBaseUrl(NOKEY_SENTINEL_VAULT_URL.to_owned())
            }
            KnownSimpleVault::Localhost => Self::UnsupportedHost,
        }
    }
}

impl KnownSimpleVault {
    pub(crate) fn name_list() -> String {
        Self::ALL.map(Self::name).join(", ")
    }
}

impl TryFrom<SimpleVaultTarget> for SimpleVaultBaseUrl {
    type Error = VaultHostPolicyError;

    fn try_from(target: SimpleVaultTarget) -> Result<Self, Self::Error> {
        match target {
            SimpleVaultTarget::Known(known) => Self::try_from(known.base_url()),
            SimpleVaultTarget::ExplicitUrl(base) => Ok(base),
        }
    }
}

/// Simple vault a build pairs with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimpleVaultTarget {
    Known(KnownSimpleVault),
    /// Any other Simple vault deployment, such as a PR preview or test server.
    ExplicitUrl(SimpleVaultBaseUrl),
}

impl SimpleVaultTarget {
    /// Download file-name suffix; an explicit URL keeps the unsuffixed names.
    #[must_use]
    pub fn downloads_suffix(&self) -> &'static str {
        ExtensionIdentityScope::from(self).downloads_suffix()
    }
}

impl From<&SimpleVaultTarget> for ExtensionPackageDistribution {
    fn from(target: &SimpleVaultTarget) -> Self {
        ExtensionIdentityScope::from(target).into()
    }
}

impl SimpleVaultTarget {
    fn from_explicit_url(input: &str) -> Result<Self, SimpleVaultTargetError> {
        match Url::parse(input) {
            Ok(url) => SimpleVaultBaseUrl::try_from(url)
                .map(Self::from)
                .map_err(|reason| SimpleVaultTargetInput::from(input).rejected(reason)),
            Err(source) => Err(SimpleVaultTargetError::UnknownTarget {
                input: SimpleVaultTargetInput::from(input),
                source,
            }),
        }
    }
}

/// A base URL equal to a known target's base names that target.
impl From<SimpleVaultBaseUrl> for SimpleVaultTarget {
    fn from(base_url: SimpleVaultBaseUrl) -> Self {
        match base_url.known_deployment() {
            Some(known) => Self::Known(known),
            None => Self::ExplicitUrl(base_url),
        }
    }
}

/// Parse a build's vault target: an exact known name or an absolute URL.
impl FromStr for SimpleVaultTarget {
    type Err = SimpleVaultTargetError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        match KnownSimpleVault::ALL
            .into_iter()
            .find(|known| known.name() == input)
        {
            Some(known) => Ok(Self::Known(known)),
            None => Self::from_explicit_url(input),
        }
    }
}

/// Keep only simple build names in diagnostics. A malformed or rejected
/// URL can include credentials, path tokens or a query before parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleVaultTargetInput(TargetDiagnostic);

#[derive(Debug, Clone, PartialEq, Eq)]
enum TargetDiagnostic {
    Name(String),
    Redacted,
}

impl From<&str> for SimpleVaultTargetInput {
    fn from(text: &str) -> Self {
        if text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        {
            Self(TargetDiagnostic::Name(text.to_owned()))
        } else {
            Self(TargetDiagnostic::Redacted)
        }
    }
}

impl fmt::Display for SimpleVaultTargetInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            TargetDiagnostic::Name(name) => write!(formatter, "Simple vault target \"{name}\""),
            TargetDiagnostic::Redacted => formatter.write_str("Simple vault target [redacted]"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SimpleVaultTargetError {
    #[error(
        "Unknown {input}: use one of {known}, or an absolute Simple vault URL.",
        known = KnownSimpleVault::name_list()
    )]
    UnknownTarget {
        input: SimpleVaultTargetInput,
        source: url::ParseError,
    },
    #[error(
        "{input} is not a usable Simple vault URL ({reason}): use one of {known}, or an absolute Simple vault URL.",
        known = KnownSimpleVault::name_list()
    )]
    RejectedUrl {
        input: SimpleVaultTargetInput,
        #[source]
        reason: VaultHostPolicyError,
    },
    /// The input is not echoed, so build diagnostics never print the credentials.
    #[error(
        "The Simple vault target URL must not contain a username or password: use one of {known}, or an absolute Simple vault URL.",
        known = KnownSimpleVault::name_list()
    )]
    EmbeddedCredentials(#[source] VaultHostPolicyError),
}

impl SimpleVaultTargetInput {
    fn rejected(self, reason: VaultHostPolicyError) -> SimpleVaultTargetError {
        match reason {
            VaultHostPolicyError::EmbeddedCredentials => {
                SimpleVaultTargetError::EmbeddedCredentials(reason)
            }
            VaultHostPolicyError::InsecureNonLocalhost(_) | VaultHostPolicyError::InvalidUrl(_) => {
                SimpleVaultTargetError::RejectedUrl {
                    input: self,
                    reason,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VaultSchemeError;
    use url::ParseError;

    struct KnownTargetCase {
        name: &'static str,
        target: KnownSimpleVault,
        base_url: &'static str,
    }

    #[test]
    fn each_known_name_resolves_to_its_simple_vault() -> anyhow::Result<()> {
        for case in [
            KnownTargetCase {
                name: "nokey",
                target: KnownSimpleVault::Nokey,
                base_url: "https://simple.nokey.sh/",
            },
            KnownTargetCase {
                name: "meta-secret",
                target: KnownSimpleVault::MetaSecret,
                base_url: "https://simple.meta-secret.io/",
            },
            KnownTargetCase {
                name: "localhost",
                target: KnownSimpleVault::Localhost,
                base_url: "https://localhost:5173/",
            },
        ] {
            let target = case.name.parse::<SimpleVaultTarget>()?;
            assert_eq!(
                target,
                SimpleVaultTarget::Known(case.target),
                "{}",
                case.name
            );
            assert_eq!(
                serde_json::to_value(SimpleVaultBaseUrl::try_from(target)?)?,
                case.base_url,
                "{}",
                case.name
            );
            assert_eq!(case.target.name(), case.name);
        }
        Ok(())
    }

    #[test]
    fn absent_target_selects_the_nokey_production_vault() -> anyhow::Result<()> {
        assert_eq!(KnownSimpleVault::DEFAULT, KnownSimpleVault::Nokey);
        assert_eq!(
            serde_json::to_value(SimpleVaultBaseUrl::try_from(
                KnownSimpleVault::DEFAULT
                    .name()
                    .parse::<SimpleVaultTarget>()?
            )?)?,
            crate::DEFAULT_SIMPLE_VAULT_URL
        );
        Ok(())
    }

    struct ExplicitUrlCase {
        input: &'static str,
        base_url: &'static str,
    }

    #[test]
    fn explicit_preview_and_loopback_urls_resolve_to_normalized_bases() -> anyhow::Result<()> {
        for case in [
            ExplicitUrlCase {
                input: "https://pr-12.nokey-simple.pages.dev/",
                base_url: "https://pr-12.nokey-simple.pages.dev/",
            },
            ExplicitUrlCase {
                input: "http://127.0.0.1:5174/",
                base_url: "http://127.0.0.1:5174/",
            },
            ExplicitUrlCase {
                input: "https://simple.dev.nokey.sh/vault?channel=dev#top",
                base_url: "https://simple.dev.nokey.sh/vault/",
            },
        ] {
            let target = case.input.parse::<SimpleVaultTarget>()?;
            assert!(
                matches!(target, SimpleVaultTarget::ExplicitUrl(_)),
                "{}",
                case.input
            );
            assert_eq!(
                serde_json::to_value(SimpleVaultBaseUrl::try_from(target)?)?,
                case.base_url,
                "{}",
                case.input
            );
        }
        Ok(())
    }

    #[test]
    fn explicit_url_of_a_known_vault_names_that_vault() -> anyhow::Result<()> {
        assert_eq!(
            "https://simple.meta-secret.io".parse::<SimpleVaultTarget>()?,
            SimpleVaultTarget::Known(KnownSimpleVault::MetaSecret)
        );
        Ok(())
    }

    #[test]
    fn unknown_names_and_relative_paths_are_rejected_with_the_known_names() {
        for input in [
            "Nokey",
            "meta_secret",
            "prod",
            "",
            "/simple/",
            "simple.nokey.sh",
        ] {
            assert_eq!(
                input.parse::<SimpleVaultTarget>(),
                Err(SimpleVaultTargetError::UnknownTarget {
                    input: SimpleVaultTargetInput::from(input),
                    source: ParseError::RelativeUrlWithoutBase,
                }),
                "{input}"
            );
        }
        assert!(matches!(
            "prod".parse::<SimpleVaultTarget>(),
            Err(error) if error.to_string() == "Unknown Simple vault target \"prod\": use one of nokey, meta-secret, localhost, or an absolute Simple vault URL."
        ));
    }

    #[test]
    fn insecure_non_loopback_urls_are_rejected() {
        for input in ["http://example.com/", "http://simple.meta-secret.io/"] {
            assert_eq!(
                input.parse::<SimpleVaultTarget>(),
                Err(SimpleVaultTargetError::RejectedUrl {
                    input: SimpleVaultTargetInput::from(input),
                    reason: VaultHostPolicyError::InsecureNonLocalhost(
                        VaultSchemeError::RemoteHttp
                    ),
                }),
                "{input}"
            );
        }
        assert!(matches!(
            "http://example.com/".parse::<SimpleVaultTarget>(),
            Err(error) if error.to_string() == "Simple vault target [redacted] is not a usable Simple vault URL (The Simple Vault URL must use HTTPS, except for localhost development.): use one of nokey, meta-secret, localhost, or an absolute Simple vault URL."
        ));
    }

    #[test]
    fn urls_with_credentials_are_rejected_without_echoing_them() {
        for input in [
            "https://u:p@simple.meta-secret.io/",
            "https://u@pr-12.nokey-simple.pages.dev/",
        ] {
            let parsed = input.parse::<SimpleVaultTarget>();
            assert_eq!(
                parsed,
                Err(SimpleVaultTargetError::EmbeddedCredentials(
                    VaultHostPolicyError::EmbeddedCredentials
                )),
                "{input}"
            );
            assert!(matches!(
                parsed, Err(error) if !error.to_string().contains("u:p") && !error.to_string().contains("u@")
            ));
        }
    }

    #[test]
    fn target_diagnostics_never_retain_rejected_url_secrets() -> anyhow::Result<()> {
        use std::error::Error;
        let malformed = SimpleVaultTargetError::UnknownTarget {
            input: SimpleVaultTargetInput(TargetDiagnostic::Redacted),
            source: ParseError::InvalidIpv6Address,
        };
        let insecure = SimpleVaultTargetError::RejectedUrl {
            input: SimpleVaultTargetInput(TargetDiagnostic::Redacted),
            reason: VaultHostPolicyError::InsecureNonLocalhost(VaultSchemeError::RemoteHttp),
        };
        for (input, expected) in [
            ("https://sensitive:password@[bad-host/", &malformed),
            (
                "http://sensitive:password@simple.meta-secret.io/",
                &insecure,
            ),
            ("http://example.test/?token=sensitive", &insecure),
            ("https://[bad-host/?token=sensitive", &malformed),
        ] {
            let error = input
                .parse::<SimpleVaultTarget>()
                .err()
                .ok_or_else(|| anyhow::anyhow!("rejected target expected"))?;
            assert_eq!(&error, expected);
            let Some(source) = error.source() else {
                anyhow::bail!("missing vault target rejection cause");
            };
            assert!(!format!("{error} {error:?} {source} {source:?}").contains("sensitive"));
        }
        Ok(())
    }

    struct DownloadsCase {
        input: &'static str,
        suffix: &'static str,
        distribution: ExtensionPackageDistribution,
    }

    #[test]
    fn only_the_meta_secret_target_names_its_downloads_and_skips_the_store() -> anyhow::Result<()> {
        for case in [
            DownloadsCase {
                input: "nokey",
                suffix: "",
                distribution: ExtensionPackageDistribution::StoreOnProductionChannel,
            },
            DownloadsCase {
                input: "https://simple.nokey.sh",
                suffix: "",
                distribution: ExtensionPackageDistribution::StoreOnProductionChannel,
            },
            DownloadsCase {
                input: "meta-secret",
                suffix: "-meta-secret",
                distribution: ExtensionPackageDistribution::ManualZip,
            },
            DownloadsCase {
                input: "https://simple.meta-secret.io/",
                suffix: "-meta-secret",
                distribution: ExtensionPackageDistribution::ManualZip,
            },
            DownloadsCase {
                input: "localhost",
                suffix: "",
                distribution: ExtensionPackageDistribution::StoreOnProductionChannel,
            },
            DownloadsCase {
                input: "https://pr-12.nokey-simple.pages.dev/",
                suffix: "",
                distribution: ExtensionPackageDistribution::StoreOnProductionChannel,
            },
            DownloadsCase {
                input: "http://127.0.0.1:5174/",
                suffix: "",
                distribution: ExtensionPackageDistribution::StoreOnProductionChannel,
            },
        ] {
            let target = case.input.parse::<SimpleVaultTarget>()?;
            assert_eq!(target.downloads_suffix(), case.suffix, "{}", case.input);
            assert_eq!(
                ExtensionPackageDistribution::from(&target),
                case.distribution,
                "{}",
                case.input
            );
        }
        Ok(())
    }
}
