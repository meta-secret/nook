#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

//! Typed boundary for passkey account-list session responses.

use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WebsitePasskeyAccountWire {
    credential_id: Zeroizing<String>,
    user_name: Zeroizing<String>,
    user_display_name: Zeroizing<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebsitePasskeyAccountListWire {
    ok: bool,
    accounts: Vec<WebsitePasskeyAccountWire>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct WebsitePasskeyAccount {
    #[tsify(type = "string")]
    pub credential_id: Zeroizing<String>,
    #[tsify(type = "string")]
    pub user_name: Zeroizing<String>,
    #[tsify(type = "string")]
    pub user_display_name: Zeroizing<String>,
}

impl From<WebsitePasskeyAccountWire> for WebsitePasskeyAccount {
    fn from(account: WebsitePasskeyAccountWire) -> Self {
        Self {
            credential_id: account.credential_id,
            user_name: account.user_name,
            user_display_name: account.user_display_name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum WebsitePasskeyAccountList {
    Ready {
        kind: WebsitePasskeyAccountListKind,
        accounts: Vec<WebsitePasskeyAccount>,
    },
    Invalid {
        kind: WebsitePasskeyAccountListKind,
    },
}

impl WebsitePasskeyAccountList {
    #[must_use]
    pub const fn invalid() -> Self {
        Self::Invalid {
            kind: WebsitePasskeyAccountListKind::Invalid,
        }
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(into = "u8")]
pub enum WebsitePasskeyAccountListKind {
    Ready,
    Invalid,
}

impl From<WebsitePasskeyAccountListKind> for u8 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the website passkey account list response tag for JavaScript"
        )
    )]
    fn from(value: WebsitePasskeyAccountListKind) -> Self {
        value as u8
    }
}

impl From<WebsitePasskeyAccountListWire> for WebsitePasskeyAccountList {
    fn from(wire: WebsitePasskeyAccountListWire) -> Self {
        if !wire.ok
            || wire
                .accounts
                .iter()
                .any(|account| account.credential_id.trim().is_empty())
        {
            return Self::invalid();
        }

        Self::Ready {
            kind: WebsitePasskeyAccountListKind::Ready,
            accounts: wire
                .accounts
                .into_iter()
                .map(WebsitePasskeyAccount::from)
                .collect(),
        }
    }
}

impl From<&str> for WebsitePasskeyAccountList {
    fn from(serialized: &str) -> Self {
        serde_json::from_str::<WebsitePasskeyAccountListWire>(serialized)
            .map_or_else(|_| Self::invalid(), Self::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_complete_account_list_atomically() {
        assert!(matches!(
            WebsitePasskeyAccountList::from(
                r#"{"ok":true,"accounts":[{"credentialId":"credential-id","userName":"person@example.test","userDisplayName":"Person"}]}"#,
            ),
            WebsitePasskeyAccountList::Ready { accounts, .. } if accounts.len() == 1
        ));
    }

    #[test]
    fn rejects_the_complete_list_when_any_account_is_malformed() {
        for malformed in [
            r#"{"ok":false}"#,
            r#"{"ok":true,"accounts":[{"credentialId":"credential-id","userName":"person@example.test","userDisplayName":"Person"},{"credentialId":"","userName":"other@example.test","userDisplayName":"Other"}]}"#,
            r#"{"ok":true,"accounts":[{"credentialId":"credential-id","userName":"person@example.test"}]}"#,
            r#"{"ok":true,"accounts":[{"credentialId":"credential-id","userName":"person@example.test","userDisplayName":"Person","foreign":true}]}"#,
        ] {
            assert_eq!(
                WebsitePasskeyAccountList::from(malformed),
                WebsitePasskeyAccountList::invalid()
            );
        }
    }

    #[test]
    fn preserves_empty_lists_blank_names_and_numeric_kinds() -> anyhow::Result<()> {
        let empty = WebsitePasskeyAccountList::from(r#"{"ok":true,"accounts":[]}"#);
        assert_eq!(
            serde_json::to_string(&empty)?,
            r#"{"kind":0,"accounts":[]}"#
        );
        let blank_names = WebsitePasskeyAccountList::from(
            r#"{"ok":true,"accounts":[{"credentialId":"credential","userName":"","userDisplayName":""}]}"#,
        );
        assert_eq!(
            serde_json::to_string(&blank_names)?,
            r#"{"kind":0,"accounts":[{"credentialId":"credential","userName":"","userDisplayName":""}]}"#
        );
        for wire in [
            r#"{"ok":false,"accounts":[]}"#,
            r#"{"ok":true,"accounts":[{"credentialId":" ","userName":"","userDisplayName":""}]}"#,
            "not-json",
        ] {
            let rejected = WebsitePasskeyAccountList::from(wire);
            assert_eq!(rejected, WebsitePasskeyAccountList::invalid());
            assert_eq!(serde_json::to_string(&rejected)?, r#"{"kind":1}"#);
        }
        Ok(())
    }
}
