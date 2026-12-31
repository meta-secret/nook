#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Canonical fields and their vault key stay bound until digest completion.
use super::metadata::{FingerprintText, ImportMetadataPolicy, ProviderNotes};
use crate::{
    DomesticAccountSecret, InternationalAccountSecret, PasskeyCredentialKey, SecretValue,
    SymmetricKey,
};
use hmac::Mac;
use nook_auth2::{ValidationError, ValidationResult};
use nook_event_log::SecretFingerprint;
use zeroize::{Zeroize, Zeroizing};
const IDENTITY_DOMAIN: &[u8] = b"nook/secret-identity/v1\0";
const VERSION_DOMAIN: &[u8] = b"nook/secret-version/v1\0";
const IDENTITY_FINGERPRINT_SCHEME: &str = "hmac-sha256:v1:";
const SECRET_VERSION_FINGERPRINT_SCHEME: &str = "hmac-sha256:v2:";

pub(super) enum FingerprintKind {
    Identity,
    Version,
}

struct FingerprintProfile {
    domain: &'static [u8],
    scheme: &'static str,
}

impl From<FingerprintKind> for FingerprintProfile {
    fn from(kind: FingerprintKind) -> Self {
        match kind {
            FingerprintKind::Identity => Self {
                domain: IDENTITY_DOMAIN,
                scheme: IDENTITY_FINGERPRINT_SCHEME,
            },
            FingerprintKind::Version => Self {
                domain: VERSION_DOMAIN,
                scheme: SECRET_VERSION_FINGERPRINT_SCHEME,
            },
        }
    }
}

pub(super) struct FingerprintRequest<'a> {
    pub(super) value: &'a SecretValue,
    pub(super) secrets_key: &'a SymmetricKey,
}
impl<'a> FingerprintRequest<'a> {
    pub(super) fn prepare(self, kind: FingerprintKind) -> CanonicalSecretFingerprint<'a> {
        let canonical = match kind {
            FingerprintKind::Identity => CanonicalSecretBytes::identity(self.value),
            FingerprintKind::Version => CanonicalSecretBytes::version(self.value),
        };
        CanonicalSecretFingerprint {
            canonical,
            kind,
            secrets_key: self.secrets_key,
        }
    }
}
pub(super) struct CanonicalSecretFingerprint<'a> {
    canonical: CanonicalSecretBytes,
    kind: FingerprintKind,
    secrets_key: &'a SymmetricKey,
}
impl CanonicalSecretFingerprint<'_> {
    pub(super) fn finish(self) -> ValidationResult<SecretFingerprint> {
        let mut mac = self
            .secrets_key
            .hmac_sha256()
            .map_err(|_| ValidationError::SecretFingerprintKeyInvalid)?;
        let CanonicalSecretBytes(bytes) = &self.canonical;
        let FingerprintProfile { domain, scheme } = self.kind.into();
        mac.update(domain);
        mac.update(bytes);
        Ok(SecretFingerprint::from_trusted(format!(
            "{scheme}{}",
            hex::encode(mac.finalize().into_bytes())
        )))
    }
}
struct CanonicalSecretBytes(Vec<u8>);
impl Drop for CanonicalSecretBytes {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}
impl CanonicalSecretBytes {
    fn append(&mut self, value: &str) {
        self.0.extend_from_slice(value.len().to_string().as_bytes());
        self.0.push(b':');
        self.0.extend_from_slice(value.as_bytes());
        self.0.push(0);
    }
    fn identity(value: &SecretValue) -> Self {
        let mut bytes = Self(Vec::new());
        match value {
            SecretValue::Login(login) => {
                bytes.append("login");
                bytes.append(
                    FingerprintText::from(login.website_url.as_str())
                        .normalized()
                        .as_str(),
                );
                bytes.append(
                    FingerprintText::from(login.username.as_str())
                        .normalized()
                        .as_str(),
                );
            }
            SecretValue::ApiKey(api_key) => {
                bytes.append("api-key");
                bytes.append(
                    FingerprintText::from(api_key.website_url.as_str())
                        .normalized()
                        .as_str(),
                );
            }
            SecretValue::SeedPhrase(seed_phrase) => {
                bytes.append("seed-phrase");
                bytes.append(
                    FingerprintText::from(seed_phrase.name.as_str())
                        .normalized()
                        .as_str(),
                );
            }
            SecretValue::SecureNote(note) => {
                bytes.append("secure-note");
                bytes.append(
                    FingerprintText::from(note.title.as_str())
                        .normalized()
                        .as_str(),
                );
            }
            SecretValue::Passkey(passkey) => {
                bytes.append("passkey");
                bytes.append(passkey.rp_id.as_str());
                bytes.append(passkey.credential_id.as_str());
            }
            SecretValue::Authenticator(authenticator) => {
                bytes.append("authenticator");
                bytes.append(
                    FingerprintText::from(authenticator.issuer.as_str())
                        .normalized()
                        .as_str(),
                );
                bytes.append(
                    FingerprintText::from(authenticator.account.as_str())
                        .normalized()
                        .as_str(),
                );
            }
            SecretValue::CreditCard(card) => {
                bytes.append("credit-card");
                bytes.append(
                    FingerprintText::from(card.title.as_str())
                        .normalized()
                        .as_str(),
                );
                bytes.append(
                    FingerprintText::from(card.cardholder_name.as_str())
                        .normalized()
                        .as_str(),
                );
                bytes.append(card.last4().as_str());
            }
            SecretValue::FileAttachment(file) => {
                bytes.append("file-attachment");
                bytes.append(
                    FingerprintText::from(file.title.as_str())
                        .normalized()
                        .as_str(),
                );
                bytes.append(
                    FingerprintText::from(file.file_name.as_str())
                        .normalized()
                        .as_str(),
                );
                bytes.append(
                    FingerprintText::from(file.mime_type.as_str())
                        .normalized()
                        .as_str(),
                );
                bytes.append(u64::from(file.size_bytes).to_string().as_str());
            }
            SecretValue::Person(person) => {
                bytes.append("person");
                bytes.append_normalized(&person.given_name);
                bytes.append_normalized(&person.family_name);
                bytes.append(person.birth_date.as_str());
            }
            SecretValue::Address(address) => {
                bytes.append("address");
                bytes.append_normalized(&address.label);
                bytes.append_normalized(&address.address_line1);
                bytes.append_normalized(&address.postal_code);
                bytes.append_normalized(&address.country);
            }
            SecretValue::IdentityDocument(document) => {
                bytes.append("identity-document");
                bytes.append(document.kind.into());
                bytes.append_normalized(&document.name_as_printed);
                bytes.append_normalized(&document.issuing_country);
                bytes.append_normalized(&document.issuer);
                bytes.append(document.last4().as_str());
            }
            SecretValue::InternationalAccount(account) => {
                bytes.append_international_identity(account);
            }
            SecretValue::DomesticAccount(account) => bytes.append_domestic_identity(account),
        }
        bytes
    }
    fn append_international_identity(&mut self, account: &InternationalAccountSecret) {
        self.append("international-account");
        self.append_normalized(&account.bank_name);
        self.append_normalized(&account.account_holder);
        self.append(account.last4().as_str());
    }
    fn append_domestic_identity(&mut self, account: &DomesticAccountSecret) {
        self.append("domestic-account");
        self.append_normalized(&account.bank_name);
        self.append_normalized(&account.account_holder);
        self.append(account.routing_number.as_str());
        self.append(account.last4().as_str());
    }
    fn append_normalized(&mut self, value: &str) {
        self.append(FingerprintText::from(value).normalized().as_str());
    }
    fn version(value: &SecretValue) -> Self {
        let mut bytes = Self::identity(value);
        match value {
            SecretValue::Login(login) => bytes.append(login.password.as_str()),
            SecretValue::ApiKey(api_key) => bytes.append(api_key.key.as_str()),
            SecretValue::SeedPhrase(seed_phrase) => {
                let seed = Zeroizing::new(
                    seed_phrase
                        .seed
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                bytes.append(seed.as_str());
            }
            SecretValue::SecureNote(note) => {
                bytes.append(
                    (ProviderNotes {
                        text: &note.note,
                        policy: ImportMetadataPolicy::General,
                    })
                    .neutral()
                    .as_str(),
                );
            }
            SecretValue::Passkey(passkey) => {
                bytes.append(passkey.user_handle.as_str());
                let PasskeyCredentialKey::Es256 {
                    public_key_cose, ..
                } = &passkey.key;
                bytes.append(public_key_cose.encoded());
                bytes.append(u32::from(passkey.signature_count).to_string().as_str());
                bytes.append(if passkey.discoverable { "1" } else { "0" });
                bytes.append(if passkey.backup_eligible { "1" } else { "0" });
                bytes.append(if passkey.backup_state { "1" } else { "0" });
            }
            SecretValue::Authenticator(authenticator) => {
                bytes.append(authenticator.secret.as_str());
                bytes.append(<&str>::from(authenticator.algorithm));
                bytes.append(authenticator.digits.to_string().as_str());
                bytes.append(authenticator.period.to_string().as_str());
                let mut backup_codes = authenticator
                    .backup_codes
                    .iter()
                    .map(|code| FingerprintText::from(code.as_str()).normalized())
                    .collect::<Vec<_>>();
                backup_codes.sort_by(|left, right| left.as_str().cmp(right.as_str()));
                for code in backup_codes {
                    bytes.append(code.as_str());
                }
            }
            SecretValue::CreditCard(card) => {
                bytes.append(card.number.as_str());
                bytes.append(card.expiration_month.as_str());
                bytes.append(card.expiration_year.as_str());
                bytes.append(card.cvv.as_str());
                bytes.append(
                    (ProviderNotes {
                        text: &card.notes,
                        policy: ImportMetadataPolicy::General,
                    })
                    .neutral()
                    .as_str(),
                );
            }
            SecretValue::FileAttachment(file) => {
                bytes.append(file.content_base64.as_str());
            }
            SecretValue::Person(person) => {
                bytes.append_normalized(&person.middle_name);
                bytes.append(person.email.as_str());
                bytes.append(person.mobile_phone.as_str());
                bytes.append(person.home_phone.as_str());
                bytes.append(person.work_phone.as_str());
            }
            SecretValue::Address(address) => {
                bytes.append_normalized(&address.address_line2);
                bytes.append_normalized(&address.city);
                bytes.append_normalized(&address.region);
            }
            SecretValue::IdentityDocument(document) => {
                bytes.append(document.number.as_str());
                bytes.append(document.issue_date.as_str());
                bytes.append(document.expiry_date.as_str());
            }
            SecretValue::InternationalAccount(account) => {
                bytes.append(account.iban.as_str());
                bytes.append(account.swift_bic.as_str());
            }
            SecretValue::DomesticAccount(account) => {
                bytes.append(account.account_number.as_str());
            }
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CanonicalSecretBytes, CanonicalSecretFingerprint, FingerprintKind, FingerprintRequest,
    };
    use crate::{
        AddressFields, AddressSecret, ApiKeySecret, CreditCardSecret, DomesticAccountFields,
        DomesticAccountSecret, FileAttachmentSecret, IdentityDocumentFields, IdentityDocumentKind,
        IdentityDocumentSecret, InternationalAccountFields, InternationalAccountSecret,
        LoginSecret, PersonFields, PersonSecret, SecretValue, SecureNoteSecret, SeedPhraseSecret,
        SymmetricKey,
    };
    use nook_auth2::ValidationResult;
    use nook_event_log::SecretFingerprint;
    use std::ptr;

    #[test]
    fn completion_consumes_one_bound_operation_without_a_replacement_key() -> anyhow::Result<()> {
        let fixture = LoginFingerprintFixture::new()?;
        let prepared = FingerprintRequest::from(&fixture).prepare(FingerprintKind::Version);
        let finish: fn(_) -> ValidationResult<SecretFingerprint> =
            CanonicalSecretFingerprint::finish;
        assert_eq!(finish(prepared)?, fixture.value.fingerprint(&fixture.key)?);
        Ok(())
    }

    struct LoginFingerprintFixture {
        value: SecretValue,
        key: SymmetricKey,
    }
    impl LoginFingerprintFixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                value: SecretValue::Login(LoginSecret {
                    website_url: " https://example.com ".to_owned(),
                    username: " alice\r\n".to_owned(),
                    password: " secret ".to_owned(),
                    notes: "ignored".to_owned(),
                }),
                key: SymmetricKey::parse(&"a".repeat(64))?,
            })
        }
    }

    impl<'a> From<&'a LoginFingerprintFixture> for FingerprintRequest<'a> {
        fn from(fixture: &'a LoginFingerprintFixture) -> Self {
            Self {
                value: &fixture.value,
                secrets_key: &fixture.key,
            }
        }
    }

    #[test]
    fn canonical_login_frames_and_digest_schemes_are_fixed() -> anyhow::Result<()> {
        let fixture = LoginFingerprintFixture::new()?;
        let identity = FingerprintRequest::from(&fixture).prepare(FingerprintKind::Identity);
        assert_eq!(
            identity.canonical.0,
            b"5:login\x0019:https://example.com\x005:alice\x00"
        );
        assert!(ptr::eq(identity.secrets_key, &raw const fixture.key));
        assert_eq!(
            identity.finish()?.as_str(),
            "hmac-sha256:v1:adcfee05e4060a40a182e52d2c882bf8695038a157c37555573b4f88586a4900"
        );
        let version = FingerprintRequest::from(&fixture).prepare(FingerprintKind::Version);
        assert_eq!(
            version.canonical.0,
            b"5:login\x0019:https://example.com\x005:alice\x008: secret \x00"
        );
        assert!(ptr::eq(version.secrets_key, &raw const fixture.key));
        assert_eq!(
            version.finish()?.as_str(),
            "hmac-sha256:v2:01f1bd07a8e721b68e5d973fe5e86917830c5081438ca066bae7acbe8bf28499"
        );
        Ok(())
    }

    #[test]
    fn framing_counts_utf8_bytes_and_prevents_field_concatenation() {
        let mut framed = CanonicalSecretBytes(Vec::new());
        framed.append("é");
        framed.append("a\0b");
        framed.append("");
        assert_eq!(framed.0, b"2:\xc3\xa9\x003:a\0b\x000:\x00");
        let mut first = CanonicalSecretBytes(Vec::new());
        first.append("ab");
        first.append("c");
        let mut second = CanonicalSecretBytes(Vec::new());
        second.append("a");
        second.append("bc");
        assert_ne!(first.0, second.0);
    }

    #[test]
    fn api_key_expiry_is_excluded_but_exact_key_bytes_are_retained() {
        let value = SecretValue::ApiKey(ApiKeySecret {
            website_url: " Example ".to_owned(),
            key: " key ".to_owned(),
            expires_at: "tomorrow".to_owned(),
        });
        assert_eq!(
            CanonicalSecretBytes::identity(&value).0,
            b"7:api-key\x007:Example\x00"
        );
        assert_eq!(
            CanonicalSecretBytes::version(&value).0,
            b"7:api-key\x007:Example\x005: key \x00"
        );
        let mut changed = value.clone();
        if let SecretValue::ApiKey(key) = &mut changed {
            key.expires_at = "later".to_owned();
        }
        assert_eq!(
            CanonicalSecretBytes::version(&value).0,
            CanonicalSecretBytes::version(&changed).0
        );
    }

    #[test]
    fn seed_phrase_whitespace_is_collapsed_only_in_the_version_field() {
        let value = SecretValue::SeedPhrase(SeedPhraseSecret {
            name: " Recovery\r\n ".to_owned(),
            seed: " alpha\t beta\n gamma ".to_owned(),
        });
        assert_eq!(
            CanonicalSecretBytes::identity(&value).0,
            b"11:seed-phrase\x008:Recovery\x00"
        );
        assert_eq!(
            CanonicalSecretBytes::version(&value).0,
            b"11:seed-phrase\x008:Recovery\x0016:alpha beta gamma\x00"
        );
    }

    #[test]
    fn secure_note_canonical_bytes_keep_only_recognized_provider_neutral_content() {
        let value = SecretValue::SecureNote(SecureNoteSecret {
            title: " Note ".to_owned(),
            note: " body\r\n\r\n## LastPass\r\n- group: Work ".to_owned(),
        });
        assert_eq!(
            CanonicalSecretBytes::identity(&value).0,
            b"11:secure-note\x004:Note\x00"
        );
        assert_eq!(
            CanonicalSecretBytes::version(&value).0,
            b"11:secure-note\x004:Note\x004:body\x00"
        );
    }

    #[test]
    fn attachment_identity_keeps_size_and_version_keeps_exact_content() {
        let value = SecretValue::FileAttachment(FileAttachmentSecret {
            title: " File ".to_owned(),
            file_name: " name.txt ".to_owned(),
            mime_type: " text/plain ".to_owned(),
            size_bytes: 3_u64.into(),
            content_base64: "YWJj".to_owned(),
        });
        assert_eq!(
            CanonicalSecretBytes::identity(&value).0,
            b"15:file-attachment\x004:File\x008:name.txt\x0010:text/plain\x001:3\x00"
        );
        assert_eq!(
            CanonicalSecretBytes::version(&value).0,
            b"15:file-attachment\x004:File\x008:name.txt\x0010:text/plain\x001:3\x004:YWJj\x00"
        );
    }

    #[test]
    fn card_framing_preserves_number_expiry_cvv_and_general_note_policy() {
        let value = SecretValue::CreditCard(CreditCardSecret {
            title: " Card ".to_owned(),
            cardholder_name: " Alice ".to_owned(),
            number: "4111111111111111".to_owned(),
            expiration_month: "01".to_owned(),
            expiration_year: "2030".to_owned(),
            cvv: "007".to_owned(),
            notes: "note\n\n## LastPass\n- group: Work".to_owned(),
        });
        assert_eq!(
            CanonicalSecretBytes::identity(&value).0,
            b"11:credit-card\x004:Card\x005:Alice\x004:1111\x00"
        );
        assert_eq!(CanonicalSecretBytes::version(&value).0,
            b"11:credit-card\x004:Card\x005:Alice\x004:1111\x0016:4111111111111111\x002:01\x004:2030\x003:007\x004:note\x00");
    }

    #[test]
    fn personal_data_framing_separates_identity_from_version_fields() -> anyhow::Result<()> {
        let person = SecretValue::Person(PersonSecret::try_from(PersonFields {
            given_name: "Ada",
            middle_name: "Augusta",
            family_name: "Lovelace",
            birth_date: "1815-12-10",
            email: "ada@example.com",
            mobile_phone: "+44 20",
            home_phone: "",
            work_phone: "",
        })?);
        assert_eq!(
            CanonicalSecretBytes::identity(&person).0,
            b"6:person\x003:Ada\x008:Lovelace\x0010:1815-12-10\x00"
        );
        assert_eq!(
            CanonicalSecretBytes::version(&person).0,
            b"6:person\x003:Ada\x008:Lovelace\x0010:1815-12-10\x007:Augusta\x0015:ada@example.com\x006:+44 20\x000:\x000:\x00"
        );
        let document = SecretValue::IdentityDocument(IdentityDocumentSecret::try_from(
            IdentityDocumentFields {
                kind: IdentityDocumentKind::Passport,
                issuer: "",
                number: "X1234567",
                issuing_country: "GB",
                issue_date: "2020-01-15",
                expiry_date: "2030-01-14",
                name_as_printed: "ADA LOVELACE",
            },
        )?);
        assert_eq!(
            CanonicalSecretBytes::identity(&document).0,
            b"17:identity-document\x008:passport\x0012:ADA LOVELACE\x002:GB\x000:\x004:4567\x00"
        );
        let account = SecretValue::InternationalAccount(InternationalAccountSecret::try_from(
            InternationalAccountFields {
                account_holder: "Ada Lovelace",
                bank_name: "Analytical Bank",
                iban: "GB82WEST12345698765432",
                swift_bic: "NWBKGB2L",
            },
        )?);
        assert_eq!(
            CanonicalSecretBytes::version(&account).0,
            b"21:international-account\x0015:Analytical Bank\x0012:Ada Lovelace\x004:5432\x0022:GB82WEST12345698765432\x008:NWBKGB2L\x00"
        );
        let domestic =
            SecretValue::DomesticAccount(DomesticAccountSecret::try_from(DomesticAccountFields {
                account_holder: "Ada Lovelace",
                bank_name: "Federal Bank",
                account_number: "000123456789",
                routing_number: "021000021",
            })?);
        assert_eq!(
            CanonicalSecretBytes::identity(&domestic).0,
            b"16:domestic-account\x0012:Federal Bank\x0012:Ada Lovelace\x009:021000021\x004:6789\x00"
        );
        assert_eq!(
            CanonicalSecretBytes::version(&domestic).0,
            b"16:domestic-account\x0012:Federal Bank\x0012:Ada Lovelace\x009:021000021\x004:6789\x0012:000123456789\x00"
        );
        Ok(())
    }

    #[test]
    fn personal_data_fingerprints_are_distinct_per_type_and_version() -> anyhow::Result<()> {
        let key = SymmetricKey::parse(&"a".repeat(64))?;
        let address = AddressSecret::try_from(AddressFields {
            label: "Home",
            address_line1: "12 Analytical Row",
            address_line2: "",
            city: "London",
            region: "",
            postal_code: "W1 1AA",
            country: "GB",
        })?;
        let mut moved = address.clone();
        moved.city = "Cambridge".to_owned();
        let original = SecretValue::Address(address);
        let moved = SecretValue::Address(moved);
        assert_eq!(
            original.identity_fingerprint(&key)?,
            moved.identity_fingerprint(&key)?
        );
        assert_ne!(original.fingerprint(&key)?, moved.fingerprint(&key)?);

        let person = SecretValue::Person(PersonSecret::try_from(PersonFields {
            given_name: "Home",
            middle_name: "",
            family_name: "12 Analytical Row",
            birth_date: "",
            email: "",
            mobile_phone: "",
            home_phone: "",
            work_phone: "",
        })?);
        assert_ne!(
            original.identity_fingerprint(&key)?,
            person.identity_fingerprint(&key)?
        );
        Ok(())
    }

    #[test]
    fn discarding_prepared_bytes_preserves_source_and_key() -> anyhow::Result<()> {
        let fixture = LoginFingerprintFixture::new()?;
        let original = fixture.value.clone();
        {
            let prepared = FingerprintRequest::from(&fixture).prepare(FingerprintKind::Version);
            assert!(ptr::eq(prepared.secrets_key, &raw const fixture.key));
        }
        assert_eq!(fixture.value, original);
        assert_eq!(fixture.key, SymmetricKey::parse(&"a".repeat(64))?);
        assert_eq!(
            fixture.value.fingerprint(&fixture.key)?.as_str(),
            "hmac-sha256:v2:01f1bd07a8e721b68e5d973fe5e86917830c5081438ca066bae7acbe8bf28499"
        );
        Ok(())
    }
}
