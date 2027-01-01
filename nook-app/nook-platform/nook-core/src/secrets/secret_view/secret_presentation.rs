#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{ListWebsiteHost, SecretListItem, SecretListItemData, WebsiteHost};
use crate::secrets::authenticator_issuer_hosts::{
    AuthenticatorHostResolution, AuthenticatorIssuerHosts, AuthenticatorIssuerHostsError,
    AuthenticatorWebsiteHostRequest,
};
use crate::vault_session::SecretPage;
use std::iter;

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    derive_more::From,
    serde::Serialize,
    tsify::Tsify,
)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct SecretGroupKey(String);

impl SecretGroupKey {
    pub(super) fn for_title(title: &str, unnamed: &str) -> Self {
        Self(match title.trim() {
            "" => unnamed.to_owned(),
            label => label.to_owned(),
        })
    }

    fn normalized_search_text(&self, fields: Vec<String>) -> String {
        let Self(key) = self;
        iter::once(key.to_lowercase())
            .chain(fields.into_iter().map(|field| field.to_lowercase()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn is_site(&self) -> bool {
        let Self(key) = self;
        key.contains('.')
    }

    fn best_anchor<'a>(
        &'a self,
        account: &str,
        anchors: &[(&SecretListItem, &'a Self)],
    ) -> &'a Self {
        let Self(key) = self;
        if self.is_site() || key.is_empty() {
            return self;
        }
        let brand = AuthenticatorIssuerHosts::normalize_lookup_key(key);
        let account = account.trim();
        anchors
            .iter()
            .copied()
            .filter(|(_, host)| host.matches_brand(&brand))
            .min_by_key(|(anchor, host)| {
                let Self(label) = *host;
                let matches_account = !account.is_empty()
                    && anchor.site_anchor_account().eq_ignore_ascii_case(account);
                (!matches_account, label.len(), *host)
            })
            .map_or(self, |(_, host)| host)
    }

    fn matches_brand(&self, brand: &str) -> bool {
        let Self(host) = self;
        if brand.len() < 2 || brand.contains('.') {
            return false;
        }
        host.split('.')
            .any(|label| label.eq_ignore_ascii_case(brand))
    }
}

/// Named request for matching a stored login host to a requesting origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginHostMatchRequest<'a> {
    pub website_url: &'a str,
    pub origin: &'a str,
}

impl LoginHostMatchRequest<'_> {
    #[must_use]
    pub fn assess(&self) -> super::LoginHostMatch {
        let Ok(secret_host) = super::LoginWebsiteHost::try_from(self.website_url) else {
            return super::LoginHostMatch::Unmatched;
        };
        let Ok(origin_host) = super::LoginWebsiteHost::try_from(self.origin) else {
            return super::LoginHostMatch::Unmatched;
        };
        secret_host.matches(&origin_host)
    }
}

/// Named request for deriving an authenticator's intrinsic grouping key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthenticatorGroupKeyRequest<'a> {
    pub website_url: &'a str,
    pub issuer: &'a str,
}

impl AuthenticatorGroupKeyRequest<'_> {
    pub fn website_host(
        &self,
    ) -> Result<AuthenticatorHostResolution, AuthenticatorIssuerHostsError> {
        let request = AuthenticatorWebsiteHostRequest {
            website_url: self.website_url,
            issuer: self.issuer,
        };
        if let AuthenticatorHostResolution::Resolved(host) = request.explicit_or_domain_host() {
            return Ok(AuthenticatorHostResolution::Resolved(host));
        }
        Ok(AuthenticatorIssuerHosts::require_bundled()?.resolve_website_host(request))
    }

    pub fn resolve(&self) -> Result<SecretGroupKey, AuthenticatorIssuerHostsError> {
        Ok(match self.website_host()? {
            AuthenticatorHostResolution::Resolved(host) => host.into(),
            AuthenticatorHostResolution::UnmappedIssuer => {
                SecretGroupKey(self.issuer.trim().to_owned())
            }
        })
    }
}

impl From<&SecretListItem> for nook_auth2::SecretTypeV1 {
    fn from(item: &SecretListItem) -> Self {
        match &item.data {
            SecretListItemData::Login { .. } => Self::Login,
            SecretListItemData::ApiKey { .. } => Self::ApiKey,
            SecretListItemData::SeedPhrase { .. } => Self::SeedPhrase,
            SecretListItemData::SecureNote { .. } => Self::SecureNote,
            SecretListItemData::Passkey { .. } => Self::Passkey,
            SecretListItemData::Authenticator { .. } => Self::Authenticator,
            SecretListItemData::CreditCard { .. } => Self::CreditCard,
            SecretListItemData::FileAttachment { .. } => Self::FileAttachment,
            SecretListItemData::Person(_) => Self::Person,
            SecretListItemData::Address(_) => Self::Address,
            SecretListItemData::IdentityDocument(_) => Self::IdentityDocument,
            SecretListItemData::InternationalAccount(_) => Self::InternationalAccount,
            SecretListItemData::DomesticAccount(_) => Self::DomesticAccount,
        }
    }
}

impl SecretListItem {
    /// Lowercase search projection containing only the fields intentionally
    /// included in the unlocked in-memory list/search catalog.
    #[must_use]
    pub fn normalized_search_text(&self) -> String {
        let mut fields = vec![self.summary(), self.id.to_string()];
        match &self.data {
            SecretListItemData::Login {
                website_url,
                username,
            } => {
                fields.push(website_url.clone());
                fields.push(username.clone());
            }
            SecretListItemData::ApiKey {
                website_url,
                expires_at,
            } => {
                fields.push(website_url.clone());
                if !expires_at.is_empty() {
                    fields.push(expires_at.clone());
                }
            }
            SecretListItemData::SeedPhrase { name, .. } => fields.push(name.clone()),
            SecretListItemData::SecureNote { title } => fields.push(title.clone()),
            SecretListItemData::Passkey {
                rp_id,
                rp_name,
                user_name,
                user_display_name,
            } => {
                fields.push(rp_id.clone());
                fields.push(rp_name.clone());
                fields.push(user_name.clone());
                fields.push(user_display_name.clone());
            }
            SecretListItemData::Authenticator {
                issuer,
                account,
                website_url,
                ..
            } => {
                fields.push(issuer.clone());
                fields.push(account.clone());
                fields.push(website_url.clone());
            }
            SecretListItemData::CreditCard {
                title,
                cardholder_name,
                last4,
                expiration_month,
                expiration_year,
            } => {
                fields.push(title.clone());
                fields.push(cardholder_name.clone());
                fields.push(last4.clone());
                fields.push(format!("{expiration_month}/{expiration_year}"));
            }
            SecretListItemData::FileAttachment {
                title,
                file_name,
                mime_type,
                ..
            } => {
                fields.push(title.clone());
                fields.push(file_name.clone());
                fields.push(mime_type.clone());
            }
            SecretListItemData::Person(item) => fields.extend(item.search_fields()),
            SecretListItemData::Address(item) => fields.extend(item.search_fields()),
            SecretListItemData::IdentityDocument(item) => fields.extend(item.search_fields()),
            SecretListItemData::InternationalAccount(item) => fields.extend(item.search_fields()),
            SecretListItemData::DomesticAccount(item) => fields.extend(item.search_fields()),
        }
        self.group_key().normalized_search_text(fields)
    }

    /// Normalized website host for URL-backed secrets.
    ///
    /// The browser receives an empty string when the item is not URL-backed or the stored
    /// value has no usable host.
    #[must_use = "use the normalized host or handle the issuer catalog error"]
    pub fn try_website_host(&self) -> Result<ListWebsiteHost, AuthenticatorIssuerHostsError> {
        match &self.data {
            SecretListItemData::Login { website_url, .. }
            | SecretListItemData::ApiKey { website_url, .. } => {
                Ok(WebsiteHost::try_from(website_url.as_str())
                    .map_or(ListWebsiteHost::Absent, ListWebsiteHost::Present))
            }
            SecretListItemData::Authenticator {
                website_url,
                issuer,
                ..
            } => AuthenticatorGroupKeyRequest {
                website_url,
                issuer,
            }
            .website_host()
            .map(|resolution| match resolution {
                AuthenticatorHostResolution::Resolved(host) => ListWebsiteHost::Present(host),
                AuthenticatorHostResolution::UnmappedIssuer => ListWebsiteHost::Absent,
            }),
            _ => Ok(ListWebsiteHost::Absent),
        }
    }

    #[must_use]
    pub fn website_host(&self) -> ListWebsiteHost {
        self.try_website_host().unwrap_or(ListWebsiteHost::Absent)
    }

    #[must_use]
    pub fn display_title(&self) -> String {
        match &self.data {
            SecretListItemData::Login { website_url, .. }
            | SecretListItemData::ApiKey { website_url, .. } => website_url.clone(),
            SecretListItemData::SeedPhrase { name, .. } => name.clone(),
            SecretListItemData::SecureNote { title }
            | SecretListItemData::CreditCard { title, .. }
            | SecretListItemData::FileAttachment { title, .. } => title.clone(),
            SecretListItemData::Passkey { rp_id, .. } => rp_id.clone(),
            SecretListItemData::Authenticator { issuer, .. } => issuer.clone(),
            SecretListItemData::Person(item) => item.display_title(),
            SecretListItemData::Address(item) => item.display_title(),
            SecretListItemData::IdentityDocument(item) => item.display_title(),
            SecretListItemData::InternationalAccount(item) => item.display_title(),
            SecretListItemData::DomesticAccount(item) => item.display_title(),
        }
    }

    #[must_use]
    pub fn group_key(&self) -> SecretGroupKey {
        match &self.data {
            SecretListItemData::Login { website_url, .. }
            | SecretListItemData::ApiKey { website_url, .. } => {
                WebsiteHost::try_from(website_url.as_str()).map_or_else(
                    |_| SecretGroupKey("No Website".to_owned()),
                    SecretGroupKey::from,
                )
            }
            SecretListItemData::SeedPhrase { name, .. } => {
                SecretGroupKey::for_title(name, "Unnamed Seed Phrase")
            }
            SecretListItemData::SecureNote { title } => {
                SecretGroupKey::for_title(title, "Unnamed Note")
            }
            SecretListItemData::Passkey { rp_id, .. } => SecretGroupKey(rp_id.clone()),
            SecretListItemData::Authenticator {
                website_url,
                issuer,
                ..
            } => AuthenticatorGroupKeyRequest {
                website_url,
                issuer,
            }
            .resolve()
            .unwrap_or_else(|_| SecretGroupKey(issuer.trim().to_owned())),
            SecretListItemData::CreditCard { title, .. } => {
                SecretGroupKey::for_title(title, "Unnamed Card")
            }
            SecretListItemData::FileAttachment {
                title, file_name, ..
            } => match title.trim() {
                "" => SecretGroupKey::for_title(file_name, "Unnamed File"),
                label => SecretGroupKey(label.to_owned()),
            },
            SecretListItemData::Person(item) => item.group_key(),
            SecretListItemData::Address(item) => item.group_key(),
            SecretListItemData::IdentityDocument(item) => item.group_key(),
            SecretListItemData::InternationalAccount(item) => item.group_key(),
            SecretListItemData::DomesticAccount(item) => item.group_key(),
        }
    }

    pub fn try_group_key(&self) -> Result<SecretGroupKey, AuthenticatorIssuerHostsError> {
        let SecretListItemData::Authenticator {
            website_url,
            issuer,
            ..
        } = &self.data
        else {
            return Ok(self.group_key());
        };
        AuthenticatorGroupKeyRequest {
            website_url,
            issuer,
        }
        .resolve()
    }

    #[must_use]
    pub fn summary(&self) -> String {
        match &self.data {
            SecretListItemData::Login {
                website_url,
                username,
            } => {
                if !username.trim().is_empty() {
                    username.trim().to_owned()
                } else if !website_url.trim().is_empty() {
                    website_url.trim().to_owned()
                } else {
                    "login".to_owned()
                }
            }
            SecretListItemData::ApiKey { website_url, .. } => {
                if website_url.trim().is_empty() {
                    "api-key".to_owned()
                } else {
                    website_url.trim().to_owned()
                }
            }
            SecretListItemData::SeedPhrase { name, .. } => name.trim().to_owned(),
            SecretListItemData::SecureNote { title } => title.trim().to_owned(),
            SecretListItemData::Passkey {
                user_name,
                user_display_name,
                ..
            } => {
                if user_display_name.trim().is_empty() {
                    user_name.trim().to_owned()
                } else {
                    user_display_name.trim().to_owned()
                }
            }
            SecretListItemData::Authenticator {
                issuer, account, ..
            } => {
                if account.trim().is_empty() {
                    issuer.trim().to_owned()
                } else {
                    account.trim().to_owned()
                }
            }
            SecretListItemData::CreditCard { last4, .. } => {
                if last4.is_empty() {
                    "credit-card".to_owned()
                } else {
                    format!("•••• {last4}")
                }
            }
            SecretListItemData::FileAttachment { file_name, .. } => file_name.trim().to_owned(),
            SecretListItemData::Person(item) => item.summary(),
            SecretListItemData::Address(item) => item.summary(),
            SecretListItemData::IdentityDocument(item) => item.summary(),
            SecretListItemData::InternationalAccount(item) => item.summary(),
            SecretListItemData::DomesticAccount(item) => item.summary(),
        }
    }

    fn site_anchor_account(&self) -> &str {
        match &self.data {
            SecretListItemData::Login { username, .. } => username.trim(),
            SecretListItemData::Passkey { user_name, .. } => user_name.trim(),
            SecretListItemData::Authenticator { account, .. } => account.trim(),
            _ => "",
        }
    }

    fn is_site_anchor(&self) -> bool {
        matches!(
            self.data,
            SecretListItemData::Login { .. }
                | SecretListItemData::ApiKey { .. }
                | SecretListItemData::Passkey { .. }
        )
    }
}

impl SecretPage {
    /// Resolve display group keys so brand authenticators cluster with site hosts.
    #[must_use = "use the resolved group keys or handle the issuer catalog error"]
    pub fn entity_group_keys(&self) -> Result<Vec<SecretGroupKey>, AuthenticatorIssuerHostsError> {
        let intrinsic = self
            .records
            .iter()
            .map(SecretListItem::try_group_key)
            .collect::<Result<Vec<_>, _>>()?;
        let anchors = self
            .records
            .iter()
            .zip(&intrinsic)
            .filter(|(item, key)| item.is_site_anchor() && key.is_site())
            .collect::<Vec<_>>();
        Ok(self
            .records
            .iter()
            .zip(&intrinsic)
            .map(|(item, key)| match &item.data {
                SecretListItemData::Authenticator { account, .. } => {
                    key.best_anchor(account, &anchors).clone()
                }
                _ => key.clone(),
            })
            .collect())
    }
}

#[cfg(test)]
#[allow(clippy::unnecessary_wraps)]
mod tests {
    use std::io;

    use super::*;
    use crate::SecretId;

    fn login_list_item() -> SecretListItem {
        SecretListItem {
            id: SecretId::from_vault_record("secret_test"),
            data: SecretListItemData::Login {
                website_url: "https://www.github.com/login".to_owned(),
                username: "alice".to_owned(),
            },
        }
    }

    fn entity_group_keys(items: &[SecretListItem]) -> Vec<SecretGroupKey> {
        SecretPage {
            records: items.to_vec(),
            total: items.len().into(),
            offset: 0.into(),
            limit: items.len().into(),
        }
        .entity_group_keys()
        .unwrap_or_else(|error| panic!("{error}"))
    }

    #[test]
    fn website_host_strips_url_credentials_query_and_fragment() -> anyhow::Result<()> {
        for (url, expected) in [
            ("https://example.com?next=/vault", "example.com"),
            ("https://user@example.com/", "example.com"),
            ("https://example.com/#vault", "example.com"),
            ("example.com/login", "example.com"),
        ] {
            let mut item = login_list_item();
            let SecretListItemData::Login { website_url, .. } = &mut item.data else {
                return Err(io::Error::other("expected login item").into());
            };
            *website_url = url.to_owned();
            assert_eq!(
                item.website_host(),
                ListWebsiteHost::Present(WebsiteHost::try_from(expected)?),
                "{url}"
            );
        }
        Ok(())
    }

    #[test]
    fn list_item_reports_no_host_for_malformed_login_url() -> anyhow::Result<()> {
        let mut item = login_list_item();
        let SecretListItemData::Login { website_url, .. } = &mut item.data else {
            return Err(io::Error::other("expected login item").into());
        };
        *website_url = "https://".to_owned();
        assert_eq!(item.website_host(), ListWebsiteHost::Absent);
        assert_eq!(item.group_key(), SecretGroupKey("No Website".to_owned()));
        Ok(())
    }

    #[test]
    fn website_host_normalization_rejects_empty_and_malformed_values() {
        assert!(WebsiteHost::try_from("").is_err());
        assert!(WebsiteHost::try_from("https://").is_err());
    }

    #[test]
    fn authenticator_group_key_uses_url_issuer_host_and_popular_map() {
        assert_eq!(
            AuthenticatorGroupKeyRequest {
                website_url: "https://www.custom.example/login",
                issuer: "OpenAI",
            }
            .resolve()
            .unwrap_or_else(|error| panic!("bundled issuer catalog: {error}")),
            SecretGroupKey("custom.example".to_owned())
        );
        assert_eq!(
            AuthenticatorGroupKeyRequest {
                website_url: "",
                issuer: "https://www.namecheap.com",
            }
            .resolve()
            .unwrap_or_else(|error| panic!("bundled issuer catalog: {error}")),
            SecretGroupKey("namecheap.com".to_owned())
        );
        assert_eq!(
            AuthenticatorGroupKeyRequest {
                website_url: "",
                issuer: "namecheap.com",
            }
            .resolve()
            .unwrap_or_else(|error| panic!("bundled issuer catalog: {error}")),
            SecretGroupKey("namecheap.com".to_owned())
        );
        assert_eq!(
            AuthenticatorGroupKeyRequest {
                website_url: "",
                issuer: "OpenAI",
            }
            .resolve()
            .unwrap_or_else(|error| panic!("bundled issuer catalog: {error}")),
            SecretGroupKey("openai.com".to_owned())
        );
        assert_eq!(
            AuthenticatorGroupKeyRequest {
                website_url: "",
                issuer: "Namecheap",
            }
            .resolve()
            .unwrap_or_else(|error| panic!("bundled issuer catalog: {error}")),
            SecretGroupKey("namecheap.com".to_owned())
        );
        assert_eq!(
            AuthenticatorGroupKeyRequest {
                website_url: "",
                issuer: "Totally Unknown Service",
            }
            .resolve()
            .unwrap_or_else(|error| panic!("bundled issuer catalog: {error}")),
            SecretGroupKey("Totally Unknown Service".to_owned())
        );
    }

    #[test]
    fn resolve_entity_group_keys_clusters_brand_authenticator_with_site_host() {
        let items = vec![
            SecretListItem {
                id: SecretId::from_vault_record("secret_login"),
                data: SecretListItemData::Login {
                    website_url: "https://www.namecheap.com/".to_owned(),
                    username: "bynull".to_owned(),
                },
            },
            SecretListItem {
                id: SecretId::from_vault_record("secret_totp"),
                data: SecretListItemData::Authenticator {
                    issuer: "Namecheap".to_owned(),
                    account: "bynull".to_owned(),
                    website_url: String::new(),
                    backup_code_count: 0.into(),
                },
            },
        ];
        assert_eq!(
            entity_group_keys(&items),
            vec![
                SecretGroupKey("namecheap.com".to_owned()),
                SecretGroupKey("namecheap.com".to_owned())
            ]
        );
    }

    #[test]
    fn resolve_entity_group_keys_prefers_account_matched_host() {
        let items = vec![
            SecretListItem {
                id: SecretId::from_vault_record("secret_login_a"),
                data: SecretListItemData::Login {
                    website_url: "https://accounts.google.com".to_owned(),
                    username: "other@example.com".to_owned(),
                },
            },
            SecretListItem {
                id: SecretId::from_vault_record("secret_login_b"),
                data: SecretListItemData::Login {
                    website_url: "https://google.com".to_owned(),
                    username: "alice@example.com".to_owned(),
                },
            },
            SecretListItem {
                id: SecretId::from_vault_record("secret_totp"),
                data: SecretListItemData::Authenticator {
                    issuer: "Google".to_owned(),
                    account: "alice@example.com".to_owned(),
                    website_url: String::new(),
                    backup_code_count: 0.into(),
                },
            },
        ];
        assert_eq!(
            entity_group_keys(&items),
            vec![
                SecretGroupKey("accounts.google.com".to_owned()),
                SecretGroupKey("google.com".to_owned()),
                SecretGroupKey("google.com".to_owned()),
            ]
        );
    }

    #[test]
    fn resolve_entity_group_keys_leaves_unmatched_brand_authenticator() {
        let items = vec![SecretListItem {
            id: SecretId::from_vault_record("secret_totp"),
            data: SecretListItemData::Authenticator {
                issuer: "Totally Unknown Service".to_owned(),
                account: "bynull".to_owned(),
                website_url: String::new(),
                backup_code_count: 0.into(),
            },
        }];
        assert_eq!(
            entity_group_keys(&items),
            vec![SecretGroupKey("Totally Unknown Service".to_owned())]
        );
    }
}
