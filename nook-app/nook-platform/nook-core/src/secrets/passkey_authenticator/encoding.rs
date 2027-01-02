#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Encoded ceremony data and ES256 credential material.
use super::{
    DecodePrivateKey, Digest, ES256_ALGORITHM, MAX_CHALLENGE_BYTES, MIN_CHALLENGE_BYTES,
    PasskeyAuthenticatorError, PasskeyAuthenticatorResult, PasskeyKeyError, PasskeyPrivateKeyPkcs8,
    PasskeyPublicKeyCose, PasskeySerializationError, Sec1Point, SecretKey, Serialize, Sha256,
    ToSec1Point, URL_SAFE_NO_PAD, Value, Zeroizing, de, ser,
};
use super::{
    PasskeyAssertionResult, PasskeyRegistrationResult, PasskeyRequestField, PasskeySecret,
    Signature,
};
use base64::Engine;
use coset::{CborSerializable, CoseKeyBuilder, iana};
use nook_event_log::Base64EncodingError;
/// Each incoming field owns its own limits and rejection category.
pub(super) enum PasskeyInput<'a> {
    Challenge(&'a str),
    UserHandle(&'a str),
    AllowedCredentialId(&'a str),
}

impl PasskeyInput<'_> {
    pub(super) fn validate(self) -> PasskeyAuthenticatorResult<()> {
        let (name, value, lengths) = match self {
            Self::Challenge(value) => (
                PasskeyRequestField::Challenge,
                value,
                MIN_CHALLENGE_BYTES..=MAX_CHALLENGE_BYTES,
            ),
            Self::UserHandle(value) => (PasskeyRequestField::UserHandle, value, 1..=64),
            Self::AllowedCredentialId(value) => (
                PasskeyRequestField::AllowedCredentialId,
                value,
                16..=super::MAX_CREDENTIAL_ID_BYTES,
            ),
        };
        let mut bytes = Zeroizing::new(Vec::new());
        Engine::decode_vec(&URL_SAFE_NO_PAD, value, &mut bytes).map_err(|source| {
            PasskeyAuthenticatorError::RequestEncoding {
                field: name,
                source: source.into(),
            }
        })?;
        match bytes.len() {
            len if lengths.contains(&len)
                && Zeroizing::new(Engine::encode(&URL_SAFE_NO_PAD, bytes.as_slice())).as_str()
                    == value =>
            {
                Ok(())
            }
            _ => Err(PasskeyAuthenticatorError::InvalidRequest(name)),
        }
    }
}

#[derive(Serialize)]
enum CeremonyType {
    #[serde(rename = "webauthn.create")]
    Create,
    #[serde(rename = "webauthn.get")]
    Get,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClientData<'a> {
    #[serde(rename = "type")]
    ceremony_type: CeremonyType,
    challenge: &'a str,
    origin: &'a str,
    cross_origin: bool,
}

/// Only the ceremony encoders can construct or read the original client data.
pub(super) struct CreationReport(Zeroizing<Vec<u8>>);
pub(super) struct AssertionReport(Zeroizing<Vec<u8>>);

pub(super) struct AttestedCredential {
    pub(super) credential: PasskeySecret,
    pub(super) attestation: AttestationObject,
}

impl CreationReport {
    pub(super) fn publish(
        self,
        created: AttestedCredential,
    ) -> PasskeyAuthenticatorResult<PasskeyRegistrationResult> {
        let Self(json) = self;
        Ok(PasskeyRegistrationResult {
            credential: created.credential,
            client_data_json: Engine::encode(&URL_SAFE_NO_PAD, json.as_slice()),
            attestation_object: Engine::encode(&URL_SAFE_NO_PAD, created.attestation.encode()?),
            transports: vec![crate::PasskeyTransport::Internal],
        })
    }
}

pub(super) struct SignedAssertion {
    pub(super) updated_credential: PasskeySecret,
    pub(super) authenticator_data: Vec<u8>,
    pub(super) signature: Signature,
}

impl AssertionReport {
    pub(super) fn append_digest(&self, signed_bytes: &mut Zeroizing<Vec<u8>>) {
        let Self(json) = self;
        signed_bytes.extend_from_slice(&Sha256::digest(json.as_slice()));
    }

    pub(super) fn publish(self, signed: SignedAssertion) -> PasskeyAssertionResult {
        let Self(json) = self;
        PasskeyAssertionResult {
            credential_id: signed.updated_credential.credential_id.clone(),
            client_data_json: Engine::encode(&URL_SAFE_NO_PAD, json.as_slice()),
            authenticator_data: Engine::encode(&URL_SAFE_NO_PAD, signed.authenticator_data),
            signature: Engine::encode(&URL_SAFE_NO_PAD, signed.signature.to_der().as_bytes()),
            user_handle: signed.updated_credential.user_handle.clone(),
            updated_credential: signed.updated_credential,
        }
    }
}

impl TryFrom<&super::PasskeyRegistrationRequest> for CreationReport {
    type Error = PasskeyAuthenticatorError;

    fn try_from(request: &super::PasskeyRegistrationRequest) -> Result<Self, Self::Error> {
        super::PasskeyOrigin {
            rp_id: &request.relying_party.id,
            origin: &request.origin,
        }
        .validate()?;
        let Some(_) = request
            .algorithms
            .iter()
            .find(|algorithm| **algorithm == ES256_ALGORITHM)
        else {
            return Err(PasskeyAuthenticatorError::UnsupportedAlgorithm);
        };
        PasskeyInput::UserHandle(&request.user.id).validate()?;
        PasskeyInput::Challenge(&request.challenge).validate()?;
        let client_data = ClientData {
            ceremony_type: CeremonyType::Create,
            challenge: &request.challenge,
            origin: &request.origin,
            cross_origin: false,
        };
        serde_json::to_vec(&client_data)
            .map(Zeroizing::new)
            .map(Self)
            .map_err(PasskeySerializationError::ClientData)
            .map_err(PasskeyAuthenticatorError::from)
    }
}

impl TryFrom<&super::PasskeyAssertionRequest> for AssertionReport {
    type Error = PasskeyAuthenticatorError;

    fn try_from(request: &super::PasskeyAssertionRequest) -> Result<Self, Self::Error> {
        super::PasskeyOrigin {
            rp_id: &request.rp_id,
            origin: &request.origin,
        }
        .validate()?;
        PasskeyInput::Challenge(&request.challenge).validate()?;
        let client_data = ClientData {
            ceremony_type: CeremonyType::Get,
            challenge: &request.challenge,
            origin: &request.origin,
            cross_origin: false,
        };
        serde_json::to_vec(&client_data)
            .map(Zeroizing::new)
            .map(Self)
            .map_err(PasskeySerializationError::ClientData)
            .map_err(PasskeyAuthenticatorError::from)
    }
}

pub(in crate::secrets) struct CoseEncodedPoint<'a>(pub(in crate::secrets) &'a Sec1Point);
impl CoseEncodedPoint<'_> {
    pub(in crate::secrets) fn encode(self) -> PasskeyAuthenticatorResult<Vec<u8>> {
        let encoded_point = self.0;
        let x = encoded_point.x().ok_or(PasskeyKeyError::PublicStructure)?;
        let y = encoded_point.y().ok_or(PasskeyKeyError::PublicStructure)?;
        CoseKeyBuilder::new_ec2_pub_key(iana::EllipticCurve::P_256, x.to_vec(), y.to_vec())
            .algorithm(iana::Algorithm::ES256)
            .build()
            .to_vec()
            .map_err(PasskeySerializationError::PublicKey)
            .map_err(PasskeyAuthenticatorError::from)
    }
}
pub(super) struct CoseKeyBytes<'a>(pub(super) &'a [u8]);
impl CoseKeyBytes<'_> {
    pub(super) fn coordinates(self) -> Result<(Vec<u8>, Vec<u8>), PasskeyKeyError> {
        let bytes = self.0;
        let value: Value = de::from_reader(bytes)?;
        let Value::Map(entries) = value else {
            return Err(PasskeyKeyError::PublicStructure);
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
            return Err(PasskeyKeyError::PublicStructure);
        }
        Ok((x, y))
    }
}
// Reverse typed lookup preserves the decoder's last valid occurrence rule.
struct CoseKeyEntries(Vec<(Value, Value)>);
impl CoseKeyEntries {
    fn integer(&self, label: i128) -> Result<i128, PasskeyKeyError> {
        self.0
            .iter()
            .rev()
            .find_map(|(key, value)| match (key, value) {
                (Value::Integer(key), Value::Integer(value)) if i128::from(*key) == label => {
                    Some(i128::from(*value))
                }
                _ => None,
            })
            .ok_or(PasskeyKeyError::PublicStructure)
    }
    fn coordinate(&self, label: i128) -> Result<Vec<u8>, PasskeyKeyError> {
        self.0
            .iter()
            .rev()
            .find_map(|(key, value)| match (key, value) {
                (Value::Integer(key), Value::Bytes(value)) if i128::from(*key) == label => {
                    Some(value.clone())
                }
                _ => None,
            })
            .ok_or(PasskeyKeyError::PublicStructure)
    }
}
#[derive(Clone, Copy)]
pub(crate) enum Es256KeyValidation<'a> {
    PrivateKey,
    CredentialPair(&'a PasskeyPublicKeyCose),
}
impl PasskeyPrivateKeyPkcs8 {
    pub(super) fn decode_es256(&self) -> Result<SecretKey, PasskeyKeyError> {
        let mut private_bytes = Zeroizing::new(Vec::new());
        Engine::decode_vec(&URL_SAFE_NO_PAD, self.encoded(), &mut private_bytes)
            .map_err(Base64EncodingError::from)
            .map_err(PasskeyKeyError::PrivateEncoding)?;
        SecretKey::from_pkcs8_der(&private_bytes).map_err(PasskeyKeyError::from)
    }

    pub(crate) fn validate_es256(
        &self,
        validation: Es256KeyValidation<'_>,
    ) -> Result<(), PasskeyKeyError> {
        let secret = self.decode_es256()?;
        if let Es256KeyValidation::CredentialPair(public_key) = validation {
            let public_bytes = Engine::decode(&URL_SAFE_NO_PAD, public_key.encoded())
                .map_err(Base64EncodingError::from)
                .map_err(PasskeyKeyError::PublicEncoding)?;
            let (x, y) = CoseKeyBytes(&public_bytes).coordinates()?;
            let encoded = secret.public_key().to_sec1_point(false);
            if encoded
                .x()
                .is_none_or(|value| value.as_slice() != x.as_slice())
                || encoded
                    .y()
                    .is_none_or(|value| value.as_slice() != y.as_slice())
            {
                return Err(PasskeyKeyError::Mismatch);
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
    fn flags(self, verification: super::PasskeyUserVerification) -> u8 {
        use super::PasskeyUserVerification;
        let presence_and_backup = 0x01 | 0x08 | 0x10;
        let uv = match verification {
            PasskeyUserVerification::Required | PasskeyUserVerification::Preferred => 0x04,
            PasskeyUserVerification::Discouraged => 0,
        };
        let attested = match self {
            Self::Registration => 0x40,
            Self::Assertion => 0,
        };
        presence_and_backup | uv | attested
    }
}
pub(super) struct RegistrationAuthenticatorData<'a> {
    pub(super) rp_id: &'a str,
    pub(super) credential_id: &'a [u8],
    pub(super) cose_key: &'a [u8],
    pub(super) verification: super::PasskeyUserVerification,
}
impl RegistrationAuthenticatorData<'_> {
    pub(super) fn encode(self) -> PasskeyAuthenticatorResult<Vec<u8>> {
        let Self {
            rp_id,
            credential_id,
            cose_key,
            verification,
        } = self;
        let mut data = Vec::with_capacity(55 + credential_id.len() + cose_key.len());
        data.extend_from_slice(&Sha256::digest(rp_id.as_bytes()));
        data.push(AuthenticatorDataKind::Registration.flags(verification));
        data.extend_from_slice(&0_u32.to_be_bytes());
        data.extend_from_slice(&NOOK_PASSKEY_AAGUID);
        let credential_id_len = u16::try_from(credential_id.len())?;
        data.extend_from_slice(&credential_id_len.to_be_bytes());
        data.extend_from_slice(credential_id);
        data.extend_from_slice(cose_key);
        Ok(data)
    }
}
pub(super) struct AssertionAuthenticatorData<'a> {
    pub(super) rp_id: &'a str,
    pub(super) count: super::PasskeySignatureCount,
    pub(super) verification: super::PasskeyUserVerification,
}
impl AssertionAuthenticatorData<'_> {
    pub(super) fn encode(self) -> Vec<u8> {
        let Self {
            rp_id,
            count,
            verification,
        } = self;
        let mut data = Vec::with_capacity(37);
        data.extend_from_slice(&Sha256::digest(rp_id.as_bytes()));
        data.push(AuthenticatorDataKind::Assertion.flags(verification));
        count.append_to_authenticator_data(&mut data);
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
        ser::into_writer(&value, &mut bytes).map_err(PasskeySerializationError::Attestation)?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        CheckedPasskeyRegistration, PasskeyCredentialKey, PasskeyRegistrationRequest,
    };
    use super::*;
    use base64::DecodeError;
    use std::error::Error;

    #[test]
    fn canonical_challenge_boundaries_and_noncanonical_encoding_fail_closed() {
        for length in [MIN_CHALLENGE_BYTES, MAX_CHALLENGE_BYTES] {
            let expected = vec![0x3c; length];
            let encoded = Engine::encode(&URL_SAFE_NO_PAD, &expected);
            assert!(PasskeyInput::Challenge(&encoded).validate().is_ok());
        }
        let too_short = Engine::encode(&URL_SAFE_NO_PAD, [0x3c; MIN_CHALLENGE_BYTES - 1]);
        let too_long = Engine::encode(&URL_SAFE_NO_PAD, vec![0x3c; MAX_CHALLENGE_BYTES + 1]);
        let padded = format!(
            "{}=",
            Engine::encode(&URL_SAFE_NO_PAD, [0x3c; MIN_CHALLENGE_BYTES])
        );
        for value in [&too_short, &too_long] {
            assert!(matches!(
                PasskeyInput::Challenge(value).validate(),
                Err(PasskeyAuthenticatorError::InvalidRequest(
                    PasskeyRequestField::Challenge
                ))
            ));
        }
        let Err(
            error @ PasskeyAuthenticatorError::RequestEncoding {
                field: PasskeyRequestField::Challenge,
                ..
            },
        ) = PasskeyInput::Challenge(&padded).validate()
        else {
            panic!("expected noncanonical padding");
        };
        let cause = error.source().and_then(Error::source);
        assert_eq!(
            cause.and_then(|error| error.downcast_ref::<DecodeError>()),
            Some(&DecodeError::InvalidPadding)
        );
        assert!(matches!(
            PasskeyInput::Challenge("not+base64/url").validate(),
            Err(PasskeyAuthenticatorError::RequestEncoding {
                field: PasskeyRequestField::Challenge,
                source: Base64EncodingError::InvalidCharacter,
            })
        ));
    }

    #[test]
    fn authenticator_data_preserves_flags_counter_and_attested_layout() -> anyhow::Result<()> {
        use super::super::PasskeyUserVerification;
        for (verification, assertion_flags, registration_flags) in [
            (PasskeyUserVerification::Discouraged, 0x19, 0x59),
            (PasskeyUserVerification::Required, 0x1d, 0x5d),
        ] {
            let data = AssertionAuthenticatorData {
                rp_id: "example.com",
                count: 0x0102_0304.into(),
                verification,
            }
            .encode();
            assert_eq!(data.len(), 37);
            assert_eq!(
                data.get(..32),
                Some(Sha256::digest(b"example.com").as_slice())
            );
            assert_eq!(data.get(32).copied(), Some(assertion_flags));
            assert_eq!(data.get(33..), Some([1, 2, 3, 4].as_slice()));
            let data = RegistrationAuthenticatorData {
                rp_id: "example.com",
                credential_id: &[7, 8],
                cose_key: &[9, 10],
                verification,
            }
            .encode()?;
            assert_eq!(data.len(), 59);
            assert_eq!(data.get(32).copied(), Some(registration_flags));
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
        assert!(matches!(
            private_key_pkcs8.validate_es256(Es256KeyValidation::CredentialPair(public_key_cose)),
            Err(PasskeyKeyError::Mismatch)
        ));
        Ok(())
    }
}
