#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

//! Typed runtime response boundary for website-login options.

use crate::WebsiteLoginMatchAvailability;
use nook_auth2::JsonInputError;
use serde::{Deserialize, Serialize};
use std::num::TryFromIntError;
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WebsiteLoginAccountWire {
    vault_store_id: String,
    vault_name: String,
    secret_id: String,
    #[tsify(type = "string")]
    username: Zeroizing<String>,
    website_url: String,
    website_host: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields, tag = "status", rename_all = "kebab-case")]
pub enum WebsiteLoginOptionsAvailableWire {
    Ready {
        ok: bool,
        #[serde(rename = "authorizationGeneration")]
        #[tsify(type = "string")]
        authorization_generation: Zeroizing<String>,
        accounts: Vec<WebsiteLoginAccountWire>,
    },
    Locked {
        ok: bool,
    },
    Unavailable {
        ok: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct WebsiteLoginOptionsRejectedWire {
    ok: bool,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum WebsiteLoginOptionsWire {
    Available(WebsiteLoginOptionsAvailableWire),
    Rejected(WebsiteLoginOptionsRejectedWire),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(transparent)]
pub struct WebsiteLoginOptionsWireValue(WebsiteLoginOptionsWire);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct WebsiteLoginAccountOption {
    pub vault_store_id: String,
    pub vault_name: String,
    pub secret_id: String,
    #[tsify(type = "string")]
    pub username: Zeroizing<String>,
    pub website_url: String,
    pub website_host: String,
}

impl From<WebsiteLoginAccountWire> for WebsiteLoginAccountOption {
    fn from(account: WebsiteLoginAccountWire) -> Self {
        Self {
            vault_store_id: account.vault_store_id,
            vault_name: account.vault_name,
            secret_id: account.secret_id,
            username: account.username,
            website_url: account.website_url,
            website_host: account.website_host,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum WebsiteLoginOptions {
    Ready {
        kind: WebsiteLoginOptionsKind,
        #[tsify(type = "string")]
        authorization_generation: Zeroizing<String>,
        accounts: Vec<WebsiteLoginAccountOption>,
    },
    Locked {
        kind: WebsiteLoginOptionsKind,
    },
    Unavailable {
        kind: WebsiteLoginOptionsKind,
    },
    Rejected {
        kind: WebsiteLoginOptionsKind,
        reason: String,
    },
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebsiteLoginOptionsKind {
    Ready,
    Locked,
    Unavailable,
    Rejected,
}

impl Serialize for WebsiteLoginOptionsKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("website login options response is malformed")]
pub enum WebsiteLoginOptionsDecodeError {
    Malformed,
    Decode(#[from] JsonInputError),
    AccountCount(#[from] TryFromIntError),
}

impl TryFrom<&str> for WebsiteLoginOptions {
    type Error = WebsiteLoginOptionsDecodeError;

    fn try_from(serialized: &str) -> Result<Self, Self::Error> {
        let wire = serde_json::from_str::<WebsiteLoginOptionsWireValue>(serialized)
            .map_err(JsonInputError::from)?;
        Self::try_from(wire)
    }
}

impl TryFrom<WebsiteLoginOptionsWireValue> for WebsiteLoginOptions {
    type Error = WebsiteLoginOptionsDecodeError;
    fn try_from(wire: WebsiteLoginOptionsWireValue) -> Result<Self, Self::Error> {
        let WebsiteLoginOptionsWireValue(wire) = wire;
        match wire {
            WebsiteLoginOptionsWire::Available(WebsiteLoginOptionsAvailableWire::Ready {
                ok: true,
                authorization_generation,
                accounts,
            }) => {
                if authorization_generation.trim().is_empty()
                    || accounts.iter().any(|account| {
                        account.vault_store_id.trim().is_empty()
                            || account.secret_id.trim().is_empty()
                    })
                {
                    return Err(WebsiteLoginOptionsDecodeError::Malformed);
                }
                Ok(Self::Ready {
                    kind: WebsiteLoginOptionsKind::Ready,
                    authorization_generation,
                    accounts: accounts
                        .into_iter()
                        .map(WebsiteLoginAccountOption::from)
                        .collect(),
                })
            }
            WebsiteLoginOptionsWire::Available(WebsiteLoginOptionsAvailableWire::Locked {
                ok: true,
            }) => Ok(Self::Locked {
                kind: WebsiteLoginOptionsKind::Locked,
            }),
            WebsiteLoginOptionsWire::Available(WebsiteLoginOptionsAvailableWire::Unavailable {
                ok: true,
            }) => Ok(Self::Unavailable {
                kind: WebsiteLoginOptionsKind::Unavailable,
            }),
            WebsiteLoginOptionsWire::Rejected(WebsiteLoginOptionsRejectedWire {
                ok: false,
                reason,
            }) if !reason.trim().is_empty() => Ok(Self::Rejected {
                kind: WebsiteLoginOptionsKind::Rejected,
                reason,
            }),
            WebsiteLoginOptionsWire::Available(_)
            | WebsiteLoginOptionsWire::Rejected(WebsiteLoginOptionsRejectedWire { .. }) => {
                Err(WebsiteLoginOptionsDecodeError::Malformed)
            }
        }
    }
}

impl TryFrom<WebsiteLoginOptions> for WebsiteLoginMatchAvailability {
    type Error = WebsiteLoginOptionsDecodeError;

    fn try_from(options: WebsiteLoginOptions) -> Result<Self, Self::Error> {
        Ok(match options {
            WebsiteLoginOptions::Ready { accounts, .. } => Self::Ready {
                count: u32::try_from(accounts.len())?.into(),
            },
            WebsiteLoginOptions::Locked { .. } => Self::Locked,
            WebsiteLoginOptions::Unavailable { .. } | WebsiteLoginOptions::Rejected { .. } => {
                Self::Unavailable
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_every_login_options_variant_and_invariant() -> anyhow::Result<()> {
        let ready = r#"{"ok":true,"status":"ready","authorizationGeneration":"epoch-1","accounts":[{"vaultStoreId":"vault","vaultName":"Personal","secretId":"secret","username":"alice","websiteUrl":"https://example.com","websiteHost":"example.com"}]}"#;
        let projected = WebsiteLoginOptions::try_from(ready)?;
        let diagnostics = format!("{projected:?}");
        assert!(!diagnostics.contains("alice"));
        assert!(!diagnostics.contains("epoch-1"));
        assert!(matches!(projected, WebsiteLoginOptions::Ready { .. }));
        for serialized in [
            r#"{"ok":true,"status":"locked"}"#,
            r#"{"ok":true,"status":"unavailable"}"#,
            r#"{"ok":false,"reason":"vault-locked"}"#,
        ] {
            assert!(WebsiteLoginOptions::try_from(serialized).is_ok());
        }
        assert!(
            WebsiteLoginOptions::try_from(ready.replacen("\"vault\"", "\"\"", 1).as_str()).is_err()
        );
        for malformed in [
            r#"{"ok":true,"status":"ready"}"#,
            r#"{"ok":false,"status":"ready","accounts":[]}"#,
            r#"{"ok":false,"status":"locked"}"#,
            r#"{"ok":false,"status":"unavailable"}"#,
            r#"{"ok":true,"reason":"vault-locked"}"#,
            r#"{"ok":false,"reason":" "}"#,
            r#"{"ok":false,"reason":"vault-locked","unexpected":true}"#,
            r#"{"ok":true,"status":"locked","unexpected":true}"#,
            r#"{"ok":true,"status":"ready","authorizationGeneration":" ","accounts":[]}"#,
            r#"{"ok":true,"status":"ready","authorizationGeneration":"epoch-1","accounts":[{"vaultStoreId":"vault","vaultName":"Personal","secretId":" ","username":"alice","websiteUrl":"https://example.com","websiteHost":"example.com"}]}"#,
            r#"{"ok":true,"status":"ready","authorizationGeneration":"epoch-1","accounts":[{"vaultStoreId":"vault","vaultName":"Personal","secretId":"secret","username":"alice","websiteUrl":"https://example.com","websiteHost":"example.com","password":"foreign"}]}"#,
        ] {
            assert!(WebsiteLoginOptions::try_from(malformed).is_err());
        }
        Ok(())
    }

    #[test]
    fn malformed_options_preserve_syntax_causes_but_never_input_values() -> anyhow::Result<()> {
        use nook_auth2::JsonFailure;
        use std::error::Error;

        for invalid in ["{", "{!"] {
            let Err(error) = WebsiteLoginOptions::try_from(invalid) else {
                anyhow::bail!("malformed options accepted");
            };
            let Some(reason) = error.source() else {
                anyhow::bail!("missing JSON classification");
            };
            assert!(
                reason
                    .source()
                    .is_some_and(<dyn Error + 'static>::is::<serde_json::Error>)
            );
        }
        let Err(error) = WebsiteLoginOptions::try_from(r#"{"status":"private-marker"}"#) else {
            anyhow::bail!("unknown login status accepted");
        };
        assert!(!format!("{error} {error:?}").contains("private-marker"));
        assert!(matches!(
            error
                .source()
                .and_then(|reason| reason.source())
                .and_then(|cause| cause.downcast_ref::<JsonFailure>()),
            Some(JsonFailure::Data)
        ));
        Ok(())
    }

    #[test]
    fn derives_closed_login_match_availability() -> anyhow::Result<()> {
        for (serialized, expected) in [
            (
                r#"{"ok":true,"status":"ready","authorizationGeneration":"epoch-1","accounts":[{"vaultStoreId":"vault","vaultName":"Personal","secretId":"secret","username":"alice","websiteUrl":"https://example.com","websiteHost":"example.com"}]}"#,
                WebsiteLoginMatchAvailability::Ready { count: 1.into() },
            ),
            (
                r#"{"ok":true,"status":"locked"}"#,
                WebsiteLoginMatchAvailability::Locked,
            ),
            (
                r#"{"ok":true,"status":"unavailable"}"#,
                WebsiteLoginMatchAvailability::Unavailable,
            ),
            (
                r#"{"ok":false,"reason":"login-forbidden-origin"}"#,
                WebsiteLoginMatchAvailability::Unavailable,
            ),
        ] {
            let wire = serde_json::from_str::<WebsiteLoginOptionsWireValue>(serialized)?;
            assert_eq!(
                WebsiteLoginMatchAvailability::try_from(WebsiteLoginOptions::try_from(wire)?)?,
                expected
            );
        }
        Ok(())
    }

    #[test]
    fn preserves_empty_lists_presentation_fields_and_numeric_kinds() -> anyhow::Result<()> {
        let empty = WebsiteLoginOptions::try_from(
            r#"{"ok":true,"status":"ready","authorizationGeneration":"epoch","accounts":[]}"#,
        )?;
        assert_eq!(
            serde_json::to_string(&empty)?,
            r#"{"kind":0,"authorizationGeneration":"epoch","accounts":[]}"#
        );
        assert_eq!(
            WebsiteLoginMatchAvailability::try_from(empty)?,
            WebsiteLoginMatchAvailability::Ready { count: 0.into() }
        );
        let blank_presentation = r#"{"ok":true,"status":"ready","authorizationGeneration":"epoch","accounts":[{"vaultStoreId":"vault","vaultName":"","secretId":"secret","username":"","websiteUrl":"","websiteHost":""}]}"#;
        let response = WebsiteLoginOptions::try_from(blank_presentation)?;
        assert_eq!(
            WebsiteLoginMatchAvailability::try_from(response)?,
            WebsiteLoginMatchAvailability::Ready { count: 1.into() }
        );
        for invalid in [
            blank_presentation.replace("\"epoch\"", "\" \""),
            blank_presentation.replace("\"secret\"", "\" \""),
        ] {
            assert!(matches!(
                WebsiteLoginOptions::try_from(invalid.as_str()),
                Err(WebsiteLoginOptionsDecodeError::Malformed)
            ));
        }
        for (wire, expected) in [
            (r#"{"ok":true,"status":"locked"}"#, r#"{"kind":1}"#),
            (r#"{"ok":true,"status":"unavailable"}"#, r#"{"kind":2}"#),
            (
                r#"{"ok":false,"reason":"denied"}"#,
                r#"{"kind":3,"reason":"denied"}"#,
            ),
        ] {
            assert_eq!(
                serde_json::to_string(&WebsiteLoginOptions::try_from(wire)?)?,
                expected
            );
        }
        Ok(())
    }
}
