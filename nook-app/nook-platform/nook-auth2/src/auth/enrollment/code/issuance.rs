#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Checked enrollment issuance retains the exact provider input until encryption.
use super::{EnrollmentKeyDerivation, IV_LEN, PBKDF2_ITERATIONS, SALT_LEN};
use crate::auth::enrollment::{
    EnrollmentCipher, EnrollmentEntryLabel, EnrollmentIssueInput, EnrollmentKdf,
    EnrollmentKeyringTarget, EnrollmentProviderPayload,
};
use crate::wire::EnrollmentEncryption;
use crate::{
    DriveEnrollmentHint, EnrollmentError, EnrollmentKeyDerivationIterations, EnrollmentResult,
};
use aes_gcm::{
    Aes256Gcm,
    aead::{KeyInit, array::Array},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;

/// The decoded envelope remains the public wire observation. Only the
/// issuer can construct the output header, using the typed Drive hint in
/// place of any caller-supplied metadata on that channel.
#[derive(Serialize)]
#[serde(untagged)]
enum IssuedHeader<'a> {
    Manual {
        entry_id: &'a str,
        entry_label: EnrollmentEntryLabel,
        issued_at: &'a str,
    },
    Drive(DriveEnrollmentHint),
}

#[derive(Serialize)]
struct IssuedEnrollmentCode<'a> {
    #[serde(flatten)]
    header: IssuedHeader<'a>,
    kdf: EnrollmentKdf,
    iterations: EnrollmentKeyDerivationIterations,
    salt: String,
    cipher: EnrollmentCipher,
    iv: String,
    ct: String,
}

pub struct EnrollmentIssuance<'a> {
    pub input: &'a EnrollmentIssueInput,
    pub password: &'a str,
    pub entry_label: &'a str,
}
/// Validated issuance input; this does not prove provider access or recipient authorization.
/// The original input stays borrowed and encryption consumes this particular check.
///
/// ```
/// use nook_auth2::{EnrollmentIssueInput, EnrollmentIssuance, EnrollmentResult};
/// let issue = |input: &EnrollmentIssueInput| -> EnrollmentResult<String> {
///     EnrollmentIssuance { input, password: "password", entry_label: "Phone" }
///         .check()?.issue()
/// };
/// ```
///
/// Only validation constructs checked state:
/// ```compile_fail,E0451
/// use nook_auth2::CheckedEnrollmentIssuance;
/// let forge = |checked: CheckedEnrollmentIssuance<'_>| {
///     let _ = CheckedEnrollmentIssuance { password: "", ..checked };
/// };
/// ```
///
/// Unchecked requests cannot issue:
/// ```compile_fail,E0599
/// use nook_auth2::EnrollmentIssuance;
/// let bypass = |request: EnrollmentIssuance<'_>| request.issue();
/// ```
///
/// Checked state has no duplication or deserialization route:
/// ```compile_fail,E0599
/// use nook_auth2::CheckedEnrollmentIssuance;
/// let duplicate = |checked: CheckedEnrollmentIssuance<'_>| checked.clone();
/// ```
/// ```compile_fail,E0277
/// use nook_auth2::CheckedEnrollmentIssuance;
/// let decode = |json: &str| serde_json::from_str::<CheckedEnrollmentIssuance<'_>>(json);
/// ```
///
/// Issuance consumes the check, including on encryption failure:
/// ```compile_fail,E0382
/// use nook_auth2::{CheckedEnrollmentIssuance, EnrollmentResult};
/// let reuse = |checked: CheckedEnrollmentIssuance<'_>| -> EnrollmentResult<String> {
///     checked.issue()?;
///     checked.issue()
/// };
/// ```
///
/// The original observation cannot change while checked state is retained:
/// ```compile_fail,E0502
/// use nook_auth2::{EnrollmentIssueInput, EnrollmentIssuance, EnrollmentResult};
/// let change = |input: &mut EnrollmentIssueInput| -> EnrollmentResult<String> {
///     let checked = EnrollmentIssuance { input, password: "password", entry_label: "" }.check()?;
///     input.keyring.label.clear();
///     checked.issue()
/// };
/// ```
pub struct CheckedEnrollmentIssuance<'a> {
    input: &'a EnrollmentIssueInput,
    password: &'a str,
    header: IssuedHeader<'a>,
    keyring_label: &'a str,
}
impl<'a> EnrollmentIssuance<'a> {
    pub fn check(self) -> EnrollmentResult<CheckedEnrollmentIssuance<'a>> {
        let header = IssuedHeader::Manual {
            entry_id: self.input.entry_id.trim(),
            entry_label: match self.entry_label.trim() {
                "" => EnrollmentEntryLabel::Unlabeled,
                label => EnrollmentEntryLabel::Labeled(label.to_owned()),
            },
            issued_at: &self.input.issued_at,
        };
        self.check_header(header)
    }

    /// Drive always publishes an unlabeled discovery hint.
    pub fn check_drive(
        self,
        hint: DriveEnrollmentHint,
    ) -> EnrollmentResult<CheckedEnrollmentIssuance<'a>> {
        self.check_header(IssuedHeader::Drive(hint))
    }

    fn check_header(
        self,
        header: IssuedHeader<'a>,
    ) -> EnrollmentResult<CheckedEnrollmentIssuance<'a>> {
        let password = self.password.trim();
        if password.is_empty() {
            return Err(EnrollmentError::EncryptPasswordRequired);
        }

        if let IssuedHeader::Manual { entry_id: "", .. } = header {
            return Err(EnrollmentError::EntryIdRequired);
        }

        self.input.providers.validate()?;
        self.input.keyring.check()?;
        self.input.invite.check()?;
        let keyring_label = self.input.keyring.label.trim();

        Ok(CheckedEnrollmentIssuance {
            input: self.input,
            password,
            header,
            keyring_label,
        })
    }
}
impl CheckedEnrollmentIssuance<'_> {
    pub fn issue(self) -> EnrollmentResult<String> {
        let inner = EnrollmentProviderPayload {
            providers: &self.input.providers,
            keyring: EnrollmentKeyringTarget {
                keyring_id: self.input.keyring.keyring_id.clone(),
                label: self.keyring_label.to_owned(),
            },
            invite: &self.input.invite,
        };
        let mut salt = [0u8; SALT_LEN];
        let mut iv = [0u8; IV_LEN];
        getrandom::fill(&mut salt).map_err(|e| EnrollmentError::RandomBytes(e.to_string()))?;
        getrandom::fill(&mut iv).map_err(|e| EnrollmentError::RandomBytes(e.to_string()))?;

        let key = EnrollmentKeyDerivation {
            password: self.password,
            salt: &salt,
            iterations: PBKDF2_ITERATIONS.into(),
        }
        .derive();
        let cipher = Aes256Gcm::new_from_slice(key.as_slice())
            .map_err(|_| EnrollmentError::UnsupportedEncryptionParameters)?;
        let ciphertext = inner.encrypt(EnrollmentEncryption {
            cipher: &cipher,
            nonce: &Array(iv),
        })?;

        let envelope = IssuedEnrollmentCode {
            header: self.header,
            kdf: EnrollmentKdf::Pbkdf2Sha256,
            iterations: PBKDF2_ITERATIONS.into(),
            salt: Engine::encode(&URL_SAFE_NO_PAD, salt.as_slice()),
            cipher: EnrollmentCipher::AesGcm256,
            iv: Engine::encode(&URL_SAFE_NO_PAD, iv.as_slice()),
            ct: Engine::encode(&URL_SAFE_NO_PAD, ciphertext.as_slice()),
        };
        let encoded = serde_json::to_vec(&envelope).map_err(EnrollmentError::Serialize)?;
        Ok(Engine::encode(&URL_SAFE_NO_PAD, encoded.as_slice()))
    }
}

#[cfg(test)]
mod tests {
    use super::{CheckedEnrollmentIssuance, EnrollmentIssuance};
    use crate::EnrollmentError;
    use crate::auth::enrollment::{
        CheckedEnrollmentEnvelope, EnrollmentEntryLabel, EnrollmentInvite, EnrollmentIssueInput,
        EnrollmentKeyringTarget, EnrollmentProvider, EnrollmentProviderDataRef,
        EnrollmentProviders, GithubEnrollmentToken, OAuthAccountIdentity, OAuthFileEnrollment,
        PersonalEnrollmentProvider, S3EnrollmentConnection, S3EnrollmentKey, S3EnrollmentLocation,
        SharedEnrollmentProvider, SharedEnrollmentProviderData,
    };
    use crate::{IsoTimestamp, ProviderSecretText, S3KeyPrefix, SymmetricKey};
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use serde_json::json;
    impl EnrollmentIssueInput {
        const TEST_SECRETS_KEY: &str =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        const TEST_MEMBERS_KEY: &str =
            "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

        fn github_fixture() -> anyhow::Result<Self> {
            let mut invite = EnrollmentInvite::fixture()?;
            let [vault] = invite.vaults.as_mut_slice() else {
                anyhow::bail!("the fixture invite opens one vault");
            };
            vault.secrets_key = SymmetricKey::parse(Self::TEST_SECRETS_KEY)?;
            vault.members_key = SymmetricKey::parse(Self::TEST_MEMBERS_KEY)?;
            Ok(Self {
                providers: EnrollmentProviders::single(EnrollmentProvider::personal(
                    PersonalEnrollmentProvider::github(
                        GithubEnrollmentToken::Included {
                            pat: ProviderSecretText::try_from(
                                "github_pat_11AAAAbbbbCCCC".to_owned(),
                            )?,
                        },
                        "team-vault".to_owned(),
                    ),
                )),
                keyring: EnrollmentKeyringTarget::fixture("Team vault"),
                invite,
                entry_id: "entry-1".to_owned(),
                issued_at: "2026-06-23T12:00:00Z".to_owned(),
            })
        }
    }

    impl EnrollmentIssuance<'_> {
        fn expect_rejection(self, expected: &EnrollmentError) -> anyhow::Result<()> {
            match self.check() {
                Err(actual) => {
                    assert_eq!(actual.to_string(), expected.to_string());
                }
                Ok(_) => anyhow::bail!("expected issuance rejection"),
            }
            Ok(())
        }
    }

    #[test]
    fn issuance_validation_checks_passphrase_then_entry_then_providers() -> anyhow::Result<()> {
        let mut input = EnrollmentIssueInput::github_fixture()?;
        input.entry_id = " ".to_owned();
        input.keyring.label = "\n".to_owned();
        input.providers = EnrollmentProviders::single(EnrollmentProvider::personal(
            PersonalEnrollmentProvider::github(
                GithubEnrollmentToken::Included {
                    pat: ProviderSecretText::try_from("github_pat_11AAAAbbbbCCCC".to_owned())?,
                },
                String::new(),
            ),
        ));
        EnrollmentIssuance {
            input: &input,
            password: " ",
            entry_label: "",
        }
        .expect_rejection(&EnrollmentError::EncryptPasswordRequired)?;
        EnrollmentIssuance {
            input: &input,
            password: "pw",
            entry_label: "",
        }
        .expect_rejection(&EnrollmentError::EntryIdRequired)?;
        input.entry_id = "entry".to_owned();
        EnrollmentIssuance {
            input: &input,
            password: "pw",
            entry_label: "",
        }
        .expect_rejection(&EnrollmentError::MalformedGithubProvider)?;
        input.providers = EnrollmentProviders::single(EnrollmentProvider::personal(
            PersonalEnrollmentProvider::local(),
        ));
        EnrollmentIssuance {
            input: &input,
            password: "pw",
            entry_label: "",
        }
        .expect_rejection(&EnrollmentError::MissingField {
            field: "identity_label",
        })?;
        Ok(())
    }

    #[test]
    fn checked_issuance_trims_only_the_existing_fields_and_keeps_wire_parameters()
    -> anyhow::Result<()> {
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::single(EnrollmentProvider::personal(
                PersonalEnrollmentProvider::github(
                    GithubEnrollmentToken::Included {
                        pat: ProviderSecretText::try_from(" token ".to_owned())?,
                    },
                    " repo ".to_owned(),
                ),
            )),
            keyring: EnrollmentKeyringTarget::fixture("  Vault \n"),
            invite: EnrollmentInvite::fixture()?,
            entry_id: "  entry  ".to_owned(),
            issued_at: "  timestamp  ".to_owned(),
        };
        let code = EnrollmentIssuance {
            input: &input,
            password: "  password  ",
            entry_label: "  Phone  ",
        }
        .check()?
        .issue()?;
        let checked = CheckedEnrollmentEnvelope::parse(&code)?;
        let wire = checked.envelope();
        assert_eq!(wire.entry_id, "entry");
        assert_eq!(
            wire.entry_label,
            EnrollmentEntryLabel::Labeled("Phone".to_owned())
        );
        assert_eq!(wire.issued_at, input.issued_at);
        assert_eq!(serde_json::to_string(&wire.kdf)?, r#""pbkdf2-sha256""#);
        assert_eq!(u32::from(wire.iterations), 210_000);
        assert_eq!(serde_json::to_string(&wire.cipher)?, r#""aes-gcm-256""#);
        assert_eq!(
            Engine::decode(&URL_SAFE_NO_PAD, wire.salt.as_str())?.len(),
            16
        );
        assert_eq!(
            Engine::decode(&URL_SAFE_NO_PAD, wire.iv.as_str())?.len(),
            12
        );
        let decrypted = checked.decrypt("password")?;
        assert_eq!(decrypted.providers, input.providers);
        assert_eq!(decrypted.keyring.label, "Vault");
        Ok(())
    }

    #[test]
    fn outer_report_metadata_remains_unbound_to_ciphertext() -> anyhow::Result<()> {
        let input = EnrollmentIssueInput::github_fixture()?;
        let code = EnrollmentIssuance {
            input: &input,
            password: "password",
            entry_label: "",
        }
        .check()?
        .issue()?;
        let checked = CheckedEnrollmentEnvelope::parse(&code)?;
        let mut wire = checked.envelope().clone();
        wire.entry_id = "reported-entry".to_owned();
        wire.issued_at = "reported-time".to_owned();
        let rewritten = wire.encode()?;
        let decrypted = CheckedEnrollmentEnvelope::parse(&rewritten)?.decrypt("password")?;
        assert_eq!(decrypted.entry_id, "reported-entry");
        assert_eq!(decrypted.issued_at, "reported-time");
        assert_eq!(decrypted.providers, input.providers);
        Ok(())
    }

    #[test]
    fn preserves_local_provider() -> anyhow::Result<()> {
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::single(EnrollmentProvider::personal(
                PersonalEnrollmentProvider::local(),
            )),
            keyring: EnrollmentKeyringTarget::fixture("Local vault"),
            invite: EnrollmentInvite::fixture()?,
            entry_id: "entry-local".to_owned(),
            issued_at: "2026-06-23T12:00:00Z".to_owned(),
        };
        let code = EnrollmentIssuance {
            input: &input,
            password: "hunter2",
            entry_label: "",
        }
        .check()
        .and_then(CheckedEnrollmentIssuance::issue)?;
        let decrypted = CheckedEnrollmentEnvelope::parse(&code)?.decrypt("hunter2")?;
        assert_eq!(
            decrypted.providers,
            EnrollmentProviders::single(EnrollmentProvider::personal(
                PersonalEnrollmentProvider::local()
            ))
        );
        Ok(())
    }

    #[test]
    fn shared_provider_grant_roundtrips_without_provider_credentials() -> anyhow::Result<()> {
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::single(EnrollmentProvider::shared(
                SharedEnrollmentProvider::google_drive(
                    "joiner@example.com".to_owned(),
                    "shared-folder-abc".to_owned(),
                ),
            )),
            keyring: EnrollmentKeyringTarget::fixture("Shared vault"),
            invite: EnrollmentInvite::fixture()?,
            entry_id: "entry-shared".to_owned(),
            issued_at: "2026-06-23T12:00:00Z".to_owned(),
        };
        let code = EnrollmentIssuance {
            input: &input,
            password: "hunter2",
            entry_label: "Shared Drive grant",
        }
        .check()
        .and_then(CheckedEnrollmentIssuance::issue)?;
        let decrypted = CheckedEnrollmentEnvelope::parse(&code)?.decrypt("hunter2")?;
        assert_eq!(decrypted.providers, input.providers);
        match decrypted.providers.first().data() {
            EnrollmentProviderDataRef::Shared(SharedEnrollmentProviderData::GoogleDrive {
                storage_target_id,
                ..
            }) => {
                assert_eq!(storage_target_id, "shared-folder-abc");
            }
            _ => anyhow::bail!("expected shared grant"),
        }

        let checked = CheckedEnrollmentEnvelope::parse(&code)?;
        let envelope = checked.envelope();
        let serialized = serde_json::to_string(envelope)?;
        assert!(!serialized.contains("ya29."));
        assert!(!serialized.contains("github_pat_"));
        assert!(!serialized.contains("hunter2"));
        Ok(())
    }

    #[test]
    fn an_s3_invite_carries_the_connection_and_key_only_inside_the_ciphertext() -> anyhow::Result<()>
    {
        let secret = "TEST-ONLY-device-a-secret-not-real";
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::single(EnrollmentProvider::personal(
                PersonalEnrollmentProvider::s3(S3EnrollmentConnection {
                    location: S3EnrollmentLocation {
                        endpoint: "http://127.0.0.1:8333".to_owned(),
                        region: "us-east-1".to_owned(),
                        bucket: "nook-dev".to_owned(),
                        key_prefix: S3KeyPrefix::parse("team/vaults")?,
                    },
                    key: S3EnrollmentKey::Included {
                        access_key_id: "device-a".to_owned(),
                        secret_access_key: ProviderSecretText::try_from(secret.to_owned())?,
                    },
                }),
            )),
            keyring: EnrollmentKeyringTarget::fixture("S3 keyring"),
            invite: EnrollmentInvite::fixture()?,
            entry_id: "entry-s3".to_owned(),
            issued_at: "2026-10-31T12:00:00Z".to_owned(),
        };
        let code = EnrollmentIssuance {
            input: &input,
            password: "invite passphrase",
            entry_label: "",
        }
        .check()?
        .issue()?;
        let checked = CheckedEnrollmentEnvelope::parse(&code)?;
        let outer = serde_json::to_string(checked.envelope())?;
        for clear in [secret, "device-a", "nook-dev", "127.0.0.1"] {
            assert!(!code.contains(clear));
            assert!(!outer.contains(clear));
        }
        assert!(
            CheckedEnrollmentEnvelope::parse(&code)?
                .decrypt("another passphrase")
                .is_err()
        );
        let decrypted = checked.decrypt("invite passphrase")?;
        assert_eq!(decrypted.providers, input.providers);
        Ok(())
    }

    #[test]
    fn an_invite_carries_every_chosen_provider_in_order_and_no_key_left_to_the_joiner()
    -> anyhow::Result<()> {
        let token = "github_pat_TEST-ONLY-another-key";
        let s3 =
            EnrollmentProvider::personal(PersonalEnrollmentProvider::s3(S3EnrollmentConnection {
                location: S3EnrollmentLocation {
                    endpoint: "http://127.0.0.1:8333".to_owned(),
                    region: "us-east-1".to_owned(),
                    bucket: "nook-dev".to_owned(),
                    key_prefix: S3KeyPrefix::BucketRoot,
                },
                key: S3EnrollmentKey::JoinerProvides,
            }));
        let github = EnrollmentProvider::personal(PersonalEnrollmentProvider::github(
            GithubEnrollmentToken::Included {
                pat: ProviderSecretText::try_from(token.to_owned())?,
            },
            "team-vault".to_owned(),
        ));
        let drive = EnrollmentProvider::shared(SharedEnrollmentProvider::google_drive(
            "joiner@example.com".to_owned(),
            "folder-1".to_owned(),
        ));
        let mut input = EnrollmentIssueInput::github_fixture()?;
        input.providers = EnrollmentProviders::new(s3, vec![github, drive]);
        let code = EnrollmentIssuance {
            input: &input,
            password: "invite passphrase",
            entry_label: "",
        }
        .check()?
        .issue()?;
        assert!(!code.contains(token));
        let decrypted = CheckedEnrollmentEnvelope::parse(&code)?.decrypt("invite passphrase")?;
        assert_eq!(decrypted.providers, input.providers);
        assert_eq!(decrypted.providers.iter().count(), 3);
        Ok(())
    }

    #[test]
    fn shared_icloud_target_roundtrips_without_provider_credentials() -> anyhow::Result<()> {
        let storage_target_id = concat!(
            "icloud-share-v1:",
            r#"{"role":"owner","zoneName":"zone","ownerRecordName":"owner","rootRecordName":"root","shortGuid":"guid"}"#
        )
        .to_owned();
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::single(EnrollmentProvider::shared(
                SharedEnrollmentProvider::icloud(
                    "member@icloud.com".to_owned(),
                    storage_target_id.clone(),
                ),
            )),
            keyring: EnrollmentKeyringTarget::fixture("Shared iCloud vault"),
            invite: EnrollmentInvite::fixture()?,
            entry_id: "entry-icloud-shared".to_owned(),
            issued_at: "2026-06-23T12:00:00Z".to_owned(),
        };
        let code = EnrollmentIssuance {
            input: &input,
            password: "hunter2",
            entry_label: "Shared iCloud",
        }
        .check()
        .and_then(CheckedEnrollmentIssuance::issue)?;
        let decrypted = CheckedEnrollmentEnvelope::parse(&code)?.decrypt("hunter2")?;
        assert_eq!(decrypted.providers, input.providers);
        assert!(!code.contains("web-auth-token"));
        assert!(storage_target_id.contains("shortGuid"));
        Ok(())
    }

    #[test]
    fn personal_oauth_file_provider_roundtrips_inside_encrypted_payload() -> anyhow::Result<()> {
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::single(EnrollmentProvider::personal(
                PersonalEnrollmentProvider::oauth_file(OAuthFileEnrollment::GoogleDrive {
                    access_token: ProviderSecretText::try_from("ya29.secret".to_owned())?,
                    expires_at: IsoTimestamp::parse("2026-07-09T00:00:00Z")?,
                    account: OAuthAccountIdentity::Email("owner@example.com".to_owned()),
                    folder_id: "drive-folder-id".to_owned(),
                }),
            )),
            keyring: EnrollmentKeyringTarget::fixture("OAuth vault"),
            invite: EnrollmentInvite::fixture()?,
            entry_id: "entry-oauth".to_owned(),
            issued_at: "2026-07-09T00:00:00Z".to_owned(),
        };
        let code = EnrollmentIssuance {
            input: &input,
            password: "correct horse",
            entry_label: "OAuth entry",
        }
        .check()
        .and_then(CheckedEnrollmentIssuance::issue)?;
        assert!(!code.contains("ya29.secret"));
        assert!(!code.contains("drive-folder-id"));

        let decrypted = CheckedEnrollmentEnvelope::parse(&code)?.decrypt("correct horse")?;
        assert_eq!(decrypted.providers, input.providers);
        Ok(())
    }

    #[test]
    fn malformed_oauth_file_provider_has_provider_specific_error() -> anyhow::Result<()> {
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::single(EnrollmentProvider::personal(
                PersonalEnrollmentProvider::oauth_file(OAuthFileEnrollment::ICloud {
                    web_auth_token: ProviderSecretText::try_from("web-auth".to_owned())?,
                    account: OAuthAccountIdentity::Unknown,
                    share_target: " ".to_owned(),
                }),
            )),
            keyring: EnrollmentKeyringTarget::fixture("OAuth vault"),
            invite: EnrollmentInvite::fixture()?,
            entry_id: "entry-oauth".to_owned(),
            issued_at: "2026-07-09T00:00:00Z".to_owned(),
        };
        assert!(matches!(
            EnrollmentIssuance {
                input: &input,
                password: "correct horse",
                entry_label: "OAuth entry"
            }
            .check()
            .and_then(CheckedEnrollmentIssuance::issue),
            Err(EnrollmentError::MalformedOauthFileProvider)
        ));
        Ok(())
    }
    #[test]
    fn encrypts_provider_credentials_and_peeks_outer_fields() -> anyhow::Result<()> {
        let code = EnrollmentIssuance {
            input: &EnrollmentIssueInput::github_fixture()?,
            password: "vault-pass-99",
            entry_label: "Work laptop",
        }
        .check()
        .and_then(CheckedEnrollmentIssuance::issue)?;
        assert_eq!(
            CheckedEnrollmentEnvelope::parse(&code)
                .map(|checked| checked.envelope().entry_id.clone())?,
            "entry-1"
        );
        assert_eq!(
            CheckedEnrollmentEnvelope::parse(&code)
                .map(|checked| checked.envelope().entry_label.clone())?,
            EnrollmentEntryLabel::Labeled("Work laptop".to_owned())
        );
        assert_eq!(
            CheckedEnrollmentEnvelope::parse(&code)
                .map(|checked| checked.envelope().issued_at.clone())?,
            "2026-06-23T12:00:00Z"
        );

        let checked = CheckedEnrollmentEnvelope::parse(&code)?;
        let envelope = checked.envelope();
        let serialized = serde_json::to_string(envelope)?;
        assert!(!serialized.contains("vault-pass-99"));
        assert!(!serialized.contains("github_pat_11AAAAbbbbCCCC"));
        assert!(!serialized.contains("Team vault"));
        assert!(!envelope.ct.is_empty());
        Ok(())
    }

    #[test]
    fn decrypts_roundtrip_payload() -> anyhow::Result<()> {
        let input = EnrollmentIssueInput::github_fixture()?;
        let code = EnrollmentIssuance {
            input: &input,
            password: "vault-pass-99",
            entry_label: "",
        }
        .check()
        .and_then(CheckedEnrollmentIssuance::issue)?;
        let checked = CheckedEnrollmentEnvelope::parse(&format!("  {code}  "))?;
        assert_eq!(checked.envelope().entry_id, input.entry_id);
        let decrypted = checked.decrypt("  vault-pass-99  ")?;
        assert_eq!(decrypted.providers, input.providers);
        assert_eq!(decrypted.keyring.label, "Team vault");
        assert_eq!(decrypted.entry_id, input.entry_id);
        assert_eq!(decrypted.issued_at, input.issued_at);
        Ok(())
    }

    #[test]
    fn rejects_wrong_password() -> anyhow::Result<()> {
        let code = EnrollmentIssuance {
            input: &EnrollmentIssueInput::github_fixture()?,
            password: "hunter2",
            entry_label: "",
        }
        .check()
        .and_then(CheckedEnrollmentIssuance::issue)?;
        let err = CheckedEnrollmentEnvelope::parse(&code)?
            .decrypt("wrong-pass")
            .err()
            .ok_or_else(|| anyhow::anyhow!("enrollment test should reject invalid input"))?;
        assert_eq!(
            err.to_string(),
            "This passphrase does not decrypt this enrollment code."
        );
        Ok(())
    }

    #[test]
    fn rejects_malformed_codes() -> anyhow::Result<()> {
        let malformed = Engine::encode(
            &URL_SAFE_NO_PAD,
            serde_json::to_vec(&json!({"provider": {"type": "local"}}))?.as_slice(),
        );
        let err = CheckedEnrollmentEnvelope::parse(&malformed)
            .and_then(|checked| checked.decrypt("pw"))
            .err()
            .ok_or_else(|| anyhow::anyhow!("enrollment test should reject invalid input"))?;
        assert_eq!(err.to_string(), "Invalid enrollment code.");
        assert!(
            CheckedEnrollmentEnvelope::parse(&malformed)
                .map(|checked| checked.envelope().entry_id.clone())
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn generated_invite_words_and_existing_passwords_both_open_their_envelopes()
    -> anyhow::Result<()> {
        let input = EnrollmentIssueInput::github_fixture()?;
        let generated = zeroize::Zeroizing::new(EnrollmentInvite::generate_passphrase()?);
        let words = crate::TypedRecoveryWords::from(generated.as_str().to_owned()).words()?;
        assert_eq!(words.len(), 4);
        assert!(
            words
                .iter()
                .map(|word| word.text())
                .eq(generated.split('-'))
        );
        for password in [
            generated.as_str(),
            "x2JgZ890FEk9tAaNRu1G",
            "My custom invite!",
        ] {
            let code = EnrollmentIssuance {
                input: &input,
                password,
                entry_label: "",
            }
            .check()?
            .issue()?;
            assert_eq!(
                CheckedEnrollmentEnvelope::parse(&code)?
                    .decrypt(password)?
                    .invite
                    .invite_id,
                input.invite.invite_id
            );
            assert!(matches!(
                CheckedEnrollmentEnvelope::parse(&code)?.decrypt("wrong passphrase"),
                Err(EnrollmentError::WrongPassword)
            ));
        }
        Ok(())
    }

    #[test]
    fn the_invite_travels_sealed_in_the_code_and_opens_with_its_passphrase() -> anyhow::Result<()> {
        let input = EnrollmentIssueInput::github_fixture()?;
        let code = EnrollmentIssuance {
            input: &input,
            password: "invite-pass-42",
            entry_label: "",
        }
        .check()
        .and_then(CheckedEnrollmentIssuance::issue)?;
        // Neither vault key appears in the code itself.
        assert!(!code.contains(EnrollmentIssueInput::TEST_SECRETS_KEY));
        assert!(!code.contains(EnrollmentIssueInput::TEST_MEMBERS_KEY));

        let decrypted = CheckedEnrollmentEnvelope::parse(&code)?.decrypt("invite-pass-42")?;
        assert_eq!(decrypted.invite, input.invite);
        assert_eq!(
            decrypted.invite.signing_seed.signing_key()?.verifying_key(),
            input.invite.signing_seed.signing_key()?.verifying_key()
        );
        assert!(matches!(
            CheckedEnrollmentEnvelope::parse(&code)?.decrypt("wrong-pass"),
            Err(EnrollmentError::WrongPassword)
        ));
        Ok(())
    }

    #[test]
    fn an_invite_names_each_vault_once_and_never_prints_its_keys() -> anyhow::Result<()> {
        let mut input = EnrollmentIssueInput::github_fixture()?;
        let printed = format!("{:?}", input.invite);
        assert!(!printed.contains(EnrollmentIssueInput::TEST_SECRETS_KEY));
        assert!(!printed.contains(EnrollmentIssueInput::TEST_MEMBERS_KEY));
        let duplicate = input.invite.vaults.clone();
        input.invite.vaults.extend(duplicate);
        assert!(matches!(
            EnrollmentIssuance {
                input: &input,
                password: "invite-pass-42",
                entry_label: "",
            }
            .check(),
            Err(EnrollmentError::MissingField {
                field: "invite_vaults"
            })
        ));
        Ok(())
    }
}
