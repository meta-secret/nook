//! The only plaintext transitions needed to read creator evidence and
//! carry a sealed keyring name to a new member.
#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use std::fmt;

use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::ZeroizeOnDrop;

use super::{AgeArmoredCiphertext, DecryptedPlaintext, DevicePublicKey};
use crate::{Keyring, MultiDeviceResult};

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PasskeyObservedPlatform {
    #[default]
    Unknown,
    Android,
    AppleMobile,
    MacOs,
    Windows,
    Linux,
    Other,
}

/// Discard parser diagnostics here. Unknown enum names can contain plaintext.
#[derive(Debug, thiserror::Error)]
#[error("unreadable creator platform")]
pub struct UnreadableCreatorPlatform;

impl TryFrom<DecryptedPlaintext> for PasskeyObservedPlatform {
    type Error = UnreadableCreatorPlatform;

    fn try_from(plaintext: DecryptedPlaintext) -> Result<Self, Self::Error> {
        let DecryptedPlaintext(json) = &plaintext;
        serde_json::from_str(json).map_err(|_| UnreadableCreatorPlatform)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("a keyring name must not be blank")]
pub struct BlankKeyringName;

/// A trimmed, private name. It can be sealed to another member or adopted
/// into the directory, without returning plaintext to the control log.
#[derive(Clone, PartialEq, Eq, ZeroizeOnDrop)]
pub struct SealableKeyringName(String);

impl fmt::Debug for SealableKeyringName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SealableKeyringName([REDACTED])")
    }
}

impl TryFrom<&str> for SealableKeyringName {
    type Error = BlankKeyringName;

    fn try_from(input: &str) -> Result<Self, Self::Error> {
        match input.trim() {
            "" => Err(BlankKeyringName),
            name => Ok(Self(name.to_owned())),
        }
    }
}

impl TryFrom<DecryptedPlaintext> for SealableKeyringName {
    type Error = BlankKeyringName;

    fn try_from(plaintext: DecryptedPlaintext) -> Result<Self, Self::Error> {
        let DecryptedPlaintext(name) = &plaintext;
        Self::try_from(name.as_str())
    }
}

impl SealableKeyringName {
    pub fn seal_for(&self, member: &DevicePublicKey) -> MultiDeviceResult<AgeArmoredCiphertext> {
        let Self(name) = self;
        member.seal_bytes(name.as_bytes())
    }

    pub(crate) fn adopt_into(&self, record: &mut Keyring) {
        let Self(name) = self;
        record.label.clone_from(name);
    }
}
