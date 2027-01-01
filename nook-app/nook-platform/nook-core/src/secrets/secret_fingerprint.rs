//! Vault-keyed identity and secret-version fingerprints for import reconciliation.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

mod canonical;
pub(crate) mod import;
mod metadata;

use crate::{SecretValue, SymmetricKey};
use canonical::{FingerprintKind, FingerprintRequest};
use nook_auth2::ValidationResult;
use nook_event_log::SecretFingerprint;

/// A logical item, independent of the password and provider metadata.
/// Only event encoding erases the role of a computed fingerprint.
///
/// ```compile_fail,E0308
/// use nook_core::{IdentityFingerprint, VersionFingerprint};
/// fn invalid(version: VersionFingerprint) -> IdentityFingerprint { version }
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IdentityFingerprint(SecretFingerprint);

/// An exact secret version bound to the item's identity.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VersionFingerprint(SecretFingerprint);

impl From<IdentityFingerprint> for SecretFingerprint {
    fn from(IdentityFingerprint(tag): IdentityFingerprint) -> Self {
        tag
    }
}

impl From<VersionFingerprint> for SecretFingerprint {
    fn from(VersionFingerprint(tag): VersionFingerprint) -> Self {
        tag
    }
}

impl SecretValue {
    /// Compute the logical item identity without its password or provider metadata.
    pub fn identity_fingerprint(
        &self,
        secrets_key: &SymmetricKey,
    ) -> ValidationResult<IdentityFingerprint> {
        FingerprintRequest {
            value: self,
            secrets_key,
        }
        .prepare(FingerprintKind::Identity)
        .finish()
        .map(IdentityFingerprint)
    }

    /// Compute a secret version, bound to its logical item identity.
    ///
    /// Canonical operation fields are private implementation evidence.
    /// ```compile_fail,E0603
    /// use nook_core::secrets::secret_fingerprint::canonical::CanonicalSecretFingerprint;
    /// ```
    pub fn fingerprint(&self, secrets_key: &SymmetricKey) -> ValidationResult<VersionFingerprint> {
        FingerprintRequest {
            value: self,
            secrets_key,
        }
        .prepare(FingerprintKind::Version)
        .finish()
        .map(VersionFingerprint)
    }
}

#[cfg(test)]
#[allow(clippy::unnecessary_wraps)]
mod tests {
    use super::SecretFingerprint;
    use crate::{
        AuthenticatorSecret, LoginSecret, SecretValue, SecureNoteSecret, TotpAlgorithm, TotpDigits,
        TotpPeriod, TotpSecret,
    };
    use crate::{SymmetricKey, ValidationError};

    struct FingerprintKeyFixture {
        byte: char,
    }

    impl TryFrom<FingerprintKeyFixture> for SymmetricKey {
        type Error = ValidationError;

        fn try_from(fixture: FingerprintKeyFixture) -> Result<Self, Self::Error> {
            Self::try_from(fixture.byte.to_string().repeat(64))
        }
    }

    struct AuthenticatorFixture<'a> {
        secret: &'a str,
        backup_codes: &'a [&'a str],
    }

    impl TryFrom<AuthenticatorFixture<'_>> for SecretValue {
        type Error = ValidationError;

        fn try_from(fixture: AuthenticatorFixture<'_>) -> Result<Self, Self::Error> {
            Ok(Self::Authenticator(AuthenticatorSecret {
                issuer: "Example".to_owned(),
                account: "alice@example.com".to_owned(),
                website_url: String::new(),
                secret: TotpSecret::try_from(fixture.secret)?,
                algorithm: TotpAlgorithm::Sha1,
                digits: TotpDigits::Six,
                period: TotpPeriod::try_from(30)
                    .map_err(|_| ValidationError::AuthenticatorPeriodInvalid)?,
                backup_codes: fixture
                    .backup_codes
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
            }))
        }
    }

    #[test]
    fn fingerprints_are_vault_scoped_and_deterministic() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        let other_key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'b' })?;
        let value = SecretValue::Login(LoginSecret {
            website_url: "https://example.com".to_owned(),
            username: "alice".to_owned(),
            password: "correct horse".to_owned(),
            notes: "personal".to_owned(),
        });
        assert_eq!(
            value.fingerprint(&key),
            value.fingerprint(&SymmetricKey::try_from(FingerprintKeyFixture {
                byte: 'a'
            })?)
        );
        assert_ne!(value.fingerprint(&key), value.fingerprint(&other_key));
        let identity = SecretFingerprint::from(value.identity_fingerprint(&key)?);
        let version = SecretFingerprint::from(value.fingerprint(&key)?);
        assert!(!identity.is_current_secret_version());
        assert!(version.is_current_secret_version());
        Ok(())
    }

    #[test]
    fn identity_ignores_password_and_provider_metadata() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        let bitwarden = SecretValue::Login(LoginSecret {
            website_url: " https://example.com ".to_owned(),
            username: "alice".to_owned(),
            password: "old".to_owned(),
            notes: "shared note\n\n## Bitwarden\n- totp: abc".to_owned(),
        });
        let onepassword = SecretValue::Login(LoginSecret {
            website_url: "https://example.com".to_owned(),
            username: "alice".to_owned(),
            password: "new".to_owned(),
            notes: "shared note\n\n## 1Password\n- vault: Personal".to_owned(),
        });
        assert_eq!(
            bitwarden.identity_fingerprint(&key),
            onepassword.identity_fingerprint(&key)
        );
        Ok(())
    }

    #[test]
    fn different_passwords_are_different_versions() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        assert_ne!(
            (SecretValue::Login(LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: "alice".to_owned(),
                password: "old".to_owned(),
                notes: String::new(),
            }))
            .fingerprint(&key),
            (SecretValue::Login(LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: "alice".to_owned(),
                password: "new".to_owned(),
                notes: String::new(),
            }))
            .fingerprint(&key)
        );
        Ok(())
    }

    #[test]
    fn login_versions_ignore_all_supported_importer_metadata() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        let chrome = SecretValue::Login(LoginSecret {
            website_url: "https://example.com".to_owned(),
            username: "alice".to_owned(),
            password: "secret".to_owned(),
            notes: "shared note\n\n## Browser password manager\n- name: Example".to_owned(),
        });
        let apple = SecretValue::Login(LoginSecret {
            website_url: "https://example.com".to_owned(),
            username: "alice".to_owned(),
            password: "secret".to_owned(),
            notes: "shared note\n\n## Apple Passwords\n- title: Example".to_owned(),
        });

        assert_eq!(chrome.fingerprint(&key), apple.fingerprint(&key));
        Ok(())
    }

    #[test]
    fn meaningful_secure_note_changes_remain_distinct() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        let first = SecretValue::SecureNote(SecureNoteSecret {
            title: "Recovery".to_owned(),
            note: "first".to_owned(),
        });
        let second = SecretValue::SecureNote(SecureNoteSecret {
            title: "Recovery".to_owned(),
            note: "second".to_owned(),
        });
        assert_ne!(first.fingerprint(&key), second.fingerprint(&key));
        Ok(())
    }

    #[test]
    fn login_only_import_markers_remain_meaningful_in_secure_notes() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        let first = SecretValue::SecureNote(SecureNoteSecret {
            title: "Migration guide".to_owned(),
            note: "Steps\n\n## Apple Passwords\nUse the first export".to_owned(),
        });
        let second = SecretValue::SecureNote(SecureNoteSecret {
            title: "Migration guide".to_owned(),
            note: "Steps\n\n## Apple Passwords\nUse the second export".to_owned(),
        });

        assert_ne!(first.fingerprint(&key), second.fingerprint(&key));
        Ok(())
    }

    #[test]
    fn secure_note_versions_ignore_all_provider_metadata() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        let providers = [
            "## Bitwarden\n- field.folder: Personal",
            "## 1Password\n- format: 1PUX\n- PIN: 1234",
            "## LastPass\n- group: Personal",
            "## Proton Pass\n- vault: Personal",
        ];
        let expected = (SecretValue::SecureNote(SecureNoteSecret {
            title: "Recovery".to_owned(),
            note: format!("same note\n\n{}", providers[0]),
        }))
        .fingerprint(&key);

        for metadata in providers {
            let note = SecretValue::SecureNote(SecureNoteSecret {
                title: "Recovery".to_owned(),
                note: format!("same note\n\n{metadata}"),
            });
            assert_eq!(note.fingerprint(&key), expected);
        }
        Ok(())
    }

    #[test]
    fn user_authored_provider_sections_remain_meaningful() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        for heading in ["## LastPass", "## Proton Pass"] {
            let first = SecretValue::SecureNote(SecureNoteSecret {
                title: "Migration diary".to_owned(),
                note: format!("Notes\n\n{heading}\n- diary: first export"),
            });
            let second = SecretValue::SecureNote(SecureNoteSecret {
                title: "Migration diary".to_owned(),
                note: format!("Notes\n\n{heading}\n- diary: second export"),
            });

            assert_ne!(first.fingerprint(&key), second.fingerprint(&key));
        }
        Ok(())
    }

    #[test]
    fn generated_metadata_after_a_user_provider_section_is_still_ignored() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        let first = SecretValue::SecureNote(SecureNoteSecret {
            title: "Migration diary".to_owned(),
            note: "Notes\n\n## LastPass\n- diary: first export\n\n## LastPass\n- group: Personal"
                .to_owned(),
        });
        let second = SecretValue::SecureNote(SecureNoteSecret {
            title: "Migration diary".to_owned(),
            note: "Notes\n\n## LastPass\n- diary: first export\n\n## LastPass\n- group: Work"
                .to_owned(),
        });

        assert_eq!(first.fingerprint(&key), second.fingerprint(&key));
        Ok(())
    }

    #[test]
    fn authenticator_identity_excludes_secret_material() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        let first = SecretValue::try_from(AuthenticatorFixture {
            secret: "JBSWY3DPEHPK3PXP",
            backup_codes: &["alpha"],
        })?;
        let second = SecretValue::try_from(AuthenticatorFixture {
            secret: "KRSXG5DSNFXGOIDB",
            backup_codes: &["beta"],
        })?;
        assert_eq!(
            first.identity_fingerprint(&key),
            second.identity_fingerprint(&key)
        );
        assert_ne!(first.fingerprint(&key), second.fingerprint(&key));
        Ok(())
    }

    #[test]
    fn authenticator_backup_code_order_does_not_create_a_new_version() -> anyhow::Result<()> {
        let key = SymmetricKey::try_from(FingerprintKeyFixture { byte: 'a' })?;
        assert_eq!(
            SecretValue::try_from(AuthenticatorFixture {
                secret: "JBSWY3DPEHPK3PXP",
                backup_codes: &["alpha", "beta"]
            })?
            .fingerprint(&key),
            SecretValue::try_from(AuthenticatorFixture {
                secret: "JBSWY3DPEHPK3PXP",
                backup_codes: &["beta", "alpha"]
            })?
            .fingerprint(&key)
        );
        Ok(())
    }
}
