#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Encoded ceremony data and ES256 credential material.
use super::PasskeyRequestField;
use super::{
    DecodePrivateKey, Digest, ES256_ALGORITHM, MAX_CHALLENGE_BYTES, MIN_CHALLENGE_BYTES,
    PasskeyAuthenticatorError, PasskeyAuthenticatorResult, PasskeyPrivateKeyPkcs8,
    PasskeyPublicKeyCose, Sec1Point, SecretKey, Serialize, Sha256, ToSec1Point, URL_SAFE_NO_PAD,
    Value, Zeroizing, de, ser,
};
use base64::Engine;
use coset::{CborSerializable, CoseKeyBuilder, iana};
pub(super) struct CanonicalPasskeyField<'a> {
    pub(super) name: PasskeyRequestField,
    pub(super) value: &'a str,
    pub(super) min: usize,
    pub(super) max: usize,
}
impl CanonicalPasskeyField<'_> {
    pub(super) fn decode(self) -> PasskeyAuthenticatorResult<Vec<u8>> {
        let Self {
            name,
            value,
            min,
            max,
        } = self;
        let bytes = Engine::decode(&URL_SAFE_NO_PAD, value)
            .map_err(|_| PasskeyAuthenticatorError::InvalidRequest(name))?;
        if bytes.len() < min
            || bytes.len() > max
            || Engine::encode(&URL_SAFE_NO_PAD, &bytes) != value
        {
            return Err(PasskeyAuthenticatorError::InvalidRequest(name));
        }
        Ok(bytes)
    }
}
#[derive(Serialize)]
pub(super) enum CeremonyType {
    #[serde(rename = "webauthn.create")]
    Create,
    #[serde(rename = "webauthn.get")]
    Get,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ClientData<'a> {
    #[serde(rename = "type")]
    pub(super) ceremony_type: CeremonyType,
    pub(super) challenge: &'a str,
    pub(super) origin: &'a str,
    pub(super) cross_origin: bool,
}

impl ClientData<'_> {
    pub(super) fn encode(self) -> PasskeyAuthenticatorResult<Vec<u8>> {
        let challenge = self.challenge;
        CanonicalPasskeyField {
            name: PasskeyRequestField::Challenge,
            value: challenge,
            min: MIN_CHALLENGE_BYTES,
            max: MAX_CHALLENGE_BYTES,
        }
        .decode()?;
        serde_json::to_vec(&self).map_err(|_| PasskeyAuthenticatorError::Serialization)
    }
}
pub(in crate::secrets) struct CoseEncodedPoint<'a>(pub(in crate::secrets) &'a Sec1Point);
impl CoseEncodedPoint<'_> {
    pub(in crate::secrets) fn encode(self) -> PasskeyAuthenticatorResult<Vec<u8>> {
        let encoded_point = self.0;
        let x = encoded_point
            .x()
            .ok_or(PasskeyAuthenticatorError::InvalidKeyMaterial)?;
        let y = encoded_point
            .y()
            .ok_or(PasskeyAuthenticatorError::InvalidKeyMaterial)?;
        CoseKeyBuilder::new_ec2_pub_key(iana::EllipticCurve::P_256, x.to_vec(), y.to_vec())
            .algorithm(iana::Algorithm::ES256)
            .build()
            .to_vec()
            .map_err(|_| PasskeyAuthenticatorError::Serialization)
    }
}
pub(super) struct CoseKeyBytes<'a>(pub(super) &'a [u8]);
impl CoseKeyBytes<'_> {
    pub(super) fn coordinates(self) -> PasskeyAuthenticatorResult<(Vec<u8>, Vec<u8>)> {
        let bytes = self.0;
        let value: Value =
            de::from_reader(bytes).map_err(|_| PasskeyAuthenticatorError::InvalidKeyMaterial)?;
        let Value::Map(entries) = value else {
            return Err(PasskeyAuthenticatorError::InvalidKeyMaterial);
        };
        let entries = CoseKeyEntries(entries);
        let x = entries.coordinate(-2)?;
        let y = entries.coordinate(-3)?;
        if entries.integer(1)? != 2
            || entries.integer(3)? != i128::from(ES256_ALGORITHM)
            || entries.integer(-1)? != 1
            || x.len() != 32
            || y.len() != 32
        {
            return Err(PasskeyAuthenticatorError::InvalidKeyMaterial);
        }
        Ok((x, y))
    }
}
// Reverse typed lookup preserves the decoder's last valid occurrence rule.
struct CoseKeyEntries(Vec<(Value, Value)>);
impl CoseKeyEntries {
    fn integer(&self, label: i128) -> PasskeyAuthenticatorResult<i128> {
        self.0
            .iter()
            .rev()
            .find_map(|(key, value)| match (key, value) {
                (Value::Integer(key), Value::Integer(value)) if i128::from(*key) == label => {
                    Some(i128::from(*value))
                }
                _ => None,
            })
            .ok_or(PasskeyAuthenticatorError::InvalidKeyMaterial)
    }
    fn coordinate(&self, label: i128) -> PasskeyAuthenticatorResult<Vec<u8>> {
        self.0
            .iter()
            .rev()
            .find_map(|(key, value)| match (key, value) {
                (Value::Integer(key), Value::Bytes(value)) if i128::from(*key) == label => {
                    Some(value.clone())
                }
                _ => None,
            })
            .ok_or(PasskeyAuthenticatorError::InvalidKeyMaterial)
    }
}
#[derive(Clone, Copy)]
pub(crate) enum Es256KeyValidation<'a> {
    PrivateKey,
    CredentialPair(&'a PasskeyPublicKeyCose),
}
impl PasskeyPrivateKeyPkcs8 {
    pub(super) fn decode_es256(&self) -> PasskeyAuthenticatorResult<SecretKey> {
        let mut private_bytes = Zeroizing::new(Vec::new());
        Engine::decode_vec(&URL_SAFE_NO_PAD, self.encoded(), &mut private_bytes)
            .map_err(|_| PasskeyAuthenticatorError::InvalidKeyMaterial)?;
        SecretKey::from_pkcs8_der(&private_bytes)
            .map_err(|_| PasskeyAuthenticatorError::InvalidKeyMaterial)
    }

    pub(crate) fn validate_es256(
        &self,
        validation: Es256KeyValidation<'_>,
    ) -> PasskeyAuthenticatorResult<()> {
        let secret = self.decode_es256()?;
        if let Es256KeyValidation::CredentialPair(public_key) = validation {
            let public_bytes = Engine::decode(&URL_SAFE_NO_PAD, public_key.encoded())
                .map_err(|_| PasskeyAuthenticatorError::InvalidKeyMaterial)?;
            let (x, y) = CoseKeyBytes(&public_bytes).coordinates()?;
            let encoded = secret.public_key().to_sec1_point(false);
            if encoded
                .x()
                .is_none_or(|value| value.as_slice() != x.as_slice())
                || encoded
                    .y()
                    .is_none_or(|value| value.as_slice() != y.as_slice())
            {
                return Err(PasskeyAuthenticatorError::InvalidKeyMaterial);
            }
        }
        Ok(())
    }
}
/// Nook's authenticator GUID (AAGUID), `7cd62a4c-b484-4f37-a4e2-3ac3b0c33c9e`.
/// Every passkey Nook creates reports it, so a site can name the provider
/// instead of guessing one from the browser. Assertions carry no AAGUID.
pub(super) const NOOK_PASSKEY_AAGUID: [u8; 16] = [
    0x7c, 0xd6, 0x2a, 0x4c, 0xb4, 0x84, 0x4f, 0x37, 0xa4, 0xe2, 0x3a, 0xc3, 0xb0, 0xc3, 0x3c, 0x9e,
];

pub(super) enum AuthenticatorDataKind {
    Registration,
    Assertion,
}
impl AuthenticatorDataKind {
    fn flags(self, user_verified: bool) -> u8 {
        let attested = matches!(self, Self::Registration);
        0x01 | if user_verified { 0x04 } else { 0 } | 0x08 | 0x10 | if attested { 0x40 } else { 0 }
    }
}
pub(super) struct RegistrationAuthenticatorData<'a> {
    pub(super) rp_id: &'a str,
    pub(super) credential_id: &'a [u8],
    pub(super) cose_key: &'a [u8],
    pub(super) user_verified: bool,
}
impl RegistrationAuthenticatorData<'_> {
    pub(super) fn encode(self) -> PasskeyAuthenticatorResult<Vec<u8>> {
        let Self {
            rp_id,
            credential_id,
            cose_key,
            user_verified,
        } = self;
        let mut data = Vec::with_capacity(55 + credential_id.len() + cose_key.len());
        data.extend_from_slice(&Sha256::digest(rp_id.as_bytes()));
        data.push(AuthenticatorDataKind::Registration.flags(user_verified));
        data.extend_from_slice(&0_u32.to_be_bytes());
        data.extend_from_slice(&NOOK_PASSKEY_AAGUID);
        let credential_id_len = u16::try_from(credential_id.len()).map_err(|_| {
            PasskeyAuthenticatorError::InvalidRequest(PasskeyRequestField::CredentialId)
        })?;
        data.extend_from_slice(&credential_id_len.to_be_bytes());
        data.extend_from_slice(credential_id);
        data.extend_from_slice(cose_key);
        Ok(data)
    }
}
pub(super) struct AssertionAuthenticatorData<'a> {
    pub(super) rp_id: &'a str,
    pub(super) count: u32,
    pub(super) user_verified: bool,
}
impl AssertionAuthenticatorData<'_> {
    pub(super) fn encode(self) -> Vec<u8> {
        let Self {
            rp_id,
            count,
            user_verified,
        } = self;
        let mut data = Vec::with_capacity(37);
        data.extend_from_slice(&Sha256::digest(rp_id.as_bytes()));
        data.push(AuthenticatorDataKind::Assertion.flags(user_verified));
        data.extend_from_slice(&count.to_be_bytes());
        data
    }
}
pub(super) struct AttestationObject(pub(super) Vec<u8>);
impl AttestationObject {
    pub(super) fn encode(self) -> PasskeyAuthenticatorResult<Vec<u8>> {
        let authenticator_data = self.0;
        let value = Value::Map(vec![
            (
                Value::Text("fmt".to_owned()),
                Value::Text("none".to_owned()),
            ),
            (Value::Text("attStmt".to_owned()), Value::Map(Vec::new())),
            (
                Value::Text("authData".to_owned()),
                Value::Bytes(authenticator_data),
            ),
        ]);
        let mut bytes = Vec::new();
        ser::into_writer(&value, &mut bytes)
            .map_err(|_| PasskeyAuthenticatorError::Serialization)?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        CheckedPasskeyRegistration, PasskeyCredentialKey, PasskeyRegistrationRequest,
    };
    use super::*;

    #[test]
    fn canonical_challenge_boundaries_and_noncanonical_encoding_fail_closed() {
        for length in [MIN_CHALLENGE_BYTES, MAX_CHALLENGE_BYTES] {
            let expected = vec![0x3c; length];
            let encoded = Engine::encode(&URL_SAFE_NO_PAD, &expected);
            assert_eq!(
                CanonicalPasskeyField {
                    name: PasskeyRequestField::Challenge,
                    value: &encoded,
                    min: MIN_CHALLENGE_BYTES,
                    max: MAX_CHALLENGE_BYTES
                }
                .decode(),
                Ok(expected)
            );
        }
        let too_short = Engine::encode(&URL_SAFE_NO_PAD, [0x3c; MIN_CHALLENGE_BYTES - 1]);
        let too_long = Engine::encode(&URL_SAFE_NO_PAD, vec![0x3c; MAX_CHALLENGE_BYTES + 1]);
        let padded = format!(
            "{}=",
            Engine::encode(&URL_SAFE_NO_PAD, [0x3c; MIN_CHALLENGE_BYTES])
        );
        let malformed: [&str; 4] = [&too_short, &too_long, &padded, "not+base64/url"];
        for value in malformed {
            assert_eq!(
                CanonicalPasskeyField {
                    name: PasskeyRequestField::Challenge,
                    value,
                    min: MIN_CHALLENGE_BYTES,
                    max: MAX_CHALLENGE_BYTES
                }
                .decode(),
                Err(PasskeyAuthenticatorError::InvalidRequest(
                    PasskeyRequestField::Challenge
                ))
            );
        }
    }

    #[test]
    fn authenticator_data_preserves_flags_counter_and_attested_layout() -> anyhow::Result<()> {
        for user_verified in [false, true] {
            let data = AssertionAuthenticatorData {
                rp_id: "example.com",
                count: 0x0102_0304,
                user_verified,
            }
            .encode();
            assert_eq!(data.len(), 37);
            assert_eq!(
                data.get(..32),
                Some(Sha256::digest(b"example.com").as_slice())
            );
            assert_eq!(
                data.get(32).copied(),
                Some(if user_verified { 0x1d } else { 0x19 })
            );
            assert_eq!(data.get(33..), Some([1, 2, 3, 4].as_slice()));
            let data = RegistrationAuthenticatorData {
                rp_id: "example.com",
                credential_id: &[7, 8],
                cose_key: &[9, 10],
                user_verified,
            }
            .encode()?;
            assert_eq!(data.len(), 59);
            assert_eq!(
                data.get(32).copied(),
                Some(if user_verified { 0x5d } else { 0x59 })
            );
            assert_eq!(data.get(33..37), Some([0; 4].as_slice()));
            assert_eq!(data.get(37..53), Some(NOOK_PASSKEY_AAGUID.as_slice()));
            assert_eq!(data.get(53..), Some([0, 2, 7, 8, 9, 10].as_slice()));
        }
        Ok(())
    }

    #[test]
    fn credential_key_validation_rejects_mismatched_public_key() -> anyhow::Result<()> {
        let first = PasskeyRegistrationRequest::fixture()
            .prepare(&[])
            .and_then(CheckedPasskeyRegistration::generate)?
            .credential;
        let second = PasskeyRegistrationRequest::fixture()
            .prepare(&[])
            .and_then(CheckedPasskeyRegistration::generate)?
            .credential;
        let PasskeyCredentialKey::Es256 {
            private_key_pkcs8, ..
        } = &first.key;
        let PasskeyCredentialKey::Es256 {
            public_key_cose, ..
        } = &second.key;
        assert_eq!(
            private_key_pkcs8.validate_es256(Es256KeyValidation::CredentialPair(public_key_cose)),
            Err(PasskeyAuthenticatorError::InvalidKeyMaterial)
        );
        Ok(())
    }
}
