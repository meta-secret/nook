#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Checked enrollment issuance retains the exact provider input until encryption.
use super::{EnrollmentKeyDerivation, IV_LEN, SALT_LEN};
use crate::auth::enrollment::{
    EnrollmentCipher, EnrollmentEntryLabel, EnrollmentInvite, EnrollmentIssueInput, EnrollmentKdf,
    EnrollmentKeyringTarget, EnrollmentProviders,
};
use crate::wire::EnrollmentEncryption;
use crate::{
    DriveEnrollmentHint, EnrollmentError, EnrollmentKeyDerivationIterations, EnrollmentRandomError,
    EnrollmentResult,
};
use aes_gcm::aead::array::Array;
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
    transfer: EnrollmentTransfer<'a>,
    password: &'a str,
    header: IssuedHeader<'a>,
}

/// Only validated credentials, a normalized target and a checked invite
/// may enter the private plaintext encoder.
pub(crate) struct EnrollmentTransfer<'a> {
    providers: &'a EnrollmentProviders,
    keyring: EnrollmentKeyringTarget,
    invite: &'a EnrollmentInvite,
}

impl<'a> TryFrom<&'a EnrollmentIssueInput> for EnrollmentTransfer<'a> {
    type Error = EnrollmentError;

    fn try_from(input: &'a EnrollmentIssueInput) -> EnrollmentResult<Self> {
        input.providers.validate()?;
        input.keyring.check()?;
        input.invite.check()?;
        Ok(Self {
            providers: &input.providers,
            keyring: EnrollmentKeyringTarget {
                keyring_id: input.keyring.keyring_id.clone(),
                label: input.keyring.label.trim().to_owned(),
            },
            invite: &input.invite,
        })
    }
}

impl<'a> From<&'a EnrollmentTransfer<'_>> for &'a EnrollmentProviders {
    fn from(transfer: &'a EnrollmentTransfer<'_>) -> Self {
        transfer.providers
    }
}

impl<'a> From<&'a EnrollmentTransfer<'_>> for &'a EnrollmentKeyringTarget {
    fn from(transfer: &'a EnrollmentTransfer<'_>) -> Self {
        &transfer.keyring
    }
}

impl<'a> From<&'a EnrollmentTransfer<'_>> for &'a EnrollmentInvite {
    fn from(transfer: &'a EnrollmentTransfer<'_>) -> Self {
        transfer.invite
    }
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

        Ok(CheckedEnrollmentIssuance {
            transfer: EnrollmentTransfer::try_from(self.input)?,
            password,
            header,
        })
    }
}
impl CheckedEnrollmentIssuance<'_> {
    pub fn issue(self) -> EnrollmentResult<String> {
        let mut salt = [0u8; SALT_LEN];
        let mut iv = [0u8; IV_LEN];
        getrandom::fill(&mut salt).map_err(EnrollmentRandomError::Bytes)?;
        getrandom::fill(&mut iv).map_err(EnrollmentRandomError::Bytes)?;

        let cipher = EnrollmentKeyDerivationIterations::CURRENT.cipher(EnrollmentKeyDerivation {
            password: self.password,
            salt: &salt,
        });
        let ciphertext = self.transfer.encrypt(EnrollmentEncryption {
            cipher: &cipher,
            nonce: &Array(iv),
        })?;

        let envelope = IssuedEnrollmentCode {
            header: self.header,
            kdf: EnrollmentKdf::Pbkdf2Sha256,
            iterations: EnrollmentKeyDerivationIterations::CURRENT,
            salt: Engine::encode(&URL_SAFE_NO_PAD, salt.as_slice()),
            cipher: EnrollmentCipher::AesGcm256,
            iv: Engine::encode(&URL_SAFE_NO_PAD, iv.as_slice()),
            ct: Engine::encode(&URL_SAFE_NO_PAD, ciphertext.as_slice()),
        };
        let encoded = serde_json::to_vec(&envelope)
            .map_err(|error| EnrollmentError::Serialize(error.into()))?;
        Ok(Engine::encode(&URL_SAFE_NO_PAD, encoded.as_slice()))
    }
}

#[cfg(test)]
mod tests {
    use super::{CheckedEnrollmentIssuance, EnrollmentIssuance};
    use crate::auth::enrollment::{
        CheckedEnrollmentEnvelope, EnrollmentEntryLabel, EnrollmentInvite, EnrollmentIssueInput,
        EnrollmentKeyringTarget, EnrollmentProvider, EnrollmentProviders, GithubEnrollmentToken,
        OAuthAccountIdentity, OAuthFileEnrollment, PersonalEnrollmentProvider,
        S3EnrollmentConnection, S3EnrollmentKey, S3EnrollmentLocation, SharedEnrollmentProvider,
    };
    use crate::{EnrollmentError, EnrollmentField};
    use crate::{IsoTimestamp, ProviderSecretText, S3KeyPrefix, SymmetricKey};
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use ed25519_dalek::SigningKey;
    use serde_json::json;
    use std::error::Error;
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
            vault.keys.secrets_key = SymmetricKey::parse(Self::TEST_SECRETS_KEY)?;
            vault.keys.members_key = SymmetricKey::parse(Self::TEST_MEMBERS_KEY)?;
            Ok(Self {
                providers: EnrollmentProviders::from(EnrollmentProvider::from(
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
                Err(actual) => actual.assert_rejection(expected),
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
        input.providers = EnrollmentProviders::from(EnrollmentProvider::from(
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
        input.providers = EnrollmentProviders::from(EnrollmentProvider::from(
            PersonalEnrollmentProvider::local(),
        ));
        EnrollmentIssuance {
            input: &input,
            password: "pw",
            entry_label: "",
        }
        .expect_rejection(&EnrollmentError::MissingField {
            field: EnrollmentField::IdentityLabel,
        })?;
        Ok(())
    }

    #[test]
    fn checked_issuance_trims_only_the_existing_fields_and_keeps_wire_parameters()
    -> anyhow::Result<()> {
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::from(EnrollmentProvider::from(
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
        let checked = CheckedEnrollmentEnvelope::parse_current(&format!(" {code} "))?;
        let wire = checked.envelope();
        assert_eq!(wire.entry_id, "entry");
        assert_eq!(
            wire.entry_label,
            EnrollmentEntryLabel::Labeled("Phone".to_owned())
        );
        assert_eq!(wire.issued_at, input.issued_at);
        assert_eq!(serde_json::to_string(&wire.kdf)?, r#""pbkdf2-sha256""#);
        assert_eq!(
            wire.iterations,
            crate::EnrollmentKeyDerivationIterations::from(210_000)
        );
        assert_eq!(serde_json::to_string(&wire.cipher)?, r#""aes-gcm-256""#);
        assert_eq!(
            Engine::decode(&URL_SAFE_NO_PAD, wire.salt.as_str())?.len(),
            16
        );
        assert_eq!(
            Engine::decode(&URL_SAFE_NO_PAD, wire.iv.as_str())?.len(),
            12
        );
        let decrypted = checked.decrypt(" password ")?;
        assert_eq!(decrypted.providers, input.providers);
        assert_eq!(decrypted.keyring.label, "Vault");
        assert_eq!(decrypted.entry_id, "entry");
        assert_eq!(decrypted.issued_at, input.issued_at);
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
    fn an_s3_invite_carries_the_connection_and_key_only_inside_the_ciphertext() -> anyhow::Result<()>
    {
        let secret = "TEST-ONLY-device-a-secret-not-real";
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::from(EnrollmentProvider::from(
                PersonalEnrollmentProvider::from(S3EnrollmentConnection {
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
            EnrollmentProvider::from(PersonalEnrollmentProvider::from(S3EnrollmentConnection {
                location: S3EnrollmentLocation {
                    endpoint: "http://127.0.0.1:8333".to_owned(),
                    region: "us-east-1".to_owned(),
                    bucket: "nook-dev".to_owned(),
                    key_prefix: S3KeyPrefix::BucketRoot,
                },
                key: S3EnrollmentKey::JoinerProvides,
            }));
        let github = EnrollmentProvider::from(PersonalEnrollmentProvider::github(
            GithubEnrollmentToken::Included {
                pat: ProviderSecretText::try_from(token.to_owned())?,
            },
            "team-vault".to_owned(),
        ));
        let drive = EnrollmentProvider::from(SharedEnrollmentProvider::google_drive(
            "joiner@example.com".to_owned(),
            "folder-1".to_owned(),
        ));
        let mut input = EnrollmentIssueInput::github_fixture()?;
        let local = EnrollmentProvider::from(PersonalEnrollmentProvider::local());
        let icloud = EnrollmentProvider::from(SharedEnrollmentProvider::icloud(
            "member@icloud.com".to_owned(),
            r#"icloud-share-v1:{"shortGuid":"guid"}"#.to_owned(),
        ));
        input.providers = EnrollmentProviders::new(s3, vec![github, drive, icloud, local]);
        let code = EnrollmentIssuance {
            input: &input,
            password: "invite passphrase",
            entry_label: "",
        }
        .check()?
        .issue()?;
        let checked = CheckedEnrollmentEnvelope::parse(&code)?;
        let outer = serde_json::to_string(checked.envelope())?;
        for private in [
            token,
            "joiner@example.com",
            "member@icloud.com",
            "invite passphrase",
        ] {
            assert!(!outer.contains(private));
        }
        let decrypted = checked.decrypt("invite passphrase")?;
        assert_eq!(decrypted.providers, input.providers);
        Ok(())
    }

    #[test]
    fn personal_oauth_file_provider_roundtrips_inside_encrypted_payload() -> anyhow::Result<()> {
        let input = EnrollmentIssueInput {
            providers: EnrollmentProviders::from(EnrollmentProvider::from(
                PersonalEnrollmentProvider::from(OAuthFileEnrollment::GoogleDrive {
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
    fn rejects_malformed_codes() -> anyhow::Result<()> {
        let malformed = Engine::encode(
            &URL_SAFE_NO_PAD,
            serde_json::to_vec(&json!({"provider": {"type": "local"}}))?.as_slice(),
        );
        let Err(err) = CheckedEnrollmentEnvelope::parse(&malformed) else {
            anyhow::bail!("malformed code passed structural admission");
        };
        assert!(matches!(err, EnrollmentError::InvalidCode(_)));
        assert_eq!(err.to_string(), "Invalid enrollment code.");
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

        let checked = CheckedEnrollmentEnvelope::parse(&code)?;
        let outer = serde_json::to_string(checked.envelope())?;
        assert!(!outer.contains("github_pat_11AAAAbbbbCCCC"));
        assert!(!outer.contains("Team vault"));
        assert!(!outer.contains("invite-pass-42"));
        let decrypted = checked.decrypt("invite-pass-42")?;
        assert_eq!(decrypted.invite, input.invite);
        assert_eq!(
            SigningKey::try_from(&decrypted.invite.signing_seed)?.verifying_key(),
            SigningKey::try_from(&input.invite.signing_seed)?.verifying_key()
        );
        let Err(error) = CheckedEnrollmentEnvelope::parse(&code)?.decrypt("wrong-pass") else {
            anyhow::bail!("wrong password decrypted an enrollment code");
        };
        assert!(matches!(
            error,
            EnrollmentError::WrongPassword(crate::EnrollmentDecryptionError::Decrypt(_))
        ));
        assert!(
            error
                .source()
                .and_then(Error::source)
                .is_some_and(<dyn Error>::is::<aes_gcm::Error>)
        );
        assert_eq!(
            error.to_string(),
            "This passphrase does not decrypt this enrollment code."
        );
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
                field: EnrollmentField::InviteVaults
            })
        ));
        Ok(())
    }
}
