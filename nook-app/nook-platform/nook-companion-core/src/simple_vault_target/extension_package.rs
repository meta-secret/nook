#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Extension package identity and downloads chosen by the Simple vault target.
//!
//! A build and the Simple vault page that offers its package both read the
//! downloads rule here, so the vault on each host offers that host's package.

use serde::Serialize;
use thiserror::Error;
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

use super::{KnownSimpleVault, SimpleVaultBaseUrl, SimpleVaultTarget};

/// Identity a build derives its extension key, ID, and name from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Tsify)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ExtensionIdentityScope {
    /// The release channel's identity alone.
    ChannelIdentity,
    /// The channel identity qualified by the Simple vault, so the package has
    /// its own extension storage and installs beside the channel's package.
    VaultIdentity {
        seed_qualifier: ExtensionIdentitySeedQualifier,
        display_qualifier: ExtensionIdentityDisplayQualifier,
    },
}

/// Stable token appended to the channel's identity seed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Tsify)]
#[serde(transparent)]
pub struct ExtensionIdentitySeedQualifier {
    #[tsify(type = "string")]
    token: &'static str,
}

/// Text that distinguishes the package's display name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Tsify)]
#[serde(transparent)]
pub struct ExtensionIdentityDisplayQualifier {
    #[tsify(type = "string")]
    text: &'static str,
}

/// Deployment metadata is computed from the same scope as the manifest
/// identity. An arbitrary filename cannot be supplied for an issued scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionMetadataFileName {
    scope: ExtensionIdentityScope,
}

impl std::fmt::Display for ExtensionMetadataFileName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "extension{}.json", self.scope.downloads_suffix())
    }
}

impl ExtensionIdentityScope {
    pub(super) const fn downloads_suffix(self) -> &'static str {
        match self {
            Self::ChannelIdentity => "",
            Self::VaultIdentity { .. } => "-meta-secret",
        }
    }

    pub(super) const fn distribution(self) -> super::ExtensionPackageDistribution {
        match self {
            Self::ChannelIdentity => super::ExtensionPackageDistribution::StoreOnProductionChannel,
            Self::VaultIdentity { .. } => super::ExtensionPackageDistribution::ManualZip,
        }
    }

    const fn package_host(self) -> ExtensionPackageHost {
        match self {
            Self::ChannelIdentity => ExtensionPackageHost::Site,
            Self::VaultIdentity { .. } => ExtensionPackageHost::SimpleVault,
        }
    }
}

/// Simple vault deployment named by the hostname that serves a vault page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimpleVaultHost {
    Known(KnownSimpleVault),
    /// Development, PR preview, and other hosts outside the named targets.
    Other,
}

impl SimpleVaultHost {
    /// Exact, case-insensitive hostname; a trailing DNS root dot names the same host.
    pub(crate) fn for_hostname(hostname: &str) -> Self {
        let hostname = hostname.trim_end_matches('.');
        match KnownSimpleVault::ALL
            .into_iter()
            .find(|known| known.hostname().eq_ignore_ascii_case(hostname))
        {
            Some(known) => Self::Known(known),
            None => Self::Other,
        }
    }

    /// Metadata file of the extension package this host's vault offers.
    #[must_use]
    pub fn extension_metadata_file_name(self) -> ExtensionMetadataFileName {
        ExtensionMetadataFileName {
            scope: self.extension_identity_scope(),
        }
    }

    /// Where this host's vault offers the extension package from.
    #[must_use]
    pub fn package_host(self) -> ExtensionPackageHost {
        self.extension_identity_scope().package_host()
    }

    fn extension_identity_scope(self) -> ExtensionIdentityScope {
        match self {
            Self::Known(known) => known.extension_identity_scope(),
            Self::Other => ExtensionIdentityScope::ChannelIdentity,
        }
    }
}

/// Origin that hosts a build's extension package downloads.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionPackageHost {
    /// The deployment's own site and the marketing site.
    Site,
    /// The Simple vault's own host alone.
    SimpleVault,
}

/// A production-channel build would bind the production identity to an
/// arbitrary origin.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error(
    "A production extension build must target a named Simple vault ({known}), not \"{base_url}\".",
    known = KnownSimpleVault::name_list()
)]
pub struct ProductionSimpleVaultTargetError {
    base_url: SimpleVaultBaseUrl,
}

impl KnownSimpleVault {
    /// Only a non-default production vault serves its package from its own host.
    #[must_use]
    pub const fn package_host(self) -> ExtensionPackageHost {
        self.extension_identity_scope().package_host()
    }
}

impl KnownSimpleVault {
    /// Hostname of this target's Simple vault.
    #[must_use]
    pub const fn hostname(self) -> &'static str {
        match self {
            Self::Nokey => "simple.nokey.sh",
            Self::MetaSecret => "simple.meta-secret.io",
            Self::Localhost => "localhost",
        }
    }

    /// Only a non-default production target needs its own extension identity.
    #[must_use]
    pub const fn extension_identity_scope(self) -> ExtensionIdentityScope {
        match self {
            Self::Nokey | Self::Localhost => ExtensionIdentityScope::ChannelIdentity,
            Self::MetaSecret => ExtensionIdentityScope::VaultIdentity {
                seed_qualifier: ExtensionIdentitySeedQualifier {
                    token: "meta-secret",
                },
                display_qualifier: ExtensionIdentityDisplayQualifier {
                    text: "meta-secret.io",
                },
            },
        }
    }
}

impl SimpleVaultTarget {
    /// Extension identity of this build; an explicit URL keeps the channel identity.
    #[must_use]
    pub fn extension_identity_scope(&self) -> ExtensionIdentityScope {
        match self {
            Self::Known(known) => known.extension_identity_scope(),
            Self::ExplicitUrl(_) => ExtensionIdentityScope::ChannelIdentity,
        }
    }

    /// Metadata file this build publishes, the same one its vault host offers.
    #[must_use]
    pub fn extension_metadata_file_name(&self) -> ExtensionMetadataFileName {
        ExtensionMetadataFileName {
            scope: self.extension_identity_scope(),
        }
    }

    /// Package download host; an explicit URL keeps the site.
    #[must_use]
    pub fn package_host(&self) -> ExtensionPackageHost {
        self.extension_identity_scope().package_host()
    }
}

impl TryFrom<SimpleVaultTarget> for KnownSimpleVault {
    type Error = ProductionSimpleVaultTargetError;

    fn try_from(target: SimpleVaultTarget) -> Result<Self, Self::Error> {
        match target {
            SimpleVaultTarget::Known(known) => Ok(known),
            SimpleVaultTarget::ExplicitUrl(base_url) => {
                Err(ProductionSimpleVaultTargetError { base_url })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    #[test]
    fn every_known_hostname_is_its_base_url_host() -> anyhow::Result<()> {
        for known in KnownSimpleVault::ALL {
            assert_eq!(
                Url::parse(known.base_url())?.host_str(),
                Some(known.hostname()),
                "{}",
                known.name()
            );
        }
        Ok(())
    }

    #[test]
    fn only_the_meta_secret_target_has_its_own_extension_identity() -> anyhow::Result<()> {
        for input in [
            "nokey",
            "https://simple.nokey.sh/",
            "localhost",
            "https://pr-12.nokey-simple.pages.dev/",
            "http://127.0.0.1:5174/",
        ] {
            assert_eq!(
                input
                    .parse::<SimpleVaultTarget>()?
                    .extension_identity_scope(),
                ExtensionIdentityScope::ChannelIdentity,
                "{input}"
            );
        }
        for input in ["meta-secret", "https://simple.meta-secret.io"] {
            let ExtensionIdentityScope::VaultIdentity {
                seed_qualifier,
                display_qualifier,
            } = input
                .parse::<SimpleVaultTarget>()?
                .extension_identity_scope()
            else {
                anyhow::bail!("{input} must have its own extension identity");
            };
            assert_eq!(
                seed_qualifier,
                ExtensionIdentitySeedQualifier {
                    token: "meta-secret"
                }
            );
            assert_eq!(
                display_qualifier,
                ExtensionIdentityDisplayQualifier {
                    text: "meta-secret.io"
                }
            );
        }
        Ok(())
    }

    #[test]
    fn extension_identity_scope_serializes_as_a_tagged_union() -> anyhow::Result<()> {
        assert_eq!(
            serde_json::to_value(KnownSimpleVault::Nokey.extension_identity_scope())?,
            serde_json::json!({ "kind": "channelIdentity" })
        );
        assert_eq!(
            serde_json::to_value(KnownSimpleVault::MetaSecret.extension_identity_scope())?,
            serde_json::json!({
                "kind": "vaultIdentity",
                "seedQualifier": "meta-secret",
                "displayQualifier": "meta-secret.io",
            })
        );
        Ok(())
    }

    struct HostDownloadsCase {
        hostname: &'static str,
        metadata: &'static str,
    }

    #[test]
    fn each_vault_host_offers_its_own_extension_package() {
        for case in [
            HostDownloadsCase {
                hostname: "simple.meta-secret.io",
                metadata: "extension-meta-secret.json",
            },
            HostDownloadsCase {
                hostname: "SIMPLE.META-SECRET.IO.",
                metadata: "extension-meta-secret.json",
            },
            HostDownloadsCase {
                hostname: "simple.nokey.sh",
                metadata: "extension.json",
            },
            HostDownloadsCase {
                hostname: "localhost",
                metadata: "extension.json",
            },
            HostDownloadsCase {
                hostname: "simple.dev.nokey.sh",
                metadata: "extension.json",
            },
            HostDownloadsCase {
                hostname: "pr-12.nokey-simple.pages.dev",
                metadata: "extension.json",
            },
            HostDownloadsCase {
                hostname: "simple.meta-secret.io.example.com",
                metadata: "extension.json",
            },
            HostDownloadsCase {
                hostname: "xsimple.meta-secret.io",
                metadata: "extension.json",
            },
            HostDownloadsCase {
                hostname: "",
                metadata: "extension.json",
            },
        ] {
            assert_eq!(
                SimpleVaultHost::for_hostname(case.hostname)
                    .extension_metadata_file_name()
                    .to_string(),
                case.metadata,
                "{}",
                case.hostname
            );
        }
    }

    #[test]
    fn a_build_publishes_the_metadata_file_its_vault_host_offers() -> anyhow::Result<()> {
        for known in KnownSimpleVault::ALL {
            for input in [known.name(), known.base_url()] {
                assert_eq!(
                    input
                        .parse::<SimpleVaultTarget>()?
                        .extension_metadata_file_name(),
                    SimpleVaultHost::for_hostname(known.hostname()).extension_metadata_file_name(),
                    "{input}"
                );
            }
        }
        assert_eq!(
            "https://pr-12.nokey-simple.pages.dev/"
                .parse::<SimpleVaultTarget>()?
                .extension_metadata_file_name()
                .to_string(),
            "extension.json"
        );
        Ok(())
    }

    struct PackageHostCase {
        input: &'static str,
        package_host: ExtensionPackageHost,
    }

    #[test]
    fn only_the_meta_secret_package_is_hosted_by_its_own_vault() -> anyhow::Result<()> {
        for case in [
            PackageHostCase {
                input: "nokey",
                package_host: ExtensionPackageHost::Site,
            },
            PackageHostCase {
                input: "localhost",
                package_host: ExtensionPackageHost::Site,
            },
            PackageHostCase {
                input: "https://pr-12.nokey-simple.pages.dev/",
                package_host: ExtensionPackageHost::Site,
            },
            PackageHostCase {
                input: "meta-secret",
                package_host: ExtensionPackageHost::SimpleVault,
            },
            PackageHostCase {
                input: "https://simple.meta-secret.io/",
                package_host: ExtensionPackageHost::SimpleVault,
            },
        ] {
            assert_eq!(
                case.input.parse::<SimpleVaultTarget>()?.package_host(),
                case.package_host,
                "{}",
                case.input
            );
        }
        for known in KnownSimpleVault::ALL {
            assert_eq!(
                SimpleVaultHost::for_hostname(known.hostname()).package_host(),
                known.package_host(),
                "{}",
                known.name()
            );
        }
        for hostname in [
            "simple.dev.nokey.sh",
            "pr-12.nokey-simple.pages.dev",
            "simple.meta-secret.io.example.com",
            "xsimple.meta-secret.io",
        ] {
            assert_eq!(
                SimpleVaultHost::for_hostname(hostname).package_host(),
                ExtensionPackageHost::Site,
                "{hostname}"
            );
        }
        assert_eq!(
            SimpleVaultHost::for_hostname("SIMPLE.META-SECRET.IO.").package_host(),
            ExtensionPackageHost::SimpleVault
        );
        Ok(())
    }

    #[test]
    fn production_builds_admit_only_named_vaults() -> anyhow::Result<()> {
        for known in KnownSimpleVault::ALL {
            for input in [known.name(), known.base_url()] {
                assert_eq!(
                    KnownSimpleVault::try_from(input.parse::<SimpleVaultTarget>()?),
                    Ok(known),
                    "{input}"
                );
            }
        }
        for input in [
            "https://pr-12.nokey-simple.pages.dev/",
            "http://127.0.0.1:5174/",
            "https://simple.dev.nokey.sh/",
            "https://attacker.example/",
        ] {
            let admission = KnownSimpleVault::try_from(input.parse::<SimpleVaultTarget>()?);
            assert_eq!(
                admission,
                Err(ProductionSimpleVaultTargetError {
                    base_url: SimpleVaultBaseUrl::try_from(input)?,
                }),
                "{input}"
            );
        }
        assert_eq!(
            KnownSimpleVault::try_from("https://attacker.example".parse::<SimpleVaultTarget>()?)
                .map_err(|error| error.to_string()),
            Err("A production extension build must target a named Simple vault (nokey, meta-secret, localhost), not \"https://attacker.example/\".".to_owned())
        );
        Ok(())
    }
}
