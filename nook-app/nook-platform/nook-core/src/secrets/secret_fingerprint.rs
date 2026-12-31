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
    use crate::SymmetricKey;
    use crate::{
        AuthenticatorSecret, LoginSecret, SecretValue, SecureNoteSecret, TotpAlgorithm, TotpDigits,
        TotpPeriod, TotpSecret,
    };

    struct FingerprintKeyFixture {
        byte: char,
    }
    impl FingerprintKeyFixture {
        fn key(&self) -> anyhow::Result<SymmetricKey> {
            Ok(SymmetricKey::parse(&self.byte.to_string().repeat(64))?)
        }
    }

    struct AuthenticatorFixture<'a> {
        secret: &'a str,
        backup_codes: &'a [&'a str],
    }
    impl AuthenticatorFixture<'_> {
        fn value(&self) -> anyhow::Result<SecretValue> {
            Ok(SecretValue::Authenticator(AuthenticatorSecret {
                issuer: "Example".to_owned(),
                account: "alice@example.com".to_owned(),
                website_url: String::new(),
                secret: TotpSecret::parse(self.secret)?,
                algorithm: TotpAlgorithm::Sha1,
                digits: TotpDigits::try_from(6)?,
                period: TotpPeriod::try_from(30)?,
                backup_codes: self.backup_codes.iter().map(ToString::to_string).collect(),
            }))
        }
    }

    #[test]
    fn fingerprints_are_vault_scoped_and_deterministic() -> anyhow::Result<()> {
        let value = SecretValue::Login(LoginSecret {
            website_url: "https://example.com".to_owned(),
            username: "alice".to_owned(),
            password: "correct horse".to_owned(),
            notes: "personal".to_owned(),
        });
        assert_eq!(
            value.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            value.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
        );
        assert_ne!(
            value.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            value.fingerprint(&(FingerprintKeyFixture { byte: 'b' }).key()?)
        );
        let key = (FingerprintKeyFixture { byte: 'a' }).key()?;
        let identity = SecretFingerprint::from(value.identity_fingerprint(&key)?);
        let version = SecretFingerprint::from(value.fingerprint(&key)?);
        assert!(!identity.is_current_secret_version());
        assert!(version.is_current_secret_version());
        Ok(())
    }

    #[test]
    fn identity_ignores_password_and_provider_metadata() -> anyhow::Result<()> {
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
            bitwarden.identity_fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            onepassword.identity_fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
        );
        Ok(())
    }

    #[test]
    fn different_passwords_are_different_versions() -> anyhow::Result<()> {
        assert_ne!(
            (SecretValue::Login(LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: "alice".to_owned(),
                password: "old".to_owned(),
                notes: String::new(),
            }))
            .fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            (SecretValue::Login(LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: "alice".to_owned(),
                password: "new".to_owned(),
                notes: String::new(),
            }))
            .fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
        );
        Ok(())
    }

    #[test]
    fn login_versions_ignore_all_supported_importer_metadata() -> anyhow::Result<()> {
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

        assert_eq!(
            chrome.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            apple.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
        );
        Ok(())
    }

    #[test]
    fn meaningful_secure_note_changes_remain_distinct() -> anyhow::Result<()> {
        let first = SecretValue::SecureNote(SecureNoteSecret {
            title: "Recovery".to_owned(),
            note: "first".to_owned(),
        });
        let second = SecretValue::SecureNote(SecureNoteSecret {
            title: "Recovery".to_owned(),
            note: "second".to_owned(),
        });
        assert_ne!(
            first.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            second.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
        );
        Ok(())
    }

    #[test]
    fn login_only_import_markers_remain_meaningful_in_secure_notes() -> anyhow::Result<()> {
        let first = SecretValue::SecureNote(SecureNoteSecret {
            title: "Migration guide".to_owned(),
            note: "Steps\n\n## Apple Passwords\nUse the first export".to_owned(),
        });
        let second = SecretValue::SecureNote(SecureNoteSecret {
            title: "Migration guide".to_owned(),
            note: "Steps\n\n## Apple Passwords\nUse the second export".to_owned(),
        });

        assert_ne!(
            first.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            second.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
        );
        Ok(())
    }

    #[test]
    fn secure_note_versions_ignore_all_provider_metadata() -> anyhow::Result<()> {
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
        .fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?);

        for metadata in providers {
            let note = SecretValue::SecureNote(SecureNoteSecret {
                title: "Recovery".to_owned(),
                note: format!("same note\n\n{metadata}"),
            });
            assert_eq!(
                note.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
                expected
            );
        }
        Ok(())
    }

    #[test]
    fn user_authored_provider_sections_remain_meaningful() -> anyhow::Result<()> {
        for heading in ["## LastPass", "## Proton Pass"] {
            let first = SecretValue::SecureNote(SecureNoteSecret {
                title: "Migration diary".to_owned(),
                note: format!("Notes\n\n{heading}\n- diary: first export"),
            });
            let second = SecretValue::SecureNote(SecureNoteSecret {
                title: "Migration diary".to_owned(),
                note: format!("Notes\n\n{heading}\n- diary: second export"),
            });

            assert_ne!(
                first.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
                second.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
            );
        }
        Ok(())
    }

    #[test]
    fn generated_metadata_after_a_user_provider_section_is_still_ignored() -> anyhow::Result<()> {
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

        assert_eq!(
            first.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            second.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
        );
        Ok(())
    }

    #[test]
    fn authenticator_identity_excludes_secret_material() -> anyhow::Result<()> {
        let first = (AuthenticatorFixture {
            secret: "JBSWY3DPEHPK3PXP",
            backup_codes: &["alpha"],
        })
        .value()?;
        let second = (AuthenticatorFixture {
            secret: "KRSXG5DSNFXGOIDB",
            backup_codes: &["beta"],
        })
        .value()?;
        assert_eq!(
            first.identity_fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            second.identity_fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
        );
        assert_ne!(
            first.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            second.fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
        );
        Ok(())
    }

    #[test]
    fn authenticator_backup_code_order_does_not_create_a_new_version() -> anyhow::Result<()> {
        assert_eq!(
            ((AuthenticatorFixture {
                secret: "JBSWY3DPEHPK3PXP",
                backup_codes: &["alpha", "beta"]
            })
            .value()?)
            .fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?),
            ((AuthenticatorFixture {
                secret: "JBSWY3DPEHPK3PXP",
                backup_codes: &["beta", "alpha"]
            })
            .value()?)
            .fingerprint(&(FingerprintKeyFixture { byte: 'a' }).key()?)
        );
        Ok(())
    }
}
