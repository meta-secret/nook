use std::{
    io::{self, Read, Write},
    iter,
};

use crate::errors::{
    AgeEncryptionSetupError, AgeHeaderError, VaultCryptoError, VaultCryptoResult,
    VaultDecryptionSetupError,
};
use crate::wire::DecryptedBytes;
use crate::{AgeArmoredCiphertext, DecryptedPlaintext, SymmetricKey};
use age::scrypt;

/// Session-scoped age encryptor/decryptor.
///
/// Derives scrypt identity and recipient once. The browser vault key is high-entropy
/// random bytes (not a human passphrase), so we use a lower scrypt work factor than age's
/// default ~1s target for new encryptions. Existing records keep their embedded factor.
pub struct VaultCrypto {
    identity: scrypt::Identity,
    recipient: scrypt::Recipient,
}

/// scrypt N = 2^10. The input is a uniformly random 256-bit vault key, not a
/// human password, so password-hardening does not add meaningful resistance to
/// guessing attacks. Existing records retain and advertise their embedded work
/// factor; this only makes new per-record encryption practical in browser WASM.
const PROGRAMMATIC_SCRYPT_LOG_N: u8 = 10;

enum AgeEnvelope {
    Passphrase,
    Recipient,
    Invalid,
}

impl AgeArmoredCiphertext {
    /// Require a recipient envelope for keys sealed to an app or device.
    #[must_use]
    pub fn is_recipient_envelope(raw: &str) -> bool {
        matches!(AgeEnvelope::inspect(raw), AgeEnvelope::Recipient)
    }

    /// Check the full framing of a stored age file. Only decryption authenticates it.
    #[must_use]
    pub fn is_armored(raw: &str) -> bool {
        matches!(
            AgeEnvelope::inspect(raw),
            AgeEnvelope::Passphrase | AgeEnvelope::Recipient
        )
    }
}

impl AgeEnvelope {
    fn inspect(text: &str) -> Self {
        use age::armor::ArmoredReader;

        const BEGIN: &str = "-----BEGIN AGE ENCRYPTED FILE-----";
        const END: &str = "-----END AGE ENCRYPTED FILE-----";
        // An age v1 STREAM frame must at least contain its final authentication tag.
        const FINAL_TAG_BYTES: u64 = 16;
        let mut lines = text.lines();
        if lines.next() != Some(BEGIN) || lines.next_back() != Some(END) {
            return Self::Invalid;
        }
        let mut armor = ArmoredReader::new(text.as_bytes());
        let Ok(decryptor) = age::Decryptor::new_buffered(&mut armor) else {
            return Self::Invalid;
        };
        let kind = if decryptor.is_scrypt() {
            Self::Passphrase
        } else {
            Self::Recipient
        };
        // Consume the payload and footer so trailing data cannot hide behind a valid header.
        match io::copy(&mut armor, &mut io::sink()) {
            Ok(bytes) if bytes >= FINAL_TAG_BYTES => kind,
            Ok(_) | Err(_) => Self::Invalid,
        }
    }
}

impl VaultCrypto {
    pub fn new(passphrase: &SymmetricKey) -> VaultCryptoResult<Self> {
        let mut recipient = passphrase.scrypt_recipient();
        recipient.set_work_factor(PROGRAMMATIC_SCRYPT_LOG_N);
        Ok(Self {
            identity: passphrase.scrypt_identity(),
            recipient,
        })
    }

    /// Catalog buckets have always used the programmatic work factor. Never
    /// let an imported cache envelope request additional work at unlock.
    pub fn for_search_catalog(vault_key: &SymmetricKey) -> VaultCryptoResult<Self> {
        let mut crypto = Self::new(vault_key)?;
        crypto
            .identity
            .set_max_work_factor(PROGRAMMATIC_SCRYPT_LOG_N);
        Ok(crypto)
    }

    /// Check the complete catalog envelope without accessing a key.
    #[must_use]
    pub fn is_search_catalog_envelope(ciphertext: &AgeArmoredCiphertext) -> bool {
        let text = ciphertext.as_str();
        text.ends_with('\n') && matches!(AgeEnvelope::inspect(text), AgeEnvelope::Passphrase)
    }

    pub fn encrypt_value(
        &self,
        plaintext: impl AsRef<str>,
    ) -> VaultCryptoResult<AgeArmoredCiphertext> {
        use age::armor::{ArmoredWriter, Format};

        let encryptor =
            age::Encryptor::with_recipients(iter::once(&self.recipient as &dyn age::Recipient))
                .map_err(AgeEncryptionSetupError)
                .map_err(Box::new)
                .map_err(VaultCryptoError::EncryptSetup)?;

        let mut armored = Vec::new();
        let armor_writer = ArmoredWriter::wrap_output(&mut armored, Format::AsciiArmor)
            .map_err(VaultCryptoError::ArmorWrap)?;
        let mut writer = encryptor
            .wrap_output(armor_writer)
            .map_err(VaultCryptoError::Encrypt)?;
        writer
            .write_all(plaintext.as_ref().as_bytes())
            .map_err(VaultCryptoError::Write)?;
        writer
            .finish()
            .map_err(VaultCryptoError::Finish)?
            .finish()
            .map_err(VaultCryptoError::ArmorFinish)?;

        let armored = String::from_utf8(armored).map_err(|error| {
            use zeroize::Zeroize;
            let reason = error.utf8_error();
            error.into_bytes().zeroize();
            VaultCryptoError::InvalidUtf8Armor(reason)
        })?;
        Ok(AgeArmoredCiphertext::from_trusted_armored(armored))
    }

    pub fn decrypt_value(
        &self,
        armored: &AgeArmoredCiphertext,
    ) -> VaultCryptoResult<DecryptedPlaintext> {
        use age::armor::ArmoredReader;

        let decryptor =
            age::Decryptor::new_buffered(ArmoredReader::new(armored.as_str().as_bytes()))
                .map_err(AgeHeaderError::from)
                .map_err(VaultDecryptionSetupError::Header)
                .map_err(VaultCryptoError::DecryptSetup)?;

        let mut reader = decryptor
            .decrypt(iter::once(&self.identity as &dyn age::Identity))
            .map_err(VaultCryptoError::Decrypt)?;

        let mut decrypted = zeroize::Zeroizing::new(Vec::new());
        reader
            .read_to_end(&mut decrypted)
            .map_err(|error| VaultCryptoError::Read(error.into()))?;
        DecryptedPlaintext::try_from(DecryptedBytes(decrypted))
            .map_err(|error| VaultCryptoError::Read(error.into()))
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::time;

    use super::*;
    use crate::SymmetricKey;

    fn test_key() -> anyhow::Result<SymmetricKey> {
        Ok(SymmetricKey::parse(
            "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef",
        )?)
    }

    #[test]
    fn rejected_armor_retains_the_reason_without_the_offending_byte() -> anyhow::Result<()> {
        let crypto = VaultCrypto::new(&test_key()?)?;
        let invalid = AgeArmoredCiphertext::from_trusted_armored(format!(
            "-----BEGIN AGE ENCRYPTED FILE-----\n{}\n-----END AGE ENCRYPTED FILE-----\n",
            "!".repeat(64)
        ));
        let Err(error) = crypto.decrypt_value(&invalid) else {
            anyhow::bail!("malformed armor decrypted");
        };
        assert!(matches!(error, VaultCryptoError::DecryptSetup(_)));
        let cause = error
            .source()
            .and_then(Error::source)
            .and_then(Error::source)
            .and_then(|failure| failure.downcast_ref::<crate::Base64Failure>());
        assert_eq!(cause, Some(&crate::Base64Failure::InvalidByte));
        let diagnostic = format!("{error:?} {error}");
        assert!(!diagnostic.contains("InvalidByte("));
        assert!(!diagnostic.contains("33"));
        Ok(())
    }

    #[test]
    fn catalog_admission_requires_complete_canonical_passphrase_armor() -> anyhow::Result<()> {
        let key = test_key()?;
        let crypto = VaultCrypto::new(&key)?;
        let encrypted = crypto.encrypt_value("existing bucket format")?;
        assert!(VaultCrypto::is_search_catalog_envelope(&encrypted));
        assert!(AgeArmoredCiphertext::is_armored(encrypted.as_str()));
        assert!(!AgeArmoredCiphertext::is_recipient_envelope(
            encrypted.as_str()
        ));
        assert_eq!(
            VaultCrypto::for_search_catalog(&key)?
                .decrypt_value(&encrypted)?
                .as_str(),
            "existing bucket format"
        );
        let armor = encrypted.as_str();
        let (before_footer, _) = armor
            .rsplit_once("-----END")
            .ok_or_else(|| anyhow::anyhow!("missing fixture footer"))?;
        for invalid in [
            "plain text".to_owned(),
            "-----BEGIN AGE ENCRYPTED FILE-----\n-----END AGE ENCRYPTED FILE-----\n".to_owned(),
            format!("detached\n{armor}"),
            before_footer.to_owned(),
            format!("{armor}appended"),
        ] {
            assert!(!AgeArmoredCiphertext::is_armored(&invalid));
            assert!(!VaultCrypto::is_search_catalog_envelope(
                &AgeArmoredCiphertext::from_trusted_armored(invalid),
            ));
        }
        Ok(())
    }

    #[test]
    fn recipient_armor_is_a_complete_file_but_cannot_be_a_search_bucket() -> anyhow::Result<()> {
        let encrypted = crate::AppKey::generate().seal_utf8("fixture")?;
        let armor = encrypted.as_str();
        assert!(AgeArmoredCiphertext::is_armored(armor));
        assert!(AgeArmoredCiphertext::is_recipient_envelope(armor));
        assert!(!VaultCrypto::is_search_catalog_envelope(&encrypted));
        assert!(!AgeArmoredCiphertext::is_armored(&format!(
            "{armor}{armor}"
        )));
        assert!(!AgeArmoredCiphertext::is_armored(&format!("{armor}suffix")));
        assert!(!AgeArmoredCiphertext::is_armored(&format!("prefix{armor}")));
        Ok(())
    }

    #[test]
    fn wrong_passphrase_fails() -> anyhow::Result<()> {
        let crypto = VaultCrypto::new(&test_key()?)?;
        let encrypted = crypto.encrypt_value("secret")?;
        let wrong = VaultCrypto::new(&SymmetricKey::parse("cafebabe".repeat(8).as_str())?)?;
        assert!(wrong.decrypt_value(&encrypted).is_err());
        Ok(())
    }

    #[test]
    fn encrypt_is_nondeterministic() -> anyhow::Result<()> {
        let crypto = VaultCrypto::new(&test_key()?)?;
        let a = crypto.encrypt_value("same")?;
        let b = crypto.encrypt_value("same")?;
        assert_ne!(a, b);
        assert_eq!(crypto.decrypt_value(&a)?.as_str(), "same");
        assert_eq!(crypto.decrypt_value(&b)?.as_str(), "same");
        Ok(())
    }

    #[test]
    fn bulk_roundtrip_is_practical_for_password_manager_imports() -> anyhow::Result<()> {
        let started = time::Instant::now();
        let crypto = VaultCrypto::new(&test_key()?)?;
        let encrypted = (0..1_300)
            .map(|index| crypto.encrypt_value(format!("secret-{index}")))
            .collect::<Result<Vec<_>, _>>()?;
        for (index, ciphertext) in encrypted.iter().enumerate() {
            assert_eq!(
                crypto.decrypt_value(ciphertext)?.as_str(),
                format!("secret-{index}")
            );
        }
        assert!(
            started.elapsed() < time::Duration::from_secs(30),
            "1,300-record roundtrip took {:?}",
            started.elapsed()
        );
        Ok(())
    }
}
