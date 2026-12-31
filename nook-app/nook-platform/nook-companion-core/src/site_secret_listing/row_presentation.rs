//! Rust-selected display text of listing rows and section headers: type labels,
//! row actions, and saved names with their catalog fallbacks.

use super::{
    SiteSecretAction, SiteSecretActionLabels, SiteSecretKind, SiteSecretMessageKey,
    SiteSecretVaultLabel, SiteSecretVaultName,
};
use nook_i18n::keys;

/// Whether a saved name is empty prose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SiteSecretNaming {
    Named,
    Unnamed,
}

impl From<&str> for SiteSecretNaming {
    fn from(text: &str) -> Self {
        match text.trim() {
            "" => Self::Unnamed,
            _ => Self::Named,
        }
    }
}

impl From<SiteSecretKind> for SiteSecretMessageKey {
    fn from(kind: SiteSecretKind) -> Self {
        Self::from(match kind {
            SiteSecretKind::Login => keys::VaultKey::TypesLogin,
            SiteSecretKind::Authenticator => keys::VaultKey::TypesAuthenticator,
            SiteSecretKind::Passkey => keys::VaultKey::TypesPasskey,
            SiteSecretKind::ApiKey => keys::VaultKey::TypesApiKey,
        })
    }
}

impl From<SiteSecretKind> for SiteSecretAction {
    fn from(kind: SiteSecretKind) -> Self {
        match kind {
            SiteSecretKind::Login => Self::FillLogin(SiteSecretActionLabels {
                label_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionFill),
                accessible_label_key: SiteSecretMessageKey::from(
                    keys::ExtensionKey::ActionFillLogin,
                ),
            }),
            SiteSecretKind::Authenticator => Self::FillCode(SiteSecretActionLabels {
                label_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionFillCode),
                accessible_label_key: SiteSecretMessageKey::from(
                    keys::ExtensionKey::ActionFillCodeFor,
                ),
            }),
            SiteSecretKind::Passkey | SiteSecretKind::ApiKey => Self::ViewOnly,
        }
    }
}

impl From<SiteSecretVaultName> for SiteSecretVaultLabel {
    fn from(name: SiteSecretVaultName) -> Self {
        let SiteSecretVaultName(text) = &name;
        match SiteSecretNaming::from(text.as_str()) {
            SiteSecretNaming::Named => Self::Named { name },
            SiteSecretNaming::Unnamed => Self::Unnamed {
                message_key: SiteSecretMessageKey::from(keys::LoginKey::VaultPickerUnnamed),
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
            label_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionFill),
            accessible_label_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionFillLogin),
        });
        let fill_code = SiteSecretAction::FillCode(SiteSecretActionLabels {
            label_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionFillCode),
            accessible_label_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionFillCodeFor),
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
                SiteSecretMessageKey::from(case.kind),
                SiteSecretMessageKey::from(case.type_label)
            );
            assert_eq!(SiteSecretAction::from(case.kind), case.action);
        }
    }
}
