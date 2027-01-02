//! Exact-key classification of untrusted browser pairing storage.

use super::{ExtensionPairingStateError, StoredExtensionPairingGrant};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Other browser keys and invalid grants are discarded without keeping their raw payload.
#[derive(Deserialize)]
#[serde(untagged)]
#[allow(clippy::large_enum_variant)]
enum StoredGrantEntry {
    Grant(StoredExtensionPairingGrant),
    Invalid(IgnoredAny),
}
use tsify::Tsify;
use zeroize::Zeroizing;

mod response;
pub use response::*;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct PairingStorageJson(Zeroizing<String>);

impl From<String> for PairingStorageJson {
    fn from(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
}

pub use nook_auth2::StoreId;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct ActiveExtensionVault {
    pub vault_store_id: StoreId,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum ExtensionActiveVaultScope {
    NoActiveVault,
    Active(ActiveExtensionVault),
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct ExtensionGrantAuthorityRequest {
    pub stored_json: PairingStorageJson,
    pub vault_store_id: StoreId,
    pub active_vault: ExtensionActiveVaultScope,
}

/// Validated stored metadata, not proof of current event-log access or unlock.
#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
pub struct AuthorizedExtensionGrant {
    grant: StoredExtensionPairingGrant,
}

#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind")]
pub enum ExtensionGrantAuthority {
    NoMatchingAuthority,
    MissingActiveAuthority,
    InvalidStoredAuthority,
    Authorized(Box<AuthorizedExtensionGrant>),
}

impl ExtensionGrantAuthorityRequest {
    #[must_use]
    pub fn classify(self) -> ExtensionGrantAuthority {
        let PairingStorageJson(stored_json) = self.stored_json;
        let Ok(mut entries) =
            serde_json::from_str::<BTreeMap<String, StoredGrantEntry>>(&stored_json)
        else {
            return ExtensionGrantAuthority::InvalidStoredAuthority;
        };
        let key = StoredExtensionPairingGrant::storage_key_for(&self.vault_store_id);
        let Some(value) = entries.remove(&key) else {
            return match self.active_vault {
                ExtensionActiveVaultScope::Active(active)
                    if active.vault_store_id == self.vault_store_id =>
                {
                    ExtensionGrantAuthority::MissingActiveAuthority
                }
                ExtensionActiveVaultScope::Active(_) | ExtensionActiveVaultScope::NoActiveVault => {
                    ExtensionGrantAuthority::NoMatchingAuthority
                }
            };
        };
        match value {
            StoredGrantEntry::Grant(grant) => match grant.authorize(&self.vault_store_id) {
                Ok(verified) => ExtensionGrantAuthority::Authorized(Box::new(verified)),
                Err(_) => ExtensionGrantAuthority::InvalidStoredAuthority,
            },
            StoredGrantEntry::Invalid(_) => ExtensionGrantAuthority::InvalidStoredAuthority,
        }
    }
}

impl StoredExtensionPairingGrant {
    fn authorize(
        self,
        requested: &StoreId,
    ) -> Result<AuthorizedExtensionGrant, ExtensionPairingStateError> {
        self.validate_for_store(requested)?;
        Ok(AuthorizedExtensionGrant { grant: self })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extension_pairing_state::{ExtensionConnectScope, ExtensionPairingVaultType};
    use serde_json::{Map, Value};
    use std::collections::HashMap;

    #[derive(Deserialize)]
    #[serde(tag = "kind")]
    enum Wire {
        Authorized { grant: StoredExtensionPairingGrant },
    }

    struct Fixture;

    impl Fixture {
        fn request(stored_json: String) -> ExtensionGrantAuthorityRequest {
            ExtensionGrantAuthorityRequest {
                stored_json: stored_json.into(),
                vault_store_id: StoreId::before_genesis_placeholder(),
                active_vault: ExtensionActiveVaultScope::NoActiveVault,
            }
        }

        fn grant() -> StoredExtensionPairingGrant {
            StoredExtensionPairingGrant {
                vault_type: ExtensionPairingVaultType::Simple,
                device_id: "device-test".to_owned(),
                device_public_key: "age1test".to_owned(),
                device_signing_public_key: "signing-test".to_owned(),
                device_label: "Nook Extension".to_owned(),
                vault_store_id: StoreId::before_genesis_placeholder(),
                vault_name: "Personal".to_owned(),
                keyring_label: "Personal keyring".to_owned(),
                approved_at: super::super::ExtensionPairingApprovalEpochMilliseconds::MINIMUM,
                scopes: vec![ExtensionConnectScope::PasswordFilling],
                sync_provider_count: 1.into(),
                event_count: 2.into(),
                event_log_heads: vec!["event-2".to_owned()],
                last_local_sync_at: "2026-07-25T00:00:01.000Z".to_owned(),
            }
        }
    }

    #[test]
    fn absent_target_does_not_consult_unrelated_rows() {
        for json in ["{}", r#"{"unrelated":null}"#] {
            assert_eq!(
                Fixture::request(json.to_owned()).classify(),
                ExtensionGrantAuthority::NoMatchingAuthority
            );
        }
    }

    #[test]
    fn absent_grant_closes_only_the_exact_active_vault() -> anyhow::Result<()> {
        for (vault, expected) in [
            (
                StoreId::before_genesis_placeholder(),
                ExtensionGrantAuthority::MissingActiveAuthority,
            ),
            (
                StoreId::parse("store_lmnopqrstuv")?,
                ExtensionGrantAuthority::NoMatchingAuthority,
            ),
        ] {
            let mut request = Fixture::request("{}".to_owned());
            request.active_vault = ExtensionActiveVaultScope::Active(ActiveExtensionVault {
                vault_store_id: vault,
            });
            assert_eq!(request.classify(), expected);
        }
        Ok(())
    }

    #[test]
    fn rejects_malformed_root_or_target() {
        for json in [
            "invalid",
            "null",
            "[]",
            "42",
            r#"{"nook:extension-pairing-grant:store_abcdefghijk":null}"#,
            r#"{"nook:extension-pairing-grant:store_abcdefghijk":{}}"#,
        ] {
            assert_eq!(
                Fixture::request(json.to_owned()).classify(),
                ExtensionGrantAuthority::InvalidStoredAuthority
            );
        }
    }

    #[test]
    fn valid_exact_target_ignores_malformed_unrelated_row() -> anyhow::Result<()> {
        let grant = Fixture::grant();
        let mut entries = Map::new();
        entries.insert(
            StoredExtensionPairingGrant::storage_key_for(&StoreId::before_genesis_placeholder()),
            serde_json::to_value(&grant)?,
        );
        entries.insert("unrelated".to_owned(), Value::Null);
        assert_eq!(
            Fixture::request(serde_json::to_string(&entries)?).classify(),
            ExtensionGrantAuthority::Authorized(Box::new(AuthorizedExtensionGrant { grant }))
        );
        Ok(())
    }

    #[test]
    fn rejects_mismatched_key_and_incomplete_grant() -> anyhow::Result<()> {
        let mut mismatched = Fixture::grant();
        mismatched.vault_store_id = StoreId::parse("store_lmnopqrstuv")?;
        let mut incomplete = Fixture::grant();
        incomplete.scopes.clear();
        for grant in [mismatched, incomplete] {
            let entries = HashMap::from([(
                StoredExtensionPairingGrant::storage_key_for(&StoreId::before_genesis_placeholder()),
                grant,
            )]);
            assert_eq!(
                Fixture::request(serde_json::to_string(&entries)?).classify(),
                ExtensionGrantAuthority::InvalidStoredAuthority
            );
        }
        Ok(())
    }

    #[test]
    fn generated_contract_preserves_names_and_authorized_payload() -> anyhow::Result<()> {
        use std::error::Error;
        for variant in [
            "NoMatchingAuthority",
            "MissingActiveAuthority",
            "InvalidStoredAuthority",
            "Authorized",
        ] {
            assert!(ExtensionGrantAuthority::DECL.contains(variant));
        }
        assert!(AuthorizedExtensionGrant::DECL.contains("grant: StoredExtensionPairingGrant"));
        let grant = Fixture::grant();
        let outcome = ExtensionGrantAuthority::Authorized(Box::new(AuthorizedExtensionGrant {
            grant: grant.clone(),
        }));
        let Wire::Authorized { grant: decoded } =
            serde_json::from_str(&serde_json::to_string(&outcome)?)?;
        assert_eq!(decoded, grant);
        let response = serde_json::to_string(&outcome)?;
        assert_eq!(
            GrantAuthorityResponseJson::from(response.clone())
                .decode(&StoreId::before_genesis_placeholder())?,
            outcome
        );
        let Err(error) = GrantAuthorityResponseJson::from(response)
            .decode(&StoreId::parse("store_lmnopqrstuv")?)
        else {
            anyhow::bail!("authority for an unrelated store accepted");
        };
        assert!(matches!(
            error
                .source()
                .and_then(|cause| cause.downcast_ref::<ExtensionPairingStateError>()),
            Some(ExtensionPairingStateError::InvalidGrant)
        ));
        Ok(())
    }
}
