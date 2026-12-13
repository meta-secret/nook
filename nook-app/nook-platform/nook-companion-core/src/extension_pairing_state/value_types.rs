use serde::de::value::{Error as DecodeError, StrDeserializer};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify, strum::IntoStaticStr,
)]
#[strum(serialize_all = "kebab-case")]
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

impl ExtensionConnectScope {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        self.into()
    }

    pub fn parse(value: &str) -> Result<Self, UnknownExtensionConnectScope> {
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

impl ExtensionPairingVaultType {
    pub fn parse(value: &str) -> Result<Self, UnknownExtensionPairingVaultType> {
        Self::deserialize(StrDeserializer::<DecodeError>::new(value))
            .map_err(|_| UnknownExtensionPairingVaultType)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_parser_matches_serialized_vocabulary() {
        let scopes = [
            ExtensionConnectScope::VaultAccess,
            ExtensionConnectScope::PasswordFilling,
            ExtensionConnectScope::PasskeyManagement,
            ExtensionConnectScope::SyncProviderCredentials,
        ];
        for scope in scopes {
            assert_eq!(ExtensionConnectScope::parse(scope.as_str()), Ok(scope));
        }
        assert_eq!(
            ExtensionConnectScope::parse("external-value"),
            Err(UnknownExtensionConnectScope)
        );
    }

    #[test]
    fn pairing_vault_type_parser_admits_only_the_extension_vocabulary() {
        assert_eq!(
            ExtensionPairingVaultType::parse("simple"),
            Ok(ExtensionPairingVaultType::Simple)
        );
        assert_eq!(
            ExtensionPairingVaultType::parse("sentinel"),
            Err(UnknownExtensionPairingVaultType)
        );
        assert_eq!(
            ExtensionPairingVaultType::parse("external-value"),
            Err(UnknownExtensionPairingVaultType)
        );
    }
}
