//! Decide whether a captured website login should be created, updated, or skipped.
//!
//! Browser companions capture username/password only after a form submit and ask
//! this module which vault write, if any, is appropriate. Secrets never leave the
//! Rust/WASM boundary except as a one-shot capture payload for an explicit Save.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::{LoginHostMatch, LoginSecret, LoginWebsiteHost, SecretId, WebsiteHostError};

/// Candidate login already stored for the requesting origin.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WebsiteLoginSaveCandidate<'a> {
    pub secret_id: &'a SecretId,
    pub login: &'a LoginSecret,
}

/// Untrusted form inputs borrowed for this decision only.
pub struct WebsiteLoginSaveRequest<'a> {
    pub origin: &'a str,
    pub username: &'a str,
    pub password: &'a str,
    pub candidates: &'a [WebsiteLoginSaveCandidate<'a>],
}

/// Policy outcome for a consented website-login save offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebsiteLoginSaveDecision {
    /// No matching login exists; create a new secret.
    Create,
    /// Same host + username exists with a different password; replace it.
    Update { secret_id: SecretId },
    /// Exact login already stored; do not offer another write.
    AlreadySaved { secret_id: SecretId },
    /// Username or password missing/invalid for a durable login record.
    Invalid,
}

struct CapturedUsername<'a>(&'a str);
struct CapturedPassword<'a>(&'a str);

impl<'a> TryFrom<&'a str> for CapturedUsername<'a> {
    type Error = CaptureRejection;

    fn try_from(raw: &'a str) -> Result<Self, Self::Error> {
        match raw.trim() {
            "" => Err(CaptureRejection::Username),
            username => Ok(Self(username)),
        }
    }
}

impl<'a> TryFrom<&'a str> for CapturedPassword<'a> {
    type Error = CaptureRejection;

    fn try_from(raw: &'a str) -> Result<Self, Self::Error> {
        match raw {
            "" => Err(CaptureRejection::Password),
            password => Ok(Self(password)),
        }
    }
}

impl CapturedUsername<'_> {
    fn account<'a>(&self, candidate: &WebsiteLoginSaveCandidate<'a>) -> AccountMatch<'a> {
        let Self(username) = self;
        match candidate.login.username.trim() {
            saved if saved == *username => AccountMatch::Same(*candidate),
            _ => AccountMatch::Other,
        }
    }
}

enum AccountMatch<'a> {
    Same(WebsiteLoginSaveCandidate<'a>),
    Other,
}

impl CapturedPassword<'_> {
    fn compare<'a>(&self, candidate: WebsiteLoginSaveCandidate<'a>) -> StoredMatch<'a> {
        let Self(password) = self;
        match &candidate.login.password {
            saved if saved == *password => StoredMatch::Exact(candidate.secret_id),
            _ => StoredMatch::Changed(candidate.secret_id),
        }
    }
}

/// Only an admitted capture can be compared to stored credentials. Retain
/// the canonical host so that origin parsing does not repeat per candidate.
struct AdmittedCapture<'a> {
    origin: LoginWebsiteHost,
    username: CapturedUsername<'a>,
    password: CapturedPassword<'a>,
    candidates: &'a [WebsiteLoginSaveCandidate<'a>],
}

#[derive(Debug, thiserror::Error)]
enum CaptureRejection {
    #[error("missing account")]
    Username,
    #[error("missing credential")]
    Password,
    #[error("invalid website")]
    Origin(#[from] WebsiteHostError),
}

impl<'a> TryFrom<WebsiteLoginSaveRequest<'a>> for AdmittedCapture<'a> {
    type Error = CaptureRejection;

    fn try_from(request: WebsiteLoginSaveRequest<'a>) -> Result<Self, Self::Error> {
        let username = CapturedUsername::try_from(request.username)?;
        let password = CapturedPassword::try_from(request.password)?;
        let origin = LoginWebsiteHost::try_from(request.origin)?;
        Ok(Self {
            origin,
            username,
            password,
            candidates: request.candidates,
        })
    }
}

enum StoredMatch<'a> {
    Unrelated,
    Changed(&'a SecretId),
    Exact(&'a SecretId),
}

impl<'a> AdmittedCapture<'a> {
    fn compare(&self, candidate: &WebsiteLoginSaveCandidate<'a>) -> StoredMatch<'a> {
        let Ok(stored) = LoginWebsiteHost::try_from(candidate.login.website_url.as_str()) else {
            return StoredMatch::Unrelated;
        };
        let LoginHostMatch::Matched = stored.matches(&self.origin) else {
            return StoredMatch::Unrelated;
        };
        match self.username.account(candidate) {
            AccountMatch::Same(account) => self.password.compare(account),
            AccountMatch::Other => StoredMatch::Unrelated,
        }
    }

    fn select(self) -> WebsiteLoginSaveDecision {
        let mut decision = WebsiteLoginSaveDecision::Create;
        for candidate in self.candidates {
            match self.compare(candidate) {
                StoredMatch::Unrelated => {}
                StoredMatch::Changed(id) => {
                    decision = WebsiteLoginSaveDecision::Update {
                        secret_id: id.clone(),
                    }
                }
                StoredMatch::Exact(id) => {
                    return WebsiteLoginSaveDecision::AlreadySaved {
                        secret_id: id.clone(),
                    };
                }
            }
        }
        decision
    }
}

impl WebsiteLoginSaveRequest<'_> {
    #[must_use]
    pub fn decide(self) -> WebsiteLoginSaveDecision {
        match AdmittedCapture::try_from(self) {
            Ok(capture) => capture.select(),
            Err(
                CaptureRejection::Username
                | CaptureRejection::Password
                | CaptureRejection::Origin(_),
            ) => WebsiteLoginSaveDecision::Invalid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use WebsiteLoginSaveDecision::{AlreadySaved, Create, Invalid, Update};

    struct StoredLogin {
        id: SecretId,
        login: LoginSecret,
    }

    impl StoredLogin {
        fn alice(password: &str) -> anyhow::Result<Self> {
            Ok(Self {
                id: SecretId::generate()?,
                login: LoginSecret {
                    website_url: "https://www.example.com/login".to_owned(),
                    username: "alice".to_owned(),
                    password: password.to_owned(),
                    notes: String::new(),
                },
            })
        }
    }

    impl<'a> From<&'a StoredLogin> for WebsiteLoginSaveCandidate<'a> {
        fn from(stored: &'a StoredLogin) -> Self {
            Self {
                secret_id: &stored.id,
                login: &stored.login,
            }
        }
    }

    #[test]
    fn rejects_incomplete_captures_before_consulting_saved_logins() -> anyhow::Result<()> {
        let saved = StoredLogin::alice("old")?;
        let candidates = [WebsiteLoginSaveCandidate::from(&saved)];
        let capture = WebsiteLoginSaveRequest {
            origin: "https://example.com",
            username: "alice",
            password: "password",
            candidates: &candidates,
        };
        assert_eq!(
            WebsiteLoginSaveRequest {
                username: "  ",
                ..capture
            }
            .decide(),
            Invalid
        );
        assert_eq!(
            WebsiteLoginSaveRequest {
                password: "",
                ..capture
            }
            .decide(),
            Invalid
        );
        assert_eq!(
            WebsiteLoginSaveRequest {
                origin: "",
                candidates: &[],
                ..capture
            }
            .decide(),
            Invalid
        );
        Ok(())
    }

    #[test]
    fn exact_password_precedes_the_last_update_for_the_same_site_and_account() -> anyhow::Result<()>
    {
        let first = StoredLogin::alice(" password ")?;
        let second = StoredLogin::alice("other")?;
        let candidates = [
            WebsiteLoginSaveCandidate::from(&first),
            WebsiteLoginSaveCandidate::from(&second),
        ];
        let capture = WebsiteLoginSaveRequest {
            origin: "https://example.com",
            username: " alice ",
            password: " password ",
            candidates: &candidates,
        };
        assert_eq!(
            WebsiteLoginSaveRequest {
                username: "bob",
                password: " ",
                ..capture
            }
            .decide(),
            Create
        );
        assert_eq!(
            WebsiteLoginSaveRequest {
                origin: "https://other.example",
                ..capture
            }
            .decide(),
            Create
        );
        assert_eq!(
            WebsiteLoginSaveRequest {
                password: "password",
                ..capture
            }
            .decide(),
            Update {
                secret_id: second.id.clone()
            }
        );
        assert_eq!(
            capture.decide(),
            AlreadySaved {
                secret_id: first.id
            }
        );
        Ok(())
    }
}
