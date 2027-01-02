#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

//! Local app-key protection. Only the random word sampler and input parser
//! are shared with recovery. This operation never creates a recovery member.
use super::{
    AES_GCM_NONCE_LEN, AES_KEY_LEN, Aes256Gcm, Array, Deserialize, DeviceIdentitySecret,
    DeviceKeyProtectionError, DeviceKeyProtectionResult, Engine, KeyInit, ProtectionField,
    Serialize, URL_SAFE_NO_PAD, WrappedDeviceIdentity, WrappedDeviceIdentityV3, Zeroizing,
};
use crate::ids::DevicePassphraseEncryption;
use crate::{
    AppId, AppKey, DeviceKeyDecryptionError, DeviceKeyDerivationError, DeviceKeyProtectionField,
    DeviceKeyRandomError, EncodedDeviceKeyProtectionField, RecoveryPhrase, RecoveryStrength,
    TypedRecoveryWords,
};
use scrypt::{Params, scrypt};
use secrecy::{ExposeSecret, SecretBox, SecretString};

const SALT_LEN: usize = 32;

/// An enrollment challenge can only originate from a fresh random draw.
pub struct GeneratedDevicePassphrase(Zeroizing<String>);

/// Extension display text, formatted only after strict wire admission.
/// The fixed browser encoder borrows the protected words until serialization ends.
#[derive(tsify::Tsify)]
#[tsify(type = "string")]
pub struct DevicePassphraseDisplay(SecretString);

impl TryFrom<SecretBox<String>> for DevicePassphraseDisplay {
    type Error = DeviceKeyProtectionError;

    fn try_from(words: SecretBox<String>) -> DeviceKeyProtectionResult<Self> {
        let text = words.expose_secret();
        let canonical = GeneratedDevicePassphrase::canonical(text)?;
        let true = &*canonical == text else {
            return Err(DeviceKeyProtectionError::InvalidField(
                DeviceKeyProtectionField::DevicePassphrase,
            ));
        };
        Ok(Self(GeneratedDevicePassphrase::format_words(text)))
    }
}

impl Serialize for DevicePassphraseDisplay {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(words) = self;
        serializer.serialize_str(words.expose_secret())
    }
}

/// The one-time proof that the generated challenge was repeated.
pub struct ConfirmedDevicePassphrase(Zeroizing<String>);

/// Whether typed words are the generated challenge. Malformed input (a wrong
/// word count or a word outside the list) cannot be the challenge, so it
/// `Differs` like any other mistyped entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevicePassphraseEntry {
    Matches,
    Differs,
}

pub struct DevicePassphraseUnlock<'a> {
    pub stored_device_id: &'a AppId,
    pub pin: &'a str,
}

impl GeneratedDevicePassphrase {
    pub fn generate() -> DeviceKeyProtectionResult<Self> {
        let phrase =
            RecoveryPhrase::draw(RecoveryStrength::High).map_err(DeviceKeyRandomError::Words)?;
        Ok(Self(Zeroizing::new(phrase.words().join(" "))))
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Show a single phrase without changing the space-delimited scrypt input.
    #[must_use]
    pub fn display(&self) -> SecretString {
        Self::format_words(self.expose())
    }

    fn format_words(canonical: &str) -> SecretString {
        canonical.replace(' ', "-").into()
    }

    fn canonical(text: &str) -> Result<Zeroizing<String>, DeviceKeyDecryptionError> {
        // Bound input before the separator-free word segmentation pass.
        if text.len() > 256 {
            return Err(DeviceKeyDecryptionError::TooLong);
        }
        let phrase = RecoveryPhrase::parse(
            &TypedRecoveryWords::from(text.to_owned()),
            RecoveryStrength::High,
        )
        .map_err(|error| match error {
            crate::RecoveryPassphraseError::Empty
            | crate::RecoveryPassphraseError::WordCount { .. } => {
                DeviceKeyDecryptionError::WordCount(error)
            }
            other => DeviceKeyDecryptionError::Words(other),
        })?;
        Ok(Zeroizing::new(phrase.words().join(" ")))
    }

    fn verify(&self, typed: &str) -> Result<(), DeviceKeyDecryptionError> {
        if Self::canonical(typed)? != self.0 {
            return Err(DeviceKeyDecryptionError::Mismatch);
        }
        Ok(())
    }

    /// Compare typed words with the challenge under the same normalization
    /// unlock uses, without spending the challenge.
    #[must_use]
    pub fn check(&self, typed: &str) -> DevicePassphraseEntry {
        match self.verify(typed) {
            Ok(()) => DevicePassphraseEntry::Matches,
            Err(_) => DevicePassphraseEntry::Differs,
        }
    }

    pub fn confirm(self, typed: &str) -> DeviceKeyProtectionResult<ConfirmedDevicePassphrase> {
        self.verify(typed)?;
        Ok(ConfirmedDevicePassphrase(self.0))
    }
}

/// The V3 device passphrase has one fixed algorithm suite. No stored cost or algorithm
/// selectors can alter the work performed on a browser storage read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WordPinEnvelope {
    salt: String,
    nonce: String,
    ciphertext: String,
}

struct DevicePassphraseCipher<'a> {
    words: &'a str,
    salt: &'a [u8; SALT_LEN],
}

impl DevicePassphraseCipher<'_> {
    fn derive(&self) -> Result<Aes256Gcm, DeviceKeyDerivationError> {
        let params = Params::new(18, 8, 1)?;
        let mut key = Zeroizing::new([0_u8; AES_KEY_LEN]);
        scrypt(
            self.words.as_bytes(),
            self.salt,
            &params,
            key.as_mut_slice(),
        )?;
        Ok(Aes256Gcm::new((&*key).into()))
    }
}

impl ConfirmedDevicePassphrase {
    pub fn protect(self) -> DeviceKeyProtectionResult<(AppKey, WrappedDeviceIdentity)> {
        let app = AppKey::generate();
        let wrapped = self.protect_app_key(&app)?;
        Ok((app, wrapped))
    }

    pub fn protect_app_key(
        self,
        app_key: &AppKey,
    ) -> DeviceKeyProtectionResult<WrappedDeviceIdentity> {
        let mut salt = [0_u8; SALT_LEN];
        let mut nonce = [0_u8; AES_GCM_NONCE_LEN];
        getrandom::fill(&mut salt).map_err(DeviceKeyRandomError::Bytes)?;
        getrandom::fill(&mut nonce).map_err(DeviceKeyRandomError::Bytes)?;
        let cipher = DevicePassphraseCipher {
            words: &self.0,
            salt: &salt,
        }
        .derive()?;
        let ciphertext = DevicePassphraseEncryption {
            cipher: &cipher,
            nonce: &Array(nonce),
        }
        .seal(app_key)?;
        Ok(WrappedDeviceIdentity::WordPin(WordPinEnvelope {
            salt: URL_SAFE_NO_PAD.encode(salt),
            nonce: URL_SAFE_NO_PAD.encode(nonce),
            ciphertext: URL_SAFE_NO_PAD.encode(ciphertext.as_slice()),
        }))
    }
}

struct SealedDevicePassphraseIdentity {
    salt: [u8; SALT_LEN],
    nonce: [u8; AES_GCM_NONCE_LEN],
    ciphertext: [u8; 77 + 16],
}

impl WordPinEnvelope {
    fn decode(&self) -> DeviceKeyProtectionResult<SealedDevicePassphraseIdentity> {
        Ok(SealedDevicePassphraseIdentity {
            salt: ProtectionField {
                name: EncodedDeviceKeyProtectionField::Salt,
                encoded: &self.salt,
            }
            .fixed()?,
            nonce: ProtectionField {
                name: EncodedDeviceKeyProtectionField::Nonce,
                encoded: &self.nonce,
            }
            .fixed()?,
            ciphertext: ProtectionField {
                name: EncodedDeviceKeyProtectionField::Ciphertext,
                encoded: &self.ciphertext,
            }
            .fixed()?,
        })
    }

    pub(super) fn validate(&self) -> DeviceKeyProtectionResult<()> {
        self.decode().map(|_| ())
    }
}

impl WrappedDeviceIdentityV3 {
    pub fn unlock_device_passphrase(
        &self,
        input: &DevicePassphraseUnlock<'_>,
    ) -> DeviceKeyProtectionResult<DeviceIdentitySecret> {
        let Self::WordPin(envelope) = self else {
            return Err(DeviceKeyProtectionError::InvalidField(
                DeviceKeyProtectionField::Protection,
            ));
        };
        let sealed = envelope.decode()?;
        let words = GeneratedDevicePassphrase::canonical(input.pin)?;
        let cipher = DevicePassphraseCipher {
            words: &words,
            salt: &sealed.salt,
        }
        .derive()?;
        input
            .stored_device_id
            .bind_passphrase(DevicePassphraseEncryption {
                cipher: &cipher,
                nonce: &Array(sealed.nonce),
            })
            .open(&sealed.ciphertext)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KeyringId, LocalKeyStore, LocalKeyStoreVersions, WrappedDeviceIdentityVersions};
    use nook_app_common::VersionFamily;
    use std::error::Error;

    #[test]
    fn only_a_confirmed_generated_phrase_can_enroll() -> anyhow::Result<()> {
        let challenge = GeneratedDevicePassphrase::generate()?;
        assert_eq!(challenge.expose().split_whitespace().count(), 5);
        let shown = challenge.display();
        let display = shown.expose_secret();
        assert!(display.split('-').eq(challenge.expose().split(' ')));
        let admit = |value: &str| {
            DevicePassphraseDisplay::try_from(SecretBox::new(Box::new(value.to_owned())))
        };
        let admitted = admit(challenge.expose())?;
        let mut wire = Zeroizing::new(Vec::new());
        serde_json::to_writer(&mut *wire, &admitted)?;
        assert!(
            serde_json::from_slice::<&str>(&wire)?.eq(display),
            "serialized device passphrase differs from the displayed phrase"
        );
        assert!(matches!(
            admit(display),
            Err(DeviceKeyProtectionError::InvalidField(
                DeviceKeyProtectionField::DevicePassphrase
            ))
        ));
        for spelling in [challenge.expose(), display] {
            assert_eq!(challenge.check(spelling), DevicePassphraseEntry::Matches);
        }
        for invalid in [
            Zeroizing::new(display.replacen('-', " ", 1)),
            Zeroizing::new(display.replace('-', "--")),
            Zeroizing::new(display.to_uppercase()),
        ] {
            assert!(admit(&invalid).is_err());
        }
        let Err(error) = challenge.confirm("123456") else {
            anyhow::bail!("accepted unknown device words");
        };
        let cause = error
            .source()
            .ok_or_else(|| anyhow::anyhow!("missing word rejection"))?;
        assert!(matches!(
            cause.downcast_ref::<DeviceKeyDecryptionError>(),
            Some(DeviceKeyDecryptionError::Words(
                crate::RecoveryPassphraseError::UnknownWords(_)
            ))
        ));
        assert!(matches!(
            cause
                .source()
                .and_then(|error| error.downcast_ref::<crate::RecoveryPassphraseError>()),
            Some(crate::RecoveryPassphraseError::UnknownWords(_))
        ));
        assert!(!format!("{error:?} {error} {cause:?} {cause}").contains("123456"));
        let another = GeneratedDevicePassphrase::generate()?;
        let different = GeneratedDevicePassphrase::generate()?;
        assert!(another.confirm(different.expose()).is_err());
        assert!(admit(&"a".repeat(257)).is_err());
        Ok(())
    }

    #[test]
    fn checking_typed_words_keeps_the_challenge_for_a_later_confirm() -> anyhow::Result<()> {
        let challenge = GeneratedDevicePassphrase::generate()?;
        let shown = Zeroizing::new(challenge.expose().to_owned());
        assert_eq!(challenge.check(&shown), DevicePassphraseEntry::Matches);
        let retyped = Zeroizing::new(format!("  {}  ", shown.to_uppercase().replace(' ', "   ")));
        assert_eq!(challenge.check(&retyped), DevicePassphraseEntry::Matches);

        let mut words: Vec<&str> = shown.split(' ').collect();
        let other = GeneratedDevicePassphrase::generate()?;
        let replacement = other
            .expose()
            .split(' ')
            .find(|word| !words.contains(word))
            .ok_or_else(|| anyhow::anyhow!("no distinct word drawn"))?;
        if let Some(last) = words.last_mut() {
            *last = replacement;
        }
        let one_word_off = Zeroizing::new(words.join(" "));
        assert_eq!(
            challenge.check(&one_word_off),
            DevicePassphraseEntry::Differs
        );

        let short = Zeroizing::new(shown.split(' ').skip(1).collect::<Vec<_>>().join(" "));
        for malformed in [
            "",
            "123456",
            "notalistword",
            short.as_str(),
            &"a".repeat(257),
        ] {
            assert_eq!(challenge.check(malformed), DevicePassphraseEntry::Differs);
        }

        assert!(challenge.confirm(&retyped).is_ok());
        Ok(())
    }

    #[test]
    fn sealed_app_and_signer_require_the_correct_words_and_app() -> anyhow::Result<()> {
        let challenge = GeneratedDevicePassphrase::generate()?;
        let words = Zeroizing::new(challenge.expose().to_owned());
        let display = challenge.display();
        let (app, wrapped) = challenge.confirm(display.expose_secret())?.protect()?;
        assert_eq!(
            crate::DeviceProtectionMode::from(&wrapped),
            crate::DeviceProtectionMode::WordPin
        );
        assert!(matches!(
            crate::PasskeyAssertionRequest::try_from(&wrapped),
            Err(DeviceKeyProtectionError::InvalidField(
                DeviceKeyProtectionField::Protection
            ))
        ));
        let id = KeyringId::generate()?;
        let seed = crate::SigningSeedHex::try_from("11".repeat(32))?;
        let entry = app
            .prepare_local_protection(wrapped)?
            .seal(crate::KeyringSigningSeed {
                app_id: app.app_id(),
                keyring_id: id.clone(),
                seed: &seed,
            })?;
        let store = LocalKeyStore::try_from(vec![entry])?;
        let wire = serde_json::to_string(&LocalKeyStoreVersions::from(store))?;
        assert!(!wire.contains(words.as_str()));
        assert!(!wire.contains(display.expose_secret()));
        assert!(!wire.contains(&"11".repeat(32)));
        assert!(!wire.contains(app.secret_string().as_str()));
        let loaded = serde_json::from_str::<LocalKeyStoreVersions>(&wire)?.curr();
        loaded.validate()?;
        let entry = loaded.entry(&id).require_protected()?;
        let mut wrapped = entry.wrapped_app_key();
        let input = DevicePassphraseUnlock {
            stored_device_id: entry.app_id(),
            pin: &words,
        };
        let opened = wrapped.unlock_device_passphrase(&input)?;
        let displayed = wrapped.unlock_device_passphrase(&DevicePassphraseUnlock {
            pin: display.expose_secret(),
            ..input
        })?;
        let same_identity = opened == displayed;
        assert!(same_identity);
        let unlocked = AppKey::try_from(&opened)?;
        let seed_matches = entry.open_signing_seed(&unlocked)? == seed;
        assert!(seed_matches);
        let wrong = GeneratedDevicePassphrase::generate()?;
        assert!(
            wrapped
                .unlock_device_passphrase(&DevicePassphraseUnlock {
                    pin: wrong.expose(),
                    ..input
                })
                .is_err()
        );
        assert!(
            wrapped
                .unlock_device_passphrase(&DevicePassphraseUnlock {
                    stored_device_id: AppKey::generate().app_id(),
                    ..input
                })
                .is_err()
        );
        let WrappedDeviceIdentity::WordPin(record) = &mut wrapped else {
            anyhow::bail!("expected device passphrase protection");
        };
        record.ciphertext = URL_SAFE_NO_PAD.encode([0; 93]);
        assert!(wrapped.unlock_device_passphrase(&input).is_err());
        Ok(())
    }

    #[test]
    fn malformed_or_downgraded_records_are_rejected_before_key_derivation() -> anyhow::Result<()> {
        let envelope = WordPinEnvelope {
            salt: URL_SAFE_NO_PAD.encode([0; SALT_LEN]),
            nonce: URL_SAFE_NO_PAD.encode([0; AES_GCM_NONCE_LEN]),
            ciphertext: URL_SAFE_NO_PAD.encode([0; 93]),
        };
        let key = WrappedDeviceIdentity::WordPin(envelope.clone());
        key.validate_for_storage()?;
        assert!(WrappedDeviceIdentity::migrate_v3_6_0(&serde_json::to_string(&key)?).is_err());
        let wire = serde_json::to_string(&WrappedDeviceIdentityVersions::from(key))?;
        for invalid in [
            wire.replace("V3", "V2"),
            wire.replace("word-pin", "pin"),
            wire.replace(r#""salt":"#, r#""logN":1,"salt":"#),
        ] {
            assert!(serde_json::from_str::<WrappedDeviceIdentityVersions>(&invalid).is_err());
        }
        for (invalid, expected) in [
            (
                WordPinEnvelope {
                    salt: String::new(),
                    ..envelope.clone()
                },
                EncodedDeviceKeyProtectionField::Salt,
            ),
            (
                WordPinEnvelope {
                    nonce: String::new(),
                    ..envelope.clone()
                },
                EncodedDeviceKeyProtectionField::Nonce,
            ),
            (
                WordPinEnvelope {
                    ciphertext: String::new(),
                    ..envelope
                },
                EncodedDeviceKeyProtectionField::Ciphertext,
            ),
        ] {
            assert!(matches!(
                WrappedDeviceIdentity::WordPin(invalid).validate_for_storage(),
                Err(DeviceKeyProtectionError::InvalidField(DeviceKeyProtectionField::Encoded(field, crate::ProtectionFieldError::TooShort))) if field == expected
            ));
        }
        Ok(())
    }
}
