//! Untrusted offscreen response decoding with requested-vault binding.
use super::{
    ExtensionGrantAuthority, ExtensionPairingStateError, StoreId, StoredExtensionPairingGrant,
};
use nook_auth2::JsonInputError;
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
#[allow(clippy::large_enum_variant)]
enum GrantAuthorityResponseWire {
    NoMatchingAuthority {},
    MissingActiveAuthority {},
    InvalidStoredAuthority {},
    Authorized { grant: StoredExtensionPairingGrant },
}
use tsify::Tsify;
use zeroize::Zeroizing;

#[derive(Debug, Deserialize, Serialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct GrantAuthorityResponseJson(Zeroizing<String>);

impl From<String> for GrantAuthorityResponseJson {
    fn from(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
}

#[derive(Debug, thiserror::Error)]
#[error("invalid extension grant authority response")]
pub enum GrantAuthorityResponseError {
    Decode(#[from] JsonInputError),
    Authority(#[from] ExtensionPairingStateError),
}

impl GrantAuthorityResponseJson {
    pub fn decode(
        self,
        requested: &StoreId,
    ) -> Result<ExtensionGrantAuthority, GrantAuthorityResponseError> {
        let Self(response) = self;
        let wire: GrantAuthorityResponseWire =
            serde_json::from_str(&response).map_err(JsonInputError::from)?;
        let result = match wire {
            GrantAuthorityResponseWire::NoMatchingAuthority {} => {
                ExtensionGrantAuthority::NoMatchingAuthority
            }
            GrantAuthorityResponseWire::MissingActiveAuthority {} => {
                ExtensionGrantAuthority::MissingActiveAuthority
            }
            GrantAuthorityResponseWire::InvalidStoredAuthority {} => {
                ExtensionGrantAuthority::InvalidStoredAuthority
            }
            GrantAuthorityResponseWire::Authorized { grant } => {
                let verified = grant.authorize(requested)?;
                ExtensionGrantAuthority::Authorized(Box::new(verified))
            }
        };
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_malformed_and_unknown_response_shapes() {
        for json in [
            "null",
            "{}",
            r#"{"kind":"Unknown"}"#,
            r#"{"kind":"NoMatchingAuthority","grant":{}}"#,
            r#"{"kind":"Authorized","grant":{}}"#,
        ] {
            assert!(
                GrantAuthorityResponseJson::from(json.to_owned())
                    .decode(&StoreId::before_genesis_placeholder())
                    .is_err()
            );
        }
    }

    #[test]
    fn closed_unit_outcomes_round_trip() -> Result<(), GrantAuthorityResponseError> {
        for (json, expected) in [
            (
                r#"{"kind":"NoMatchingAuthority"}"#,
                ExtensionGrantAuthority::NoMatchingAuthority,
            ),
            (
                r#"{"kind":"MissingActiveAuthority"}"#,
                ExtensionGrantAuthority::MissingActiveAuthority,
            ),
            (
                r#"{"kind":"InvalidStoredAuthority"}"#,
                ExtensionGrantAuthority::InvalidStoredAuthority,
            ),
        ] {
            assert_eq!(
                GrantAuthorityResponseJson::from(json.to_owned())
                    .decode(&StoreId::before_genesis_placeholder())?,
                expected
            );
        }
        Ok(())
    }
}
