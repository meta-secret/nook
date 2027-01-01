//! Display hosts and the login-origin decision for a saved website.
use super::{LoginHostMatch, LoginWebsiteHost, SecretGroupKey, Url};
use crate::{AuthenticatorSecret, TotpAlgorithm, TotpDigits, TotpPeriod, TotpSecret};
use nook_companion_core::{SiteSecretSavedHost, SiteSecretTitle};
use serde::{Serialize, Serializer};
use tsify::Tsify;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct WebsiteHost(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("website value has no valid host")]
pub struct WebsiteHostError;

impl TryFrom<&str> for WebsiteHost {
    type Error = WebsiteHostError;

    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        let value = raw.trim();
        if value.is_empty() {
            return Err(WebsiteHostError);
        }

        let host = Url::parse(value)
            .or_else(|error| {
                if value.contains("://") {
                    Err(error)
                } else {
                    Url::parse(&format!("https://{value}"))
                }
            })
            .ok()
            .and_then(|url| url.host_str().map(ToOwned::to_owned))
            .unwrap_or_default()
            .trim_start_matches("www.")
            .to_owned();
        if host.is_empty() {
            Err(WebsiteHostError)
        } else {
            Ok(Self(host))
        }
    }
}

/// Catalog entries are preassigned hosts. Preserve spelling after trimming.
#[derive(derive_more::From)]
pub(in crate::secrets) struct CatalogWebsiteHost<'a>(&'a str);

impl TryFrom<CatalogWebsiteHost<'_>> for WebsiteHost {
    type Error = WebsiteHostError;

    fn try_from(CatalogWebsiteHost(host): CatalogWebsiteHost<'_>) -> Result<Self, Self::Error> {
        match host.trim() {
            "" => Err(WebsiteHostError),
            host => Ok(Self(host.to_owned())),
        }
    }
}

impl WebsiteHost {
    pub(in crate::secrets) fn apply_inferred_website(
        &self,
        authenticator: &mut AuthenticatorSecret,
    ) {
        let Self(host) = self;
        authenticator.website_url = format!("https://{host}");
    }

    /// The catalog may supply a domain rather than a URL. Apply the same
    /// origin policy and normalization as a saved website in either case.
    pub(crate) fn match_login_origin(&self, origin: &LoginWebsiteHost) -> SavedWebsiteMatch {
        let Self(saved) = self;
        SavedWebsiteRequest { saved, origin }.assess()
    }

    /// A manual setup key uses the page issuer and the interoperable
    /// SHA-1, six-digit, thirty-second defaults with no account label.
    pub(in crate::secrets) fn enroll_setup_key(&self, secret: TotpSecret) -> AuthenticatorSecret {
        let Self(issuer) = self;
        AuthenticatorSecret {
            issuer: issuer.clone(),
            account: String::new(),
            website_url: String::new(),
            secret,
            algorithm: TotpAlgorithm::Sha1,
            digits: TotpDigits::Six,
            period: TotpPeriod::default(),
            backup_codes: Vec::new(),
        }
    }
}

impl From<WebsiteHost> for SiteSecretSavedHost {
    fn from(WebsiteHost(host): WebsiteHost) -> Self {
        Self::from(host)
    }
}

impl From<WebsiteHost> for SiteSecretTitle {
    fn from(WebsiteHost(host): WebsiteHost) -> Self {
        Self::from(host)
    }
}

impl From<WebsiteHost> for SecretGroupKey {
    fn from(WebsiteHost(host): WebsiteHost) -> Self {
        Self::from(host)
    }
}

/// A missing website is displayed as an empty string, never admitted as a host.
#[derive(Debug, Clone, PartialEq, Eq, Tsify)]
#[tsify(type = "string")]
pub enum ListWebsiteHost {
    Present(WebsiteHost),
    Absent,
}

impl Serialize for ListWebsiteHost {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Present(host) => host.serialize(serializer),
            Self::Absent => serializer.serialize_str(""),
        }
    }
}

/// Whether a saved website belongs to the requesting site, with its display host.
pub(crate) enum SavedWebsiteMatch {
    Matched(WebsiteHost),
    Unmatched,
}

/// One saved website assessed against the requesting site's host.
pub(crate) struct SavedWebsiteRequest<'a> {
    pub(crate) saved: &'a str,
    pub(crate) origin: &'a LoginWebsiteHost,
}

impl SavedWebsiteRequest<'_> {
    /// The registrable-domain login policy; unparsable saved websites never match.
    pub(crate) fn assess(&self) -> SavedWebsiteMatch {
        let Ok(website_host) = WebsiteHost::try_from(self.saved) else {
            return SavedWebsiteMatch::Unmatched;
        };
        let Ok(login_host) = LoginWebsiteHost::try_from(self.saved) else {
            return SavedWebsiteMatch::Unmatched;
        };
        match login_host.matches(self.origin) {
            LoginHostMatch::Matched => SavedWebsiteMatch::Matched(website_host),
            LoginHostMatch::Unmatched => SavedWebsiteMatch::Unmatched,
        }
    }
}
