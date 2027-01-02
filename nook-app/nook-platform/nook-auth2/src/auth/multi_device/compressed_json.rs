//! Values sealed as deflated JSON, for payloads with a tight size budget
//! such as a QR-carried onboarding package. Opening bounds the inflated size
//! before any JSON is parsed.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::AppKey;
use crate::errors::{MultiDeviceError, MultiDeviceResult};
use crate::{AgeArmoredCiphertext, CompressedPayloadError, DevicePublicKey, JsonInputError};
use flate2::{Compression, Decompress, FlushDecompress, Status, write::DeflateEncoder};
use serde::{Serialize, de::DeserializeOwned};
use std::io::Write;
use zeroize::Zeroizing;

const MAX_INFLATED_JSON_BYTES: usize = 64 * 1024;

pub(in super::super) struct DeflatedJson;

impl DeflatedJson {
    pub(in super::super) fn compress(
        json: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, CompressedPayloadError> {
        let mut compressed = Zeroizing::new(Vec::new());
        let mut encoder = DeflateEncoder::new(&mut *compressed, Compression::best());
        encoder
            .write_all(json)
            .map_err(CompressedPayloadError::Write)?;
        encoder.finish().map_err(CompressedPayloadError::Finish)?;
        Ok(compressed)
    }

    pub(in super::super) fn inflate<const LIMIT: usize>(
        bytes: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, CompressedPayloadError> {
        // A single bounded output buffer rejects incomplete or concatenated streams.
        let mut json = Zeroizing::new(Vec::with_capacity(LIMIT + 1));
        let mut decoder = Decompress::new(false);
        let status = decoder
            .decompress_vec(bytes, &mut json, FlushDecompress::Finish)
            .map_err(CompressedPayloadError::Inflate)?;
        if status != Status::StreamEnd
            || decoder.total_in() != bytes.len() as u64
            || json.len() > LIMIT
        {
            return Err(CompressedPayloadError::Framing);
        }
        Ok(json)
    }
}

impl DevicePublicKey {
    /// Seal a value as deflated JSON to this public key.
    pub fn seal_compressed_json<T: Serialize>(
        &self,
        value: &T,
    ) -> MultiDeviceResult<AgeArmoredCiphertext> {
        let json = Zeroizing::new(
            serde_json::to_vec(value)
                .map_err(JsonInputError::from)
                .map_err(CompressedPayloadError::Json)?,
        );
        let deflated = DeflatedJson::compress(&json)?;
        self.seal_bytes(&deflated)
    }
}

impl AppKey {
    /// Open a value sealed with [`DevicePublicKey::seal_compressed_json`].
    pub fn open_compressed_json<T: DeserializeOwned>(
        &self,
        ciphertext: &AgeArmoredCiphertext,
    ) -> MultiDeviceResult<T> {
        let deflated = self.open_sealed_bytes(ciphertext)?;
        let json = DeflatedJson::inflate::<MAX_INFLATED_JSON_BYTES>(&deflated)?;
        serde_json::from_slice(&json)
            .map_err(JsonInputError::from)
            .map_err(CompressedPayloadError::Json)
            .map_err(MultiDeviceError::InvalidCompressedPayload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Serialize, serde::Deserialize)]
    struct Row {
        label: String,
    }

    #[test]
    fn compressed_json_round_trips_and_rejects_plain_or_oversized_payloads() -> anyhow::Result<()> {
        let key = AppKey::generate();
        let row = Row {
            label: "GitHub".to_owned(),
        };
        let sealed = key.public_key().seal_compressed_json(&row)?;
        assert_eq!(key.open_compressed_json::<Row>(&sealed)?, row);

        let plain = key.public_key().seal_bytes(&serde_json::to_vec(&row)?)?;
        assert!(matches!(
            key.open_compressed_json::<Row>(&plain),
            Err(MultiDeviceError::InvalidCompressedPayload(_))
        ));

        let oversized = Row {
            label: " ".repeat(MAX_INFLATED_JSON_BYTES),
        };
        let sealed = key.public_key().seal_compressed_json(&oversized)?;
        assert!(matches!(
            key.open_compressed_json::<Row>(&sealed),
            Err(MultiDeviceError::InvalidCompressedPayload(_))
        ));
        Ok(())
    }
}
