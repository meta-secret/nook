//! Requests accepted by the hosted Bitwarden V1 personal vault importer.
use super::{BitwardenDirectImportError, MAX_PRELOGIN_BYTES, MAX_SYNC_BYTES, Profile, ProviderId};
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

/// Only the verified sync profile can supply an address for KDF discovery.
#[derive(Serialize, Zeroize)]
#[zeroize(drop)]
pub struct PasswordPrelogin {
    email: String,
}

#[derive(Deserialize)]
struct SyncIdentity {
    profile: Profile,
}

impl PasswordPrelogin {
    /// # Errors
    /// Rejects invalid, unsupported or mismatched profiles before contacting prelogin.
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: borrows the encrypted provider sync response bytes"
        )
    )]
    pub fn from_sync(
        client_id: &str,
        sync_json: &[u8],
    ) -> Result<Self, BitwardenDirectImportError> {
        if sync_json.len() > MAX_SYNC_BYTES {
            return Err(BitwardenDirectImportError::InvalidResponse);
        }
        // Ignore ciphers during discovery. The full parser repeats the account check
        // immediately before deriving a key from the same encrypted snapshot.
        let identity: SyncIdentity = serde_json::from_slice(sync_json)
            .map_err(|_| BitwardenDirectImportError::InvalidResponse)?;
        let account = identity.profile.match_account(client_id)?;
        identity.profile.wrapped_key()?;
        Ok(Self {
            email: account.email,
        })
    }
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
            .and_then(ProviderId::parse)
            .is_none()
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
        // RFC 6750 b64token allows JWT separators and trailing padding only.
        let token = response.access_token.trim_end_matches('=');
        if token.is_empty()
            || !token.bytes().all(|byte| {
                byte.is_ascii_alphanumeric()
                    || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'+' | b'/')
            })
            || !response.token_type.eq_ignore_ascii_case("bearer")
        {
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
    use super::{Endpoint, PasswordPrelogin, PersonalKeyRequest, PersonalToken, Region};
    use serde_json::json;

    const ID: &str = "7bdd08a2-280d-4dd0-8c5f-1987b22c3010";
    const CLIENT_ID: &str = "user.7bdd08a2-280d-4dd0-8c5f-1987b22c3010";

    #[test]
    fn prelogin_serializes_only_the_bound_normalized_address() -> anyhow::Result<()> {
        let sync = json!({"profile":{"id":ID,"email":" Alice@Example.COM ","key":"2.synthetic"},"ciphers":[]});
        let bytes = serde_json::to_vec(&sync)?;
        let request = PasswordPrelogin::from_sync(CLIENT_ID, &bytes)?;
        assert_eq!(
            serde_json::to_value(request)?,
            json!({"email":"alice@example.com"})
        );
        assert!(
            PasswordPrelogin::from_sync("user.7bdd08a2-280d-4dd0-8c5f-1987b22c3011", &bytes)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn unusable_profiles_cannot_produce_a_prelogin_request() -> anyhow::Result<()> {
        for email in [
            "",
            "no-domain",
            "a@b@c.d",
            "a@b..c",
            "a@example.com\r\n",
            &"x".repeat(257),
        ] {
            let sync = json!({"profile":{"id":ID,"email":email,"key":"2.synthetic"}});
            assert!(PasswordPrelogin::from_sync(CLIENT_ID, &serde_json::to_vec(&sync)?).is_err());
        }
        for profile in [
            json!({"id":ID,"key":"2.synthetic"}),
            json!({"id":ID,"email":"alice@example.com","key":"2.synthetic","usesKeyConnector":true}),
            json!({"id":ID,"email":"alice@example.com","key":"2.synthetic","accountKeys":{"securityState":{}}}),
            json!({"id":ID,"email":"alice@example.com"}),
        ] {
            let bytes = serde_json::to_vec(&json!({"profile":profile}))?;
            assert!(PasswordPrelogin::from_sync(CLIENT_ID, &bytes).is_err());
        }
        Ok(())
    }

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
        for client_id in [
            "organization.example",
            "user.",
            "",
            "user.fixture",
            "user.00000000-0000-0000-0000-000000000000",
        ] {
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
            client_id: CLIENT_ID,
            client_secret: "dummy",
            device_id: "test",
        }
        .form_fields()?
        .collect::<Vec<_>>();
        assert!(fields.contains(&("client_id", CLIENT_ID)));
        assert!(fields.contains(&("scope", "api")));
        assert!(
            PersonalKeyRequest::headers("3.5.1")
                .any(|pair| pair == ("Bitwarden-Client-Version", "3.5.1"))
        );
        for (token_type, access_token) in [
            ("Basic", "test"),
            ("Bearer", ""),
            ("Bearer", "a b"),
            ("Bearer", "abc\r\n"),
            ("Bearer", "a=b"),
            ("Bearer", "==="),
        ] {
            let response = serde_json::json!({"token_type":token_type,"access_token":access_token});
            assert!(serde_json::from_value::<PersonalToken>(response).is_err());
        }
        let token: PersonalToken =
            serde_json::from_str(r#"{"access_token":"abc.def-G_h.i~+/==","token_type":"bEaReR"}"#)?;
        assert_eq!(token.authorization(), "Bearer abc.def-G_h.i~+/==");
        Ok(())
    }
}
