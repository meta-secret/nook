//! Keyring:vault sections of the "This site" listing.
//!
//! Every paired vault becomes one section, even when the page needs none of
//! its matches. Keyrings keep the order of their first vault in the pairing
//! grants. Each keyring's vaults stay adjacent in grant order. Rows sort
//! inside their section by kind, then title, then account.

use super::page_need::SiteSecretRelevance;
use super::{
    SitePageNeed, SiteSecretAccount, SiteSecretItemId, SiteSecretKeyring, SiteSecretKind,
    SiteSecretListing, SiteSecretListingSummary, SiteSecretMessageKey, SiteSecretRow,
    SiteSecretSection, SiteSecretSectionContent, SiteSecretTitle, SiteSecretVault,
    SiteSecretVaultLabel,
};
use nook_i18n::keys;

/// One vault's section with the keyring that orders it.
struct SiteSecretSectionDraft {
    keyring: SiteSecretKeyring,
    section: SiteSecretSection,
}

/// The sections of one keyring, in grant order.
struct SiteSecretKeyringSections {
    keyring: SiteSecretKeyring,
    sections: Vec<SiteSecretSection>,
}

/// Keyrings in order of their first vault in the pairing grants.
pub(super) struct SiteSecretSectionGrouping {
    need: SitePageNeed,
    keyrings: Vec<SiteSecretKeyringSections>,
}

/// Stable row sort key inside one section.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct SiteSecretRowOrder {
    kind: SiteSecretKind,
    title: SiteSecretSortText,
    account: SiteSecretSortText,
}

/// Case-folded display text that rows sort by, so case never reorders them.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct SiteSecretSortText(String);

impl From<&SiteSecretTitle> for SiteSecretSortText {
    fn from(text: &SiteSecretTitle) -> Self {
        let SiteSecretTitle(title) = text;
        Self(title.to_lowercase())
    }
}

impl From<&SiteSecretAccount> for SiteSecretSortText {
    fn from(text: &SiteSecretAccount) -> Self {
        let SiteSecretAccount(account) = text;
        Self(account.to_lowercase())
    }
}

impl SiteSecretVault {
    /// The vault's section: its keyring and vault labels with the rows the
    /// page needs.
    fn section(self, need: SitePageNeed) -> SiteSecretSectionDraft {
        let Self {
            vault_store_id,
            vault_name,
            keyring,
            matches,
        } = self;
        let rows: Vec<SiteSecretRow> = matches
            .items
            .into_iter()
            .filter(|item| match item.kind.relevance(need) {
                SiteSecretRelevance::Relevant => true,
                SiteSecretRelevance::Hidden => false,
            })
            .map(|item| SiteSecretRow {
                kind: item.kind,
                item_id: SiteSecretItemId {
                    vault_store_id: vault_store_id.clone(),
                    secret_id: item.secret_id,
                },
                type_label_key: item.kind.into(),
                title: item.title,
                account: item.account,
                saved_host: item.saved_host,
                action: item.kind.into(),
            })
            .collect();
        let section = SiteSecretSection {
            keyring: keyring.name.clone(),
            vault: SiteSecretVaultLabel::from(vault_name),
            content: rows.into(),
            vault_store_id,
        };
        SiteSecretSectionDraft { keyring, section }
    }
}

impl From<Vec<SiteSecretRow>> for SiteSecretSectionContent {
    /// Rows sorted by kind, then by title, then by account, ignoring case; or
    /// the empty line when the vault has nothing the page needs.
    fn from(mut rows: Vec<SiteSecretRow>) -> Self {
        rows.sort_by_cached_key(|row| SiteSecretRowOrder {
            kind: row.kind,
            title: (&row.title).into(),
            account: (&row.account).into(),
        });
        match rows.as_slice() {
            [] => Self::Empty {
                message_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionSiteVaultEmpty),
            },
            [_, ..] => Self::Listed { rows },
        }
    }
}

impl From<SitePageNeed> for SiteSecretSectionGrouping {
    fn from(need: SitePageNeed) -> Self {
        Self {
            need,
            keyrings: Vec::new(),
        }
    }
}

impl SiteSecretSectionGrouping {
    #[must_use]
    pub(super) fn with_vault(mut self, vault: SiteSecretVault) -> Self {
        let SiteSecretSectionDraft { keyring, section } = vault.section(self.need);
        match self
            .keyrings
            .iter_mut()
            .find(|group| group.keyring == keyring)
        {
            Some(group) => group.sections.push(section),
            None => self.keyrings.push(SiteSecretKeyringSections {
                keyring,
                sections: vec![section],
            }),
        }
        self
    }
}

impl From<SiteSecretSectionGrouping> for SiteSecretListing {
    fn from(grouping: SiteSecretSectionGrouping) -> Self {
        let SiteSecretSectionGrouping { need, keyrings } = grouping;
        let sections: Vec<SiteSecretSection> = keyrings
            .into_iter()
            .flat_map(|group| group.sections)
            .collect();
        let summary = match sections.iter().find(|section| match section.content {
            SiteSecretSectionContent::Listed { .. } => true,
            SiteSecretSectionContent::Empty { .. } => false,
        }) {
            Some(_) => SiteSecretListingSummary::Listed,
            None => need.into(),
        };
        SiteSecretListing {
            summary,
            sections,
            page_offer: need.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        SiteSecretItem, SiteSecretKeyringDevice, SiteSecretKeyringName, SiteSecretListingRequest,
        SiteSecretMatches, SiteSecretSavedHost, SiteSecretVaultName, SiteSecretVaults,
    };
    use super::*;
    use nook_auth2::{SecretId, StoreId};

    /// One site-bound item saved for namecheap.com.
    struct ItemFixture {
        kind: SiteSecretKind,
        id: &'static str,
        title: &'static str,
        account: &'static str,
    }

    /// One paired vault and the items its session matched.
    struct VaultFixture {
        store: &'static str,
        vault_name: &'static str,
        device: &'static str,
        keyring: &'static str,
        items: Vec<ItemFixture>,
    }

    /// Fixture vaults, in grant order, presented for one page need.
    struct SectionScenario {
        page_need: SitePageNeed,
        vaults: Vec<VaultFixture>,
    }

    /// Where a section sits and what its header shows.
    #[derive(Debug, PartialEq, Eq)]
    struct SectionHeading {
        store: StoreId,
        keyring: SiteSecretKeyringName,
        vault: SiteSecretVaultLabel,
    }

    impl ItemFixture {
        fn login(id: &'static str) -> Self {
            Self {
                kind: SiteSecretKind::Login,
                id,
                title: "namecheap.com",
                account: "bynull",
            }
        }
    }

    impl From<&ItemFixture> for SiteSecretItem {
        fn from(item: &ItemFixture) -> Self {
            Self {
                kind: item.kind,
                secret_id: SecretId::from_vault_record(item.id),
                title: SiteSecretTitle::from(item.title.to_owned()),
                account: SiteSecretAccount::from(item.account.to_owned()),
                saved_host: SiteSecretSavedHost::from("namecheap.com".to_owned()),
            }
        }
    }

    impl TryFrom<&VaultFixture> for SiteSecretVault {
        type Error = nook_auth2::ValidationError;

        fn try_from(vault: &VaultFixture) -> Result<Self, Self::Error> {
            Ok(Self {
                vault_store_id: StoreId::parse(vault.store)?,
                vault_name: SiteSecretVaultName::from(vault.vault_name.to_owned()),
                keyring: SiteSecretKeyring {
                    device_id: SiteSecretKeyringDevice::from(vault.device.to_owned()),
                    name: SiteSecretKeyringName::from(vault.keyring.to_owned()),
                },
                matches: SiteSecretMatches {
                    items: vault.items.iter().map(SiteSecretItem::from).collect(),
                },
            })
        }
    }

    impl SectionScenario {
        fn listing(&self) -> anyhow::Result<SiteSecretListing> {
            let vaults = self
                .vaults
                .iter()
                .map(SiteSecretVault::try_from)
                .collect::<Result<_, _>>()?;
            Ok(SiteSecretListingRequest {
                page_need: self.page_need,
                vaults: SiteSecretVaults { vaults },
            }
            .present())
        }

        fn headings(&self) -> anyhow::Result<Vec<SectionHeading>> {
            Ok(self
                .listing()?
                .sections
                .into_iter()
                .map(|section| SectionHeading {
                    store: section.vault_store_id,
                    keyring: section.keyring,
                    vault: section.vault,
                })
                .collect())
        }

        /// Secret ids of the only section, in row order.
        fn only_section_secrets(&self) -> anyhow::Result<Vec<SecretId>> {
            let sections = self.listing()?.sections;
            let [
                SiteSecretSection {
                    content: SiteSecretSectionContent::Listed { rows },
                    ..
                },
            ] = sections.as_slice()
            else {
                anyhow::bail!("expected one listed section, got {sections:?}");
            };
            Ok(rows
                .iter()
                .map(|row| row.item_id.secret_id.clone())
                .collect())
        }
    }

    #[test]
    fn sections_follow_grant_order_with_keyring_vaults_adjacent() -> anyhow::Result<()> {
        let scenario = SectionScenario {
            page_need: SitePageNeed::Credentials,
            vaults: vec![
                VaultFixture {
                    store: "store_SMypl8K0w9b",
                    vault_name: "one",
                    device: "device-p",
                    keyring: "Personal",
                    items: vec![ItemFixture::login("secret_b0000000000")],
                },
                VaultFixture {
                    store: "store_SMypl8K0w9c",
                    vault_name: "two",
                    device: "device-w",
                    keyring: "work",
                    items: vec![ItemFixture::login("secret_c0000000000")],
                },
                VaultFixture {
                    store: "store_SMypl8K0w9d",
                    vault_name: "three",
                    device: "device-p",
                    keyring: "Personal",
                    items: vec![ItemFixture::login("secret_d0000000000")],
                },
                VaultFixture {
                    store: "store_SMypl8K0w9e",
                    vault_name: "twin",
                    device: "device-x",
                    keyring: "Personal",
                    items: vec![ItemFixture::login("secret_e0000000000")],
                },
            ],
        };
        let stores: Vec<StoreId> = scenario
            .headings()?
            .into_iter()
            .map(|heading| heading.store)
            .collect();
        let expected = [
            "store_SMypl8K0w9b",
            "store_SMypl8K0w9d",
            "store_SMypl8K0w9c",
            "store_SMypl8K0w9e",
        ]
        .into_iter()
        .map(StoreId::parse)
        .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(stores, expected);
        Ok(())
    }

    #[test]
    fn headers_keep_the_keyring_name_even_for_unnamed_vaults() -> anyhow::Result<()> {
        let scenario = SectionScenario {
            page_need: SitePageNeed::AnySiteSecret,
            vaults: vec![
                VaultFixture {
                    store: "store_SMypl8K0w9a",
                    vault_name: "test",
                    device: "device-p",
                    keyring: "Personal",
                    items: vec![],
                },
                VaultFixture {
                    store: "store_SMypl8K0w9b",
                    vault_name: " ",
                    device: "device-w",
                    keyring: "work",
                    items: vec![],
                },
            ],
        };
        assert_eq!(
            scenario.headings()?,
            [
                SectionHeading {
                    store: StoreId::parse("store_SMypl8K0w9a")?,
                    keyring: SiteSecretKeyringName::from("Personal".to_owned()),
                    vault: SiteSecretVaultLabel::Named {
                        name: SiteSecretVaultName::from("test".to_owned()),
                    },
                },
                SectionHeading {
                    store: StoreId::parse("store_SMypl8K0w9b")?,
                    keyring: SiteSecretKeyringName::from("work".to_owned()),
                    vault: SiteSecretVaultLabel::Unnamed {
                        message_key: SiteSecretMessageKey::from(keys::LoginKey::VaultPickerUnnamed,),
                    },
                },
            ]
        );
        Ok(())
    }

    #[test]
    fn vault_without_needed_matches_presents_the_empty_line() -> anyhow::Result<()> {
        let listing = SectionScenario {
            page_need: SitePageNeed::Credentials,
            vaults: vec![
                VaultFixture {
                    store: "store_SMypl8K0w9a",
                    vault_name: "bynull",
                    device: "device-p",
                    keyring: "Personal",
                    items: vec![ItemFixture::login("secret_login000000")],
                },
                VaultFixture {
                    store: "store_SMypl8K0w9b",
                    vault_name: "nothing",
                    device: "device-p",
                    keyring: "Personal",
                    items: vec![],
                },
                VaultFixture {
                    store: "store_SMypl8K0w9c",
                    vault_name: "codes",
                    device: "device-w",
                    keyring: "work",
                    items: vec![ItemFixture {
                        kind: SiteSecretKind::Authenticator,
                        id: "secret_totp0000000",
                        title: "Namecheap",
                        account: "bynull",
                    }],
                },
            ],
        }
        .listing()?;
        assert_eq!(listing.summary, SiteSecretListingSummary::Listed);
        let empty_line = SiteSecretSectionContent::Empty {
            message_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionSiteVaultEmpty),
        };
        let [listed, nothing, filtered] = listing.sections.as_slice() else {
            anyhow::bail!("expected three sections, got {:?}", listing.sections);
        };
        let SiteSecretSectionContent::Listed { rows } = &listed.content else {
            anyhow::bail!("expected the login row, got {:?}", listed.content);
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(nothing.content, empty_line);
        assert_eq!(filtered.content, empty_line);
        assert_eq!(
            filtered.vault_store_id,
            StoreId::parse("store_SMypl8K0w9c")?
        );
        Ok(())
    }

    #[test]
    fn rows_of_one_kind_sort_by_title_ignoring_case() -> anyhow::Result<()> {
        let secrets = SectionScenario {
            page_need: SitePageNeed::OneTimeCode,
            vaults: vec![VaultFixture {
                store: "store_SMypl8K0w9a",
                vault_name: "bynull",
                device: "device-p",
                keyring: "Personal",
                items: vec![
                    ItemFixture {
                        kind: SiteSecretKind::Authenticator,
                        id: "secret_z0000000000",
                        title: "zeta",
                        account: "bynull",
                    },
                    ItemFixture {
                        kind: SiteSecretKind::Authenticator,
                        id: "secret_a0000000000",
                        title: "Alpha",
                        account: "bynull",
                    },
                ],
            }],
        }
        .only_section_secrets()?;
        assert_eq!(
            secrets,
            ["secret_a0000000000", "secret_z0000000000"].map(SecretId::from_vault_record)
        );
        Ok(())
    }

    #[test]
    fn same_host_logins_sort_by_account_ignoring_case() -> anyhow::Result<()> {
        let secrets = SectionScenario {
            page_need: SitePageNeed::Credentials,
            vaults: vec![VaultFixture {
                store: "store_SMypl8K0w9a",
                vault_name: "bynull",
                device: "device-p",
                keyring: "Personal",
                items: vec![
                    ItemFixture {
                        account: "zed",
                        ..ItemFixture::login("secret_zed00000000")
                    },
                    ItemFixture {
                        account: "bynull",
                        ..ItemFixture::login("secret_bynull00000")
                    },
                    ItemFixture {
                        account: "Alice",
                        ..ItemFixture::login("secret_alice000000")
                    },
                ],
            }],
        }
        .only_section_secrets()?;
        assert_eq!(
            secrets,
            [
                "secret_alice000000",
                "secret_bynull00000",
                "secret_zed00000000"
            ]
            .map(SecretId::from_vault_record)
        );
        Ok(())
    }
}
