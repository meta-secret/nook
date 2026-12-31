use serde::de::value::{Error as DecodeError, StrDeserializer};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum ExtensionConnectScope {
    VaultAccess,
    PasswordFilling,
    PasskeyManagement,
    SyncProviderCredentials,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("unsupported extension connection scope")]
pub struct UnknownExtensionConnectScope;

impl TryFrom<&str> for ExtensionConnectScope {
    type Error = UnknownExtensionConnectScope;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::deserialize(StrDeserializer::<DecodeError>::new(value))
            .map_err(|_| UnknownExtensionConnectScope)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum ExtensionPairingVaultType {
    Simple,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("unsupported extension pairing vault type")]
pub struct UnknownExtensionPairingVaultType;

impl TryFrom<&str> for ExtensionPairingVaultType {
    type Error = UnknownExtensionPairingVaultType;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::deserialize(StrDeserializer::<DecodeError>::new(value))
            .map_err(|_| UnknownExtensionPairingVaultType)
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
            assert_eq!(
                serde_json::from_str::<ExtensionConnectScope>(&encoded)?,
                scope
            );
        }
        assert_eq!(
            ExtensionConnectScope::try_from("external-value"),
            Err(UnknownExtensionConnectScope)
        );
        Ok(())
    }

    #[test]
    fn pairing_vault_type_parser_admits_only_the_extension_vocabulary() {
        assert_eq!(
            ExtensionPairingVaultType::try_from("simple"),
            Ok(ExtensionPairingVaultType::Simple)
        );
        assert_eq!(
            ExtensionPairingVaultType::try_from("sentinel"),
            Err(UnknownExtensionPairingVaultType)
        );
        assert_eq!(
            ExtensionPairingVaultType::try_from("external-value"),
            Err(UnknownExtensionPairingVaultType)
        );
    }
}
