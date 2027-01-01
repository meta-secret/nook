//! Minimum plaintext projection for an explicit focused-field fill.

use super::{LoginHostMatch, LoginHostMatchRequest};
use crate::{LoginSecret, SecretRecord, SecretValue};
use serde::{Deserialize, Serialize};
use std::mem;
use url::Url;
use zeroize::{Zeroize, Zeroizing};

pub use nook_companion_core::credential_fill::CredentialKind;

/// Parsed requesting URL; matching remains owned by the existing host policy.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct FocusedLoginFillOrigin(Url);

impl TryFrom<String> for FocusedLoginFillOrigin {
    type Error = url::ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Url::parse(&value).map(Self)
    }
}

// The URL crate's serde feature is not enabled here. Serialize the normalized
// URL as the existing single wire string without allocating a second copy.
impl Serialize for FocusedLoginFillOrigin {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(url) = self;
        serializer.serialize_str(url.as_str())
    }
}

/// No record, second credential, notes, or host metadata survives this owner.
pub struct FocusedLoginFillCredential {
    value: Zeroizing<String>,
}

impl FocusedLoginFillCredential {
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.value.as_str()
    }
}

impl Zeroize for FocusedLoginFillCredential {
    fn zeroize(&mut self) {
        self.value.zeroize();
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FocusedLoginFillError {
    #[error("selected secret is not a login credential")]
    NotLogin,
    #[error("login does not match the requesting website origin")]
    OriginMismatch,
}

pub struct FocusedLoginFillProjection<'a> {
    pub record: SecretRecord,
    pub origin: &'a FocusedLoginFillOrigin,
    pub credential: CredentialKind,
}

impl Drop for FocusedLoginFillProjection<'_> {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl Zeroize for FocusedLoginFillProjection<'_> {
    fn zeroize(&mut self) {
        self.record.zeroize_plaintext();
    }
}

/// The selected login and field are tied to the successful origin check.
struct MatchedLoginField<'a> {
    login: &'a mut LoginSecret,
    field: CredentialKind,
}

impl FocusedLoginFillOrigin {
    fn admission(&self, login: &LoginSecret) -> LoginHostMatch {
        let Self(origin) = self;
        LoginHostMatchRequest {
            website_url: &login.website_url,
            origin: origin.as_str(),
        }
        .assess()
    }
}

impl<'a> TryFrom<&'a mut FocusedLoginFillProjection<'_>> for MatchedLoginField<'a> {
    type Error = FocusedLoginFillError;

    fn try_from(projection: &'a mut FocusedLoginFillProjection<'_>) -> Result<Self, Self::Error> {
        let SecretValue::Login(login) = &mut projection.record.data else {
            return Err(FocusedLoginFillError::NotLogin);
        };
        match projection.origin.admission(login) {
            LoginHostMatch::Unmatched => Err(FocusedLoginFillError::OriginMismatch),
            LoginHostMatch::Matched => Ok(Self {
                login,
                field: projection.credential,
            }),
        }
    }
}

impl From<MatchedLoginField<'_>> for FocusedLoginFillCredential {
    fn from(matched: MatchedLoginField<'_>) -> Self {
        let mut value = Zeroizing::new(String::new());
        match matched.field {
            CredentialKind::Username => mem::swap(&mut matched.login.username, &mut value),
            CredentialKind::CurrentPassword => mem::swap(&mut matched.login.password, &mut value),
        }
        Self { value }
    }
}

impl FocusedLoginFillProjection<'_> {
    pub fn reveal(mut self) -> Result<FocusedLoginFillCredential, FocusedLoginFillError> {
        MatchedLoginField::try_from(&mut self).map(FocusedLoginFillCredential::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SecretId;

    struct LoginFixture;

    struct ChaseLoginFixture {
        website_url: &'static str,
    }

    impl From<ChaseLoginFixture> for SecretRecord {
        fn from(fixture: ChaseLoginFixture) -> Self {
            Self {
                id: SecretId::from_vault_record("secret_chase_login"),
                data: SecretValue::Login(LoginSecret {
                    website_url: fixture.website_url.to_owned(),
                    username: "synthetic-chase-account".to_owned(),
                    password: "synthetic-chase-password".to_owned(),
                    notes: "never-projected".to_owned(),
                }),
            }
        }
    }

    impl LoginFixture {
        fn vk_record() -> SecretRecord {
            SecretRecord {
                id: SecretId::from_vault_record("secret_vk_login"),
                data: SecretValue::Login(LoginSecret {
                    website_url: "https://vk.ru/login".to_owned(),
                    username: "vk-account".to_owned(),
                    password: "vk-password-only".to_owned(),
                    notes: "never-projected".to_owned(),
                }),
            }
        }

        fn record() -> SecretRecord {
            SecretRecord {
                id: SecretId::from_vault_record("secret_SMypl8K0w9a"),
                data: SecretValue::Login(LoginSecret {
                    website_url: "https://microsoft.com/login".to_owned(),
                    username: "alice".to_owned(),
                    password: "password-only".to_owned(),
                    notes: "never-projected".to_owned(),
                }),
            }
        }
    }

    #[test]
    fn chase_focused_reveal_admits_saved_hosts_and_siblings_only() -> anyhow::Result<()> {
        for website_url in [
            "https://chaseonline.chase.com/login",
            "https://secure.chase.com/login",
            "https://secure03ea.chase.com/login",
            "https://secure05c.chase.com/login",
            "https://SECURE06EA.CHASE.COM:443/login?next=account#signin",
        ] {
            let fixture = || ChaseLoginFixture { website_url };
            for origin in ["https://www.chase.com", "https://secure.chase.com"] {
                let origin = FocusedLoginFillOrigin::try_from(origin.to_owned())?;
                let mut password = FocusedLoginFillProjection {
                    record: fixture().into(),
                    origin: &origin,
                    credential: CredentialKind::CurrentPassword,
                }
                .reveal()?;
                assert_eq!(password.as_str(), "synthetic-chase-password");
                password.zeroize();
                assert_eq!(password.as_str(), "");
            }
            for origin in [
                "https://evil-chase.com",
                "https://secure.chase.com.evil.example",
                "https://nested.secure.evil.example",
                "https://unlisted.example.com",
                "https://unrelated.example",
            ] {
                let origin = FocusedLoginFillOrigin::try_from(origin.to_owned())?;
                assert!(matches!(
                    FocusedLoginFillProjection {
                        record: fixture().into(),
                        origin: &origin,
                        credential: CredentialKind::CurrentPassword,
                    }
                    .reveal(),
                    Err(FocusedLoginFillError::OriginMismatch)
                ));
            }
        }
        Ok(())
    }

    #[test]
    fn vk_current_password_reveal_accepts_same_domain_identity_host() -> anyhow::Result<()> {
        for origin in [
            "https://id.vk.ru/auth",
            "https://vk.ru/login",
            "https://www.VK.ru/login?next=home",
        ] {
            let origin = FocusedLoginFillOrigin::try_from(origin.to_owned())?;
            let mut password = FocusedLoginFillProjection {
                record: LoginFixture::vk_record(),
                origin: &origin,
                credential: CredentialKind::CurrentPassword,
            }
            .reveal()?;
            assert_eq!(password.as_str(), "vk-password-only");
            password.zeroize();
            assert_eq!(password.as_str(), "");
        }
        Ok(())
    }

    #[test]
    fn vk_current_password_reveal_rejects_hosts_outside_registrable_domain() -> anyhow::Result<()> {
        for origin in [
            "https://arbitrary.example.com/auth",
            "https://nested.id.example.com/auth",
            "https://id.vk.ru.evil.example/auth",
            "https://evil-vk.ru/auth",
            "https://vk.com/auth",
            "https://unrelated.example/auth",
        ] {
            let origin = FocusedLoginFillOrigin::try_from(origin.to_owned())?;
            assert!(matches!(
                FocusedLoginFillProjection {
                    record: LoginFixture::vk_record(),
                    origin: &origin,
                    credential: CredentialKind::CurrentPassword,
                }
                .reveal(),
                Err(FocusedLoginFillError::OriginMismatch)
            ));
        }
        Ok(())
    }

    #[test]
    fn projects_only_requested_value_on_same_or_related_host() -> anyhow::Result<()> {
        let origin = FocusedLoginFillOrigin::try_from("https://login.microsoft.com".to_owned())?;
        let username = FocusedLoginFillProjection {
            record: LoginFixture::record(),
            origin: &origin,
            credential: CredentialKind::Username,
        }
        .reveal()?;
        assert_eq!(username.as_str(), "alice");
        let origin = FocusedLoginFillOrigin::try_from("https://microsoft.com".to_owned())?;
        let mut password = FocusedLoginFillProjection {
            record: LoginFixture::record(),
            origin: &origin,
            credential: CredentialKind::CurrentPassword,
        }
        .reveal()?;
        assert_eq!(password.as_str(), "password-only");
        password.zeroize();
        assert_eq!(password.as_str(), "");
        Ok(())
    }

    #[test]
    fn refuses_origin_mismatch_and_nonlogin() -> anyhow::Result<()> {
        let origin = FocusedLoginFillOrigin::try_from("https://evil-microsoft.com".to_owned())?;
        assert!(matches!(
            FocusedLoginFillProjection {
                record: LoginFixture::record(),
                origin: &origin,
                credential: CredentialKind::Username
            }
            .reveal(),
            Err(FocusedLoginFillError::OriginMismatch)
        ));
        let mut record = LoginFixture::record();
        record.zeroize_plaintext();
        record.data = SecretValue::SecureNote(crate::SecureNoteSecret {
            title: "note".to_owned(),
            note: "not-a-credential".to_owned(),
        });
        assert!(matches!(
            FocusedLoginFillProjection {
                record,
                origin: &origin,
                credential: CredentialKind::CurrentPassword
            }
            .reveal(),
            Err(FocusedLoginFillError::NotLogin)
        ));
        Ok(())
    }

    #[test]
    fn projection_cleanup_erases_every_unused_plaintext_field() -> anyhow::Result<()> {
        let origin = FocusedLoginFillOrigin::try_from("https://microsoft.com".to_owned())?;
        let mut projection = FocusedLoginFillProjection {
            record: LoginFixture::record(),
            origin: &origin,
            credential: CredentialKind::Username,
        };
        let username =
            FocusedLoginFillCredential::from(MatchedLoginField::try_from(&mut projection)?);
        let SecretValue::Login(source) = &projection.record.data else {
            anyhow::bail!("fixture must remain a login after selection");
        };
        assert!(source.username.is_empty());
        projection.zeroize();
        let SecretValue::Login(login) = &projection.record.data else {
            anyhow::bail!("fixture must remain a login with erased content");
        };
        assert_eq!(login.website_url, "");
        assert_eq!(login.username, "");
        assert_eq!(login.password, "");
        assert_eq!(login.notes, "");
        assert_eq!(username.as_str(), "alice");
        Ok(())
    }

    #[test]
    fn origin_parsing_rejects_invalid_input_and_preserves_url_structure() -> anyhow::Result<()> {
        assert!(FocusedLoginFillOrigin::try_from("https://".to_owned()).is_err());
        let origin =
            FocusedLoginFillOrigin::try_from("https://example.com/login?next=home".to_owned())?;
        let encoded = serde_json::to_string(&origin)?;
        assert_eq!(encoded, r#""https://example.com/login?next=home""#);
        let decoded: FocusedLoginFillOrigin = serde_json::from_str(&encoded)?;
        assert!(
            decoded.eq(&origin),
            "round trip changed the focused login origin"
        );
        assert!(serde_json::from_str::<FocusedLoginFillOrigin>("\"https://\"").is_err());
        Ok(())
    }
}
