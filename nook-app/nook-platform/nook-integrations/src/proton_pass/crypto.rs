//! Proton Pass PAT envelopes use a separate authenticated domain for each layer.
use super::ProtonImportError as Error;
use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use zeroize::Zeroizing;

pub(super) struct Key(Zeroizing<Vec<u8>>);

impl Key {
    pub(super) fn parse(pat: &str) -> Result<(Zeroizing<String>, Self), Error> {
        let (token, encoded) = pat.split_once("::").ok_or(Error::InvalidToken)?;
        if token.len() != 68
            || !token.starts_with("pst_")
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            || encoded.len() != 43
        {
            return Err(Error::InvalidToken);
        }
        let mut key = Zeroizing::new(vec![0; 32]);
        if URL_SAFE_NO_PAD.decode_slice(encoded, key.as_mut_slice()) != Ok(32) {
            return Err(Error::InvalidToken);
        }
        Ok((Zeroizing::new(token.to_owned()), Self(key)))
    }
    pub(super) fn unwrap_key(&self, encoded: &str, domain: &[u8]) -> Result<Self, Error> {
        if encoded.len() != 80 {
            return Err(Error::DecryptionFailed);
        }
        let raw = self.open(encoded, domain)?;
        if raw.len() != 32 {
            return Err(Error::DecryptionFailed);
        }
        Ok(Self(raw))
    }
    pub(super) fn open(&self, encoded: &str, domain: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        if encoded.len() > 1_398_144 {
            return Err(Error::LimitExceeded);
        }
        let data = STANDARD
            .decode(encoded)
            .map_err(|_| Error::InvalidResponse)?;
        if data.len() < 28 {
            return Err(Error::InvalidResponse);
        }
        let (iv, encrypted) = data.split_at(12);
        let nonce: [u8; 12] = iv.try_into().map_err(|_| Error::InvalidResponse)?;
        let cipher = Aes256Gcm::new_from_slice(&self.0).map_err(|_| Error::DecryptionFailed)?;
        let plaintext = cipher
            .decrypt(
                &nonce.into(),
                Payload {
                    msg: encrypted,
                    aad: domain,
                },
            )
            .map_err(|_| Error::DecryptionFailed)?;
        let plaintext = Zeroizing::new(plaintext);
        if plaintext.len() > 1024 * 1024 {
            return Err(Error::LimitExceeded);
        }
        Ok(plaintext)
    }
}
