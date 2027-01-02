//! Device-private local change-feed checkpoints. Unlike recipient encryption,
//! only the unlocked device can produce an authenticated checkpoint.
use crate::{AppKey, Sha256Hex};
use aes_gcm::{
    Aes256Gcm,
    aead::{Aead, KeyInit, Payload, array::Array, common::InvalidLength},
};
use bytes::Bytes;
use hkdf::Hkdf;
use nook_auth2::JsonInputError;
use serde::{Serialize, de::DeserializeOwned};
use sha2::Sha256;
use std::io::{self, Write};
use zeroize::Zeroizing;

const DOMAIN: &[u8] = b"nook/local/cloud-checkpoint/v1";
const LIMIT: usize = 16 * 1024 * 1024;
const NONCE: usize = 12;
const TAG: usize = 16;

#[derive(Debug, thiserror::Error)]
pub enum CloudCheckpointError {
    #[error("Cloud checkpoint exceeds the local cache limit.")]
    Oversize,
    #[error("Cloud checkpoint exceeds the local cache limit.")]
    WriteLimit(#[source] serde_json::Error),
    #[error("Cloud checkpoint unavailable.")]
    MissingNonce,
    #[error("Cloud checkpoint unavailable.")]
    KeyDerivation(#[from] hkdf::InvalidLength),
    #[error("Cloud checkpoint unavailable.")]
    Cipher(#[from] InvalidLength),
    #[error("Cloud checkpoint unavailable.")]
    Random(#[from] getrandom::Error),
    #[error("Cloud checkpoint unavailable.")]
    Encrypt(#[source] aes_gcm::Error),
    #[error("Cloud checkpoint unavailable.")]
    Decrypt(#[source] aes_gcm::Error),
    #[error("Cloud checkpoint unavailable.")]
    Encode(#[source] JsonInputError),
    #[error("Cloud checkpoint unavailable.")]
    Decode(#[source] JsonInputError),
}

/// Validate before copying a browser-provided buffer into WASM memory.
pub struct CloudCheckpointSize(u32);

impl From<u32> for CloudCheckpointSize {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl CloudCheckpointSize {
    #[must_use]
    pub fn supported(self) -> bool {
        (NONCE + TAG..=LIMIT + NONCE + TAG).contains(&(self.0 as usize))
    }
}

#[derive(Default)]
struct BoundedJson(Zeroizing<Vec<u8>>);

impl Write for BoundedJson {
    fn write(&mut self, chunk: &[u8]) -> io::Result<usize> {
        if chunk.len() > LIMIT - self.0.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(chunk);
        Ok(chunk.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The target binds provider and logical log. The revision commits to the
/// exact placement and all admitted IDs, separately from cursor progress.
pub struct CloudCheckpointCipher<'a> {
    pub device: &'a AppKey,
    pub target: &'a Sha256Hex,
    pub revision: &'a Sha256Hex,
}

impl CloudCheckpointCipher<'_> {
    fn cipher(&self) -> Result<Aes256Gcm, CloudCheckpointError> {
        let mut key = Zeroizing::new([0_u8; 32]);
        let secret = self.device.secret_string();
        Hkdf::<Sha256>::new(Some(DOMAIN), secret.as_str().as_bytes())
            .expand(self.target.as_str().as_bytes(), key.as_mut())?;
        Aes256Gcm::new_from_slice(key.as_ref()).map_err(Into::into)
    }

    fn payload<'a>(&'a self, msg: &'a [u8]) -> Payload<'a, 'a> {
        Payload {
            msg,
            aad: self.revision.as_str().as_bytes(),
        }
    }

    pub fn seal<T: Serialize>(&self, value: &T) -> Result<Bytes, CloudCheckpointError> {
        let mut plaintext = BoundedJson::default();
        serde_json::to_writer(&mut plaintext, value).map_err(|error| {
            if error.io_error_kind() == Some(io::ErrorKind::FileTooLarge) {
                CloudCheckpointError::WriteLimit(error)
            } else {
                // The serializer is caller supplied and may include plaintext in custom errors.
                CloudCheckpointError::Encode(error.into())
            }
        })?;
        let mut nonce = [0; NONCE];
        getrandom::fill(&mut nonce)?;
        let mut envelope = nonce.to_vec();
        let ciphertext = self
            .cipher()?
            .encrypt(&Array(nonce), self.payload(&plaintext.0))
            .map_err(CloudCheckpointError::Encrypt)?;
        envelope.extend_from_slice(&ciphertext);
        Ok(envelope.into())
    }

    pub fn open<T: DeserializeOwned>(&self, envelope: &Bytes) -> Result<T, CloudCheckpointError> {
        if envelope.len() > LIMIT + NONCE + TAG {
            return Err(CloudCheckpointError::Oversize);
        }
        let (nonce, ciphertext) = envelope
            .split_first_chunk::<NONCE>()
            .ok_or(CloudCheckpointError::MissingNonce)?;
        let plaintext = Zeroizing::new(
            self.cipher()?
                .decrypt(&Array(*nonce), self.payload(ciphertext))
                .map_err(CloudCheckpointError::Decrypt)?,
        );
        serde_json::from_slice(&plaintext)
            .map_err(|error| CloudCheckpointError::Decode(error.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn only_the_same_device_target_and_history_can_restore() -> anyhow::Result<()> {
        let device = AppKey::generate();
        let target = Sha256Hex::from_bytes(b"provider/log");
        let revision = Sha256Hex::from_bytes(b"approved");
        let cipher = CloudCheckpointCipher {
            device: &device,
            target: &target,
            revision: &revision,
        };
        let sealed = cipher.seal(&"change-token")?;
        assert_ne!(sealed, cipher.seal(&"change-token")?);
        assert_eq!(cipher.open::<String>(&sealed)?, "change-token");
        for other in [
            CloudCheckpointCipher {
                device: &AppKey::generate(),
                ..cipher
            },
            CloudCheckpointCipher {
                target: &revision,
                ..cipher
            },
            CloudCheckpointCipher {
                revision: &target,
                ..cipher
            },
        ] {
            assert!(other.open::<String>(&sealed).is_err());
        }
        let mut bytes = sealed.to_vec();
        *bytes
            .last_mut()
            .ok_or_else(|| anyhow::anyhow!("Empty sealed checkpoint"))? ^= 1;
        let Err(failure @ CloudCheckpointError::Decrypt(_)) = cipher.open::<String>(&bytes.into())
        else {
            anyhow::bail!("tampered ciphertext did not fail authentication");
        };
        let Some(source) = failure.source() else {
            anyhow::bail!("missing checkpoint authentication error");
        };
        assert!(source.is::<aes_gcm::Error>());
        assert!(matches!(
            cipher.open::<String>(&Bytes::new()),
            Err(CloudCheckpointError::MissingNonce)
        ));
        let Err(CloudCheckpointError::WriteLimit(cause)) = cipher.seal(&"a".repeat(LIMIT)) else {
            anyhow::bail!("the checkpoint writer did not report the size limit");
        };
        assert_eq!(cause.io_error_kind(), Some(io::ErrorKind::FileTooLarge));
        let Err(rejection @ CloudCheckpointError::Decode(_)) = cipher.open::<u32>(&sealed) else {
            anyhow::bail!("the wrong checkpoint schema was accepted");
        };
        assert!(!format!("{rejection:?}").contains("change-token"));
        Ok(())
    }
}
