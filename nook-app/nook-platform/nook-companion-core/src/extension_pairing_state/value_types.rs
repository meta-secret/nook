use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Tsify, strum::EnumString,
)]
#[serde(rename_all = "kebab-case")]
#[strum(
    serialize_all = "kebab-case",
    parse_err_ty = UnknownExtensionConnectScope,
    parse_err_fn = UnknownExtensionConnectScope::reject
)]
pub enum ExtensionConnectScope {
    VaultAccess,
    PasswordFilling,
    PasskeyManagement,
    SyncProviderCredentials,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("unsupported extension connection scope")]
pub struct UnknownExtensionConnectScope;

impl UnknownExtensionConnectScope {
    fn reject(_: &str) -> Self {
        Self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify, strum::EnumString)]
#[serde(rename_all = "kebab-case")]
#[strum(
    serialize_all = "kebab-case",
    parse_err_ty = UnknownExtensionPairingVaultType,
    parse_err_fn = UnknownExtensionPairingVaultType::reject
)]
pub enum ExtensionPairingVaultType {
    Simple,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("unsupported extension pairing vault type")]
pub struct UnknownExtensionPairingVaultType;

impl UnknownExtensionPairingVaultType {
    fn reject(_: &str) -> Self {
        Self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_parser_matches_serialized_vocabulary() -> serde_json::Result<()> {
        let scopes = [
            ExtensionConnectScope::VaultAccess,
            ExtensionConnectScope::PasswordFilling,
            ExtensionConnectScope::PasskeyManagement,
            ExtensionConnectScope::SyncProviderCredentials,
        ];
        for scope in scopes {
            let encoded = serde_json::to_string(&scope)?;
            let spelling = serde_json::from_str::<&str>(&encoded)?;
            assert_eq!(ExtensionConnectScope::try_from(spelling), Ok(scope));
            assert_eq!(
                serde_json::from_str::<ExtensionConnectScope>(&encoded)?,
                scope
            );
        }
        assert_eq!(
            ExtensionConnectScope::try_from("Vault-Access"),
            Err(UnknownExtensionConnectScope)
        );
        assert_eq!(
            ExtensionConnectScope::try_from("external-value"),
            Err(UnknownExtensionConnectScope)
        );
        Ok(())
    }

    #[test]
    fn pairing_vault_type_parser_admits_only_the_extension_vocabulary() -> serde_json::Result<()> {
        let encoded = serde_json::to_string(&ExtensionPairingVaultType::Simple)?;
        let spelling = serde_json::from_str::<&str>(&encoded)?;
        assert_eq!(spelling, "simple");
        assert_eq!(
            ExtensionPairingVaultType::try_from(spelling),
            Ok(ExtensionPairingVaultType::Simple)
        );
        assert_eq!(
            ExtensionPairingVaultType::try_from("Simple"),
            Err(UnknownExtensionPairingVaultType)
        );
        assert_eq!(
            ExtensionPairingVaultType::try_from("sentinel"),
            Err(UnknownExtensionPairingVaultType)
        );
        assert_eq!(
            ExtensionPairingVaultType::try_from("external-value"),
            Err(UnknownExtensionPairingVaultType)
        );
        Ok(())
    }
}
