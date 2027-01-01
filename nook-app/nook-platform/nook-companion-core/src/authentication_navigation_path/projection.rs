//! Pathname-only bounded projection for non-authorizing outcome evidence.
use super::AuthenticationNavigationPath;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(try_from = "String")]
#[tsify(type = "string")]
pub struct AuthenticationOutcomePathname(String);

impl Serialize for AuthenticationOutcomePathname {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(pathname) = self;
        serializer.serialize_str(pathname)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AuthenticationOutcomePathnameError {
    #[error("pathname exceeds the supported UTF-8 bound")]
    TooLong,
    #[error("pathname must contain only an absolute path without query or fragment")]
    NotPathname,
}
impl AuthenticationOutcomePathname {
    const MAX_BYTES: usize = 4096;
}
impl TryFrom<String> for AuthenticationOutcomePathname {
    type Error = AuthenticationOutcomePathnameError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.len() {
            0..=Self::MAX_BYTES => {}
            _ => return Err(AuthenticationOutcomePathnameError::TooLong),
        }
        if !value.starts_with('/') || value.contains(['?', '#']) {
            return Err(AuthenticationOutcomePathnameError::NotPathname);
        }
        Ok(Self(value))
    }
}
#[derive(Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationNavigationPathRequest {
    pathname: AuthenticationOutcomePathname,
}
#[derive(Debug, Serialize, Deserialize, Tsify, PartialEq, Eq)]
pub enum AuthenticationNavigationPathObservation {
    Authentication,
    Unrelated,
}
impl From<bool> for AuthenticationNavigationPathObservation {
    fn from(value: bool) -> Self {
        if value {
            Self::Authentication
        } else {
            Self::Unrelated
        }
    }
}
impl From<AuthenticationOutcomePathname> for AuthenticationNavigationPathObservation {
    fn from(AuthenticationOutcomePathname(pathname): AuthenticationOutcomePathname) -> Self {
        AuthenticationNavigationPath::from(pathname.as_str())
            .has_authentication_segment()
            .into()
    }
}
#[derive(Debug, Serialize, Deserialize, Tsify, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationNavigationPathProjection {
    observation: AuthenticationNavigationPathObservation,
}
impl From<AuthenticationNavigationPathRequest> for AuthenticationNavigationPathProjection {
    fn from(request: AuthenticationNavigationPathRequest) -> Self {
        Self {
            observation: request.pathname.into(),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn action_projection_navigation_preserves_segment_classification() -> anyhow::Result<()> {
        for (pathname, expected) in [
            (
                "/account/login",
                AuthenticationNavigationPathObservation::Authentication,
            ),
            (
                "/account/login-more",
                AuthenticationNavigationPathObservation::Unrelated,
            ),
            ("/", AuthenticationNavigationPathObservation::Unrelated),
            (
                "/é//SIGN-IN/",
                AuthenticationNavigationPathObservation::Authentication,
            ),
        ] {
            let request = AuthenticationNavigationPathRequest {
                pathname: pathname.to_owned().try_into()?,
            };
            let encoded = serde_json::to_string(&request)?;
            assert_eq!(encoded, format!(r#"{{"pathname":"{pathname}"}}"#));
            let decoded: AuthenticationNavigationPathRequest = serde_json::from_str(&encoded)?;
            assert_eq!(
                AuthenticationNavigationPathProjection::from(decoded).observation,
                expected
            );
        }
        Ok(())
    }
    #[test]
    fn action_projection_navigation_rejects_oversize_utf8_query_and_fragment() {
        let exact = format!("/{}a", "é".repeat(2047));
        assert_eq!(exact.len(), 4096);
        assert!(AuthenticationOutcomePathname::try_from(exact.clone()).is_ok());
        assert!(AuthenticationOutcomePathname::try_from(format!("{exact}x")).is_err());
        for pathname in [
            "/login?next=home",
            "/login#fragment",
            "https://example.test/login",
            "login",
            "",
        ] {
            assert!(AuthenticationOutcomePathname::try_from(pathname.to_owned()).is_err());
        }
        assert!(
            serde_json::from_str::<AuthenticationNavigationPathRequest>(r#"{"pathname":17}"#)
                .is_err()
        );
        assert!(
            serde_json::from_str::<AuthenticationNavigationPathRequest>(
                r#"{"pathname":"/","query":"login"}"#
            )
            .is_err()
        );
    }
}
