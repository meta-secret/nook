//! Requests accepted by the hosted Bitwarden V1 personal vault importer.
use super::{BitwardenDirectImportError, MAX_PRELOGIN_BYTES, MAX_SYNC_BYTES};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Copy)]
pub enum Region {
    Us,
    Eu,
}

/// Maximum body length at the streaming HTTP boundary.
pub struct ResponseLimit(usize);
impl From<ResponseLimit> for usize {
    fn from(limit: ResponseLimit) -> Self {
        limit.0
    }
}

#[derive(Clone, Copy)]
pub enum Endpoint {
    Prelogin,
    Token,
    Sync,
}

impl Endpoint {
    #[must_use]
    pub fn url(self, region: Region) -> &'static str {
        use Region::{Eu, Us};
        match (self, region) {
            (Self::Prelogin, Us) => "https://identity.bitwarden.com/accounts/prelogin/password",
            (Self::Prelogin, Eu) => "https://identity.bitwarden.eu/accounts/prelogin/password",
            (Self::Token, Us) => "https://identity.bitwarden.com/connect/token",
            (Self::Token, Eu) => "https://identity.bitwarden.eu/connect/token",
            (Self::Sync, Us) => "https://api.bitwarden.com/sync?excludeDomains=true",
            (Self::Sync, Eu) => "https://api.bitwarden.eu/sync?excludeDomains=true",
        }
    }

    #[must_use]
    pub const fn byte_limit(self) -> ResponseLimit {
        ResponseLimit(match self {
            Self::Prelogin => MAX_PRELOGIN_BYTES,
            Self::Token => 64 * 1024,
            Self::Sync => MAX_SYNC_BYTES,
        })
    }

    #[must_use]
    pub const fn method(self) -> &'static str {
        match self {
            Self::Prelogin | Self::Token => "POST",
            Self::Sync => "GET",
        }
    }
}

#[derive(Serialize)]
pub struct PasswordPrelogin<'a> {
    pub email: &'a str,
}

/// The local master password is intentionally absent from the wire contract.
pub struct PersonalKeyRequest<'a> {
    pub client_id: &'a str,
    pub client_secret: &'a str,
    pub device_id: &'a str,
}

impl<'a> PersonalKeyRequest<'a> {
    /// # Errors
    /// Rejects an empty, unbounded or non-personal key before the token request.
    pub fn form_fields(
        self,
    ) -> Result<impl Iterator<Item = (&'static str, &'a str)>, BitwardenDirectImportError> {
        if self
            .client_id
            .strip_prefix("user.")
            .is_none_or(str::is_empty)
            || self.client_id.len() > 256
            || self.client_secret.is_empty()
            || self.client_secret.len() > 4096
        {
            return Err(BitwardenDirectImportError::InvalidResponse);
        }
        Ok([
            ("grant_type", "client_credentials"),
            ("scope", "api"),
            ("client_id", self.client_id),
            ("client_secret", self.client_secret),
            ("deviceType", "2"),
            ("deviceName", "Nook browser extension"),
            ("deviceIdentifier", self.device_id),
        ]
        .into_iter())
    }

    pub fn headers(version: &str) -> impl Iterator<Item = (&'static str, &str)> {
        [
            ("Bitwarden-Client-Version", version),
            ("Bitwarden-Client-Name", "Nook"),
            ("Device-Type", "2"),
        ]
        .into_iter()
    }
}

#[derive(Deserialize, Zeroize)]
#[zeroize(drop)]
struct TokenResponse {
    access_token: String,
    token_type: String,
}

/// Only a nonempty bearer token may authorize a sync request.
#[derive(Deserialize)]
#[serde(try_from = "TokenResponse")]
pub struct PersonalToken(Zeroizing<String>);

impl TryFrom<TokenResponse> for PersonalToken {
    type Error = BitwardenDirectImportError;
    fn try_from(response: TokenResponse) -> Result<Self, Self::Error> {
        if response.access_token.is_empty() || !response.token_type.eq_ignore_ascii_case("bearer") {
            return Err(BitwardenDirectImportError::InvalidResponse);
        }
        Ok(Self(Zeroizing::new(format!(
            "Bearer {}",
            response.access_token
        ))))
    }
}

impl PersonalToken {
    #[must_use]
    pub fn authorization(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::{Endpoint, PersonalKeyRequest, PersonalToken, Region};

    #[test]
    fn endpoints_bind_each_region_to_the_provider_origins() {
        for (region, suffix) in [(Region::Us, "com"), (Region::Eu, "eu")] {
            assert_eq!(
                Endpoint::Token.url(region),
                format!("https://identity.bitwarden.{suffix}/connect/token")
            );
            assert_eq!(
                Endpoint::Prelogin.url(region),
                format!("https://identity.bitwarden.{suffix}/accounts/prelogin/password")
            );
            assert_eq!(
                Endpoint::Sync.url(region),
                format!("https://api.bitwarden.{suffix}/sync?excludeDomains=true")
            );
        }
        assert_eq!(Endpoint::Sync.method(), "GET");
        assert_eq!(Endpoint::Token.method(), "POST");
        assert_eq!(Endpoint::Prelogin.method(), "POST");
        assert_eq!(
            usize::from(Endpoint::Sync.byte_limit()),
            super::MAX_SYNC_BYTES
        );
        assert_eq!(
            usize::from(Endpoint::Prelogin.byte_limit()),
            super::MAX_PRELOGIN_BYTES
        );
        assert_eq!(usize::from(Endpoint::Token.byte_limit()), 64 * 1024);
    }

    #[test]
    fn rejects_non_personal_keys_and_invalid_token_types() -> anyhow::Result<()> {
        for client_id in ["organization.example", "user.", ""] {
            assert!(
                PersonalKeyRequest {
                    client_id,
                    client_secret: "dummy",
                    device_id: "test"
                }
                .form_fields()
                .is_err()
            );
        }
        let fields = PersonalKeyRequest {
            client_id: "user.fixture",
            client_secret: "dummy",
            device_id: "test",
        }
        .form_fields()?
        .collect::<Vec<_>>();
        assert!(fields.contains(&("client_id", "user.fixture")));
        assert!(fields.contains(&("scope", "api")));
        assert!(
            PersonalKeyRequest::headers("3.5.1")
                .any(|pair| pair == ("Bitwarden-Client-Version", "3.5.1"))
        );
        for (token_type, access_token) in [("Basic", "test"), ("Bearer", "")] {
            let response = serde_json::json!({"token_type":token_type,"access_token":access_token});
            assert!(serde_json::from_value::<PersonalToken>(response).is_err());
        }
        let token: PersonalToken =
            serde_json::from_str(r#"{"access_token":"test","token_type":"bearer"}"#)?;
        assert_eq!(token.authorization(), "Bearer test");
        Ok(())
    }
}
