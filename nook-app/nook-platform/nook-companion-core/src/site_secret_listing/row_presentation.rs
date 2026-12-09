//! Rust-selected display text of listing rows and section headers: type labels,
//! row actions, and saved names with their catalog fallbacks.

use super::{
    SiteSecretAction, SiteSecretActionLabels, SiteSecretIdentityHeader, SiteSecretIdentityName,
    SiteSecretKind, SiteSecretMessageKey, SiteSecretVaultLabel, SiteSecretVaultName,
};
use nook_i18n::keys;

/// Whether a saved name is empty prose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SiteSecretNaming {
    Named,
    Unnamed,
}

impl SiteSecretNaming {
    pub(super) fn of(text: &str) -> Self {
        match text.trim() {
            "" => Self::Unnamed,
            _ => Self::Named,
        }
    }
}

impl SiteSecretKind {
    pub(super) fn type_label_key(self) -> SiteSecretMessageKey {
        SiteSecretMessageKey::catalog(match self {
            Self::Login => keys::VaultKey::TypesLogin,
            Self::Authenticator => keys::VaultKey::TypesAuthenticator,
            Self::Passkey => keys::VaultKey::TypesPasskey,
            Self::ApiKey => keys::VaultKey::TypesApiKey,
        })
    }

    pub(super) fn action(self) -> SiteSecretAction {
        match self {
            Self::Login => SiteSecretAction::FillLogin(SiteSecretActionLabels {
                label_key: SiteSecretMessageKey::catalog(keys::ExtensionKey::ActionFill),
                accessible_label_key: SiteSecretMessageKey::catalog(
                    keys::ExtensionKey::ActionFillLogin,
                ),
            }),
            Self::Authenticator => SiteSecretAction::FillCode(SiteSecretActionLabels {
                label_key: SiteSecretMessageKey::catalog(keys::ExtensionKey::ActionFillCode),
                accessible_label_key: SiteSecretMessageKey::catalog(
                    keys::ExtensionKey::ActionFillCodeFor,
                ),
            }),
            Self::Passkey | Self::ApiKey => SiteSecretAction::ViewOnly,
        }
    }
}

impl From<SiteSecretVaultName> for SiteSecretVaultLabel {
    fn from(name: SiteSecretVaultName) -> Self {
        let SiteSecretVaultName(text) = &name;
        match SiteSecretNaming::of(text) {
            SiteSecretNaming::Named => Self::Named { name },
            SiteSecretNaming::Unnamed => Self::Unnamed {
                message_key: SiteSecretMessageKey::catalog(keys::LoginKey::VaultPickerUnnamed),
            },
        }
    }
}

impl From<SiteSecretIdentityName> for SiteSecretIdentityHeader {
    fn from(name: SiteSecretIdentityName) -> Self {
        let SiteSecretIdentityName(text) = &name;
        match SiteSecretNaming::of(text) {
            SiteSecretNaming::Named => Self::Named { name },
            SiteSecretNaming::Unnamed => Self::Unnamed {
                message_key: SiteSecretMessageKey::catalog(
                    keys::ExtensionKey::CompanionOtherVaults,
                ),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct KindPresentationCase {
        kind: SiteSecretKind,
        type_label: keys::VaultKey,
        action: SiteSecretAction,
    }

    #[test]
    fn every_kind_maps_to_its_type_label_and_action() {
        let fill_login = SiteSecretAction::FillLogin(SiteSecretActionLabels {
            label_key: SiteSecretMessageKey::catalog(keys::ExtensionKey::ActionFill),
            accessible_label_key: SiteSecretMessageKey::catalog(
                keys::ExtensionKey::ActionFillLogin,
            ),
        });
        let fill_code = SiteSecretAction::FillCode(SiteSecretActionLabels {
            label_key: SiteSecretMessageKey::catalog(keys::ExtensionKey::ActionFillCode),
            accessible_label_key: SiteSecretMessageKey::catalog(
                keys::ExtensionKey::ActionFillCodeFor,
            ),
        });
        for case in [
            KindPresentationCase {
                kind: SiteSecretKind::Login,
                type_label: keys::VaultKey::TypesLogin,
                action: fill_login,
            },
            KindPresentationCase {
                kind: SiteSecretKind::Authenticator,
                type_label: keys::VaultKey::TypesAuthenticator,
                action: fill_code,
            },
            KindPresentationCase {
                kind: SiteSecretKind::Passkey,
                type_label: keys::VaultKey::TypesPasskey,
                action: SiteSecretAction::ViewOnly,
            },
            KindPresentationCase {
                kind: SiteSecretKind::ApiKey,
                type_label: keys::VaultKey::TypesApiKey,
                action: SiteSecretAction::ViewOnly,
            },
        ] {
            assert_eq!(
                case.kind.type_label_key(),
                SiteSecretMessageKey::catalog(case.type_label)
            );
            assert_eq!(case.kind.action(), case.action);
        }
    }
}
