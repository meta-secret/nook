#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Nonempty decoded batches consume completeness checks before item conversion.
use super::parameters::{OtpParameterError, OtpParameters};
use super::{GoogleAuthenticatorImportError, GoogleAuthenticatorImportPlan};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use nook_auth2::Base64Failure;
use prost::Message;
use std::collections::{BTreeMap, btree_map::Entry};
use std::iter;
use zeroize::Zeroizing;
const MAX_QR_CODES: usize = 100;
const MAX_URI_BYTES: usize = 16 * 1024;
const MAX_PAYLOAD_BYTES: usize = 1024 * 1024;
const MAX_ITEMS: usize = 10_000;
#[derive(Clone, PartialEq, Message)]
pub(super) struct MigrationPayload {
    #[prost(message, repeated, tag = "1")]
    pub(super) otp_parameters: Vec<OtpParameters>,
    #[prost(int32, tag = "2")]
    pub(super) version: i32,
    #[prost(int32, tag = "3")]
    pub(super) batch_size: i32,
    #[prost(int32, tag = "4")]
    pub(super) batch_index: i32,
    #[prost(int32, tag = "5")]
    pub(super) batch_id: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct BatchIdentity {
    id: i32,
    version: i32,
    size: super::GoogleAuthenticatorMigrationQrCodeCount,
}
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct BatchIndex(usize);

struct ParsedPart {
    batch: BatchIdentity,
    index: BatchIndex,
    parameters: Vec<OtpParameters>,
}

impl TryFrom<&str> for ParsedPart {
    type Error = GoogleAuthenticatorImportError;
    fn try_from(uri: &str) -> Result<ParsedPart, GoogleAuthenticatorImportError> {
        if uri.len() > MAX_URI_BYTES {
            return Err(GoogleAuthenticatorImportError::UriTooLarge);
        }
        let query = uri
            .trim()
            .strip_prefix("otpauth-migration://offline?")
            .ok_or(GoogleAuthenticatorImportError::InvalidUri)?;
        let data = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("data="))
            .ok_or(GoogleAuthenticatorImportError::InvalidUri)?;
        let data = Zeroizing::new(
            percent_encoding::percent_decode_str(data)
                .decode_utf8()?
                .into_owned(),
        );
        let mut decoded = Zeroizing::new(Vec::new());
        Engine::decode_vec(&BASE64, data, &mut decoded).map_err(Base64Failure::from)?;
        if decoded.len() > MAX_PAYLOAD_BYTES {
            return Err(GoogleAuthenticatorImportError::PayloadTooLarge);
        }
        // prost::DecodeError can contain raw wire keys and arbitrary text.
        // Its private error kind offers no payload-free classification.
        let Ok(payload) = MigrationPayload::decode(decoded.as_slice()) else {
            return Err(GoogleAuthenticatorImportError::MalformedProtobuf);
        };
        let batch_size = match payload.batch_size {
            0 => 1,
            value => {
                usize::try_from(value).map_err(GoogleAuthenticatorImportError::InvalidBatchSize)?
            }
        };
        let batch_index = usize::try_from(payload.batch_index)
            .map_err(GoogleAuthenticatorImportError::InvalidBatchIndex)?;
        if batch_size > MAX_QR_CODES || batch_index >= batch_size {
            return Err(GoogleAuthenticatorImportError::InvalidPayload);
        }
        Ok(ParsedPart {
            batch: BatchIdentity {
                id: payload.batch_id,
                version: payload.version,
                size: batch_size.into(),
            },
            index: BatchIndex(batch_index),
            parameters: payload.otp_parameters,
        })
    }
}

/// Private construction preserves the nonempty-parts invariant.
/// ```compile_fail,E0603
/// use nook_core::google_authenticator_import::batch::ParsedMigrationBatch;
/// ```
pub(super) struct ParsedMigrationBatch {
    first: ParsedPart,
    remaining: Vec<ParsedPart>,
}
impl TryFrom<&[String]> for ParsedMigrationBatch {
    type Error = GoogleAuthenticatorImportError;
    fn try_from(uris: &[String]) -> Result<Self, Self::Error> {
        let (first, remaining) = uris
            .split_first()
            .ok_or(GoogleAuthenticatorImportError::Empty)?;
        if uris.len() > MAX_QR_CODES {
            return Err(GoogleAuthenticatorImportError::TooManyQrCodes);
        }
        // Decode all parts before comparing their identities. A malformed URI
        // must still take precedence over mixed or duplicate batch errors.
        let first = ParsedPart::try_from(first.as_str())?;
        let remaining = remaining
            .iter()
            .map(|uri| ParsedPart::try_from(uri.as_str()))
            .collect::<Result<_, _>>()?;
        Ok(Self { first, remaining })
    }
}
impl ParsedMigrationBatch {
    pub(super) fn complete(self) -> Result<CompleteMigrationBatch, GoogleAuthenticatorImportError> {
        let Self { first, remaining } = self;
        let batch = first.batch;
        // Check every identity before inserting anything. Mixed batches
        // must take precedence even if an earlier part is a duplicate.
        remaining.iter().try_for_each(|part| match part.batch {
            identity if identity == batch => Ok(()),
            _ => Err(GoogleAuthenticatorImportError::MixedBatches),
        })?;
        let mut parts = BTreeMap::new();
        for part in iter::once(first).chain(remaining) {
            match parts.entry(part.index) {
                Entry::Vacant(slot) => {
                    slot.insert(part.parameters);
                }
                Entry::Occupied(_) => {
                    return Err(GoogleAuthenticatorImportError::DuplicateBatchPart);
                }
            }
        }
        // Unique indices in [0, size) cover every position exactly once
        // precisely when the number of distinct indices equals the size.
        match super::GoogleAuthenticatorMigrationQrCodeCount::from(parts.len()) {
            observed if observed == batch.size => (),
            _ => return Err(GoogleAuthenticatorImportError::IncompleteBatch(batch.size)),
        }
        match parts.values().map(Vec::len).sum::<usize>() {
            0..=MAX_ITEMS => (),
            _ => return Err(GoogleAuthenticatorImportError::TooManyItems),
        }
        let mut accounts = parts.into_values().flatten();
        let first = accounts
            .next()
            .ok_or(GoogleAuthenticatorImportError::InvalidPayload)?;
        Ok(CompleteMigrationBatch {
            first,
            remaining: accounts.collect(),
        })
    }
}

/// Every complete batch has a first account and one ordered stream of remaining accounts.
pub(super) struct CompleteMigrationBatch {
    first: OtpParameters,
    remaining: Vec<OtpParameters>,
}
impl CompleteMigrationBatch {
    pub(super) fn plan(
        self,
    ) -> Result<GoogleAuthenticatorImportPlan, GoogleAuthenticatorImportError> {
        let source_count = self.remaining.len() + 1;
        let mut items = Vec::with_capacity(source_count);
        let mut skipped_unsupported = 0;
        for parameter in iter::once(self.first).chain(self.remaining) {
            match crate::SecretValue::try_from(parameter) {
                Ok(item) => items.push(item),
                Err(error @ OtpParameterError::IssuerCatalog(_)) => {
                    return Err(GoogleAuthenticatorImportError::InvalidIssuerCatalog(error));
                }
                Err(
                    OtpParameterError::Unsupported
                    | OtpParameterError::Validation(_)
                    | OtpParameterError::UnknownType
                    | OtpParameterError::UnknownAlgorithm
                    | OtpParameterError::UnknownDigits,
                ) => skipped_unsupported += 1,
            }
        }
        Ok(GoogleAuthenticatorImportPlan {
            items,
            source_count: source_count.into(),
            skipped_unsupported: skipped_unsupported.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::parameters::OtpParameters;
    use super::super::tests::MigrationPayloadFixture;
    use super::{
        GoogleAuthenticatorImportError, MAX_URI_BYTES, MigrationPayload, ParsedMigrationBatch,
        ParsedPart,
    };

    #[test]
    fn malformed_percent_encoding_preserves_utf8_without_qr_text() -> anyhow::Result<()> {
        use std::{error::Error as _, str::Utf8Error};
        let Err(error) = ParsedPart::try_from("otpauth-migration://offline?data=private-marker%FF")
        else {
            anyhow::bail!("invalid UTF-8 was accepted");
        };
        assert!(
            error
                .source()
                .is_some_and(|source| source.is::<Utf8Error>())
        );
        assert_eq!(
            error.to_string(),
            "The Google Authenticator QR payload is invalid."
        );
        assert!(!format!("{error:?}").contains("private-marker"));
        Ok(())
    }

    #[test]
    fn count_and_raw_uri_length_errors_precede_decoding() {
        assert!(matches!(
            ParsedMigrationBatch::try_from([].as_slice()),
            Err(GoogleAuthenticatorImportError::Empty)
        ));
        assert!(matches!(
            ParsedMigrationBatch::try_from(vec![String::new(); 101].as_slice()),
            Err(GoogleAuthenticatorImportError::TooManyQrCodes)
        ));
        assert!(matches!(
            ParsedPart::try_from(" ".repeat(MAX_URI_BYTES + 1).as_str()),
            Err(GoogleAuthenticatorImportError::UriTooLarge)
        ));
        assert!(matches!(
            ParsedPart::try_from("otpauth-migration://offline?data=%FF"),
            Err(GoogleAuthenticatorImportError::InvalidText(_))
        ));
    }

    #[test]
    fn first_data_parameter_wins_and_surrounding_whitespace_is_accepted() -> anyhow::Result<()> {
        let uri = MigrationPayload::from(MigrationPayloadFixture {
            otp_parameters: Vec::new(),
            batch_size: 0,
            batch_index: 0,
            batch_id: 7,
        })
        .uri();
        let parsed = ParsedPart::try_from(format!("  {uri}&data=invalid  ").as_str())?;
        assert_eq!(parsed.batch.size, 1.into());
        assert!(matches!(parsed.index, super::BatchIndex(0)));
        let data = uri
            .strip_prefix("otpauth-migration://offline?")
            .ok_or_else(|| anyhow::anyhow!("fixture URI prefix"))?;
        assert!(matches!(
            ParsedPart::try_from(
                format!("otpauth-migration://offline?data=invalid&{data}").as_str()
            ),
            Err(GoogleAuthenticatorImportError::InvalidEncoding(_))
        ));
        Ok(())
    }

    #[test]
    fn batch_coordinates_are_admitted_before_completeness() {
        for (batch_size, batch_index) in [(-1, 0), (101, 0), (1, -1), (1, 1)] {
            let uri = MigrationPayload::from(MigrationPayloadFixture {
                otp_parameters: Vec::new(),
                batch_size,
                batch_index,
                batch_id: 7,
            })
            .uri();
            assert!(matches!(
                ParsedPart::try_from(uri.as_str()),
                Err(GoogleAuthenticatorImportError::InvalidPayload
                    | GoogleAuthenticatorImportError::InvalidBatchSize(_)
                    | GoogleAuthenticatorImportError::InvalidBatchIndex(_))
            ));
        }
    }

    #[test]
    fn version_mismatch_precedes_duplicates_and_empty_accounts() -> anyhow::Result<()> {
        let first = MigrationPayload::from(MigrationPayloadFixture {
            otp_parameters: Vec::new(),
            batch_size: 2,
            batch_index: 0,
            batch_id: 7,
        });
        let mut second = first.clone();
        second.version = 2;
        assert!(matches!(
            ParsedMigrationBatch::try_from([first.uri(), second.uri()].as_slice())?.complete(),
            Err(GoogleAuthenticatorImportError::MixedBatches)
        ));
        second.version = first.version;
        assert!(matches!(
            ParsedMigrationBatch::try_from([first.uri(), second.uri()].as_slice())?.complete(),
            Err(GoogleAuthenticatorImportError::DuplicateBatchPart)
        ));
        second.batch_index = 1;
        assert!(matches!(
            ParsedMigrationBatch::try_from([first.uri(), second.uri()].as_slice())?.complete(),
            Err(GoogleAuthenticatorImportError::InvalidPayload)
        ));
        Ok(())
    }

    #[test]
    fn complete_account_limit_preserves_supported_version_consistency_only() -> anyhow::Result<()> {
        for count in [10_000, 10_001] {
            let mut uris = Vec::new();
            for batch_index in 0..100 {
                let item_count = 100 + usize::from(count == 10_001 && batch_index == 99);
                let mut payload = MigrationPayload::from(MigrationPayloadFixture {
                    otp_parameters: vec![OtpParameters::default(); item_count],
                    batch_size: 100,
                    batch_index,
                    batch_id: 7,
                });
                payload.version = 42;
                uris.push(payload.uri());
            }
            let parsed = ParsedMigrationBatch::try_from(uris.as_slice())?;
            if count == 10_000 {
                let plan = parsed.complete()?.plan()?;
                assert_eq!(plan.source_count, count.into());
                assert_eq!(plan.skipped_unsupported, count.into());
                assert!(plan.items.is_empty());
            } else {
                assert!(matches!(
                    parsed.complete(),
                    Err(GoogleAuthenticatorImportError::TooManyItems)
                ));
            }
        }
        Ok(())
    }
}
