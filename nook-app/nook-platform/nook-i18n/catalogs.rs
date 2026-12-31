//! Build-time catalog ownership and application composition, shared with the Rust code generator.

use serde::de::{Deserialize, Deserializer, Error as DeserializeError, MapAccess, Visitor};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("{}: {source}", .path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("{}: {source}", .path.display())]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{directory}: {path}: missing Russian translation")]
    MissingRussian {
        directory: &'static str,
        path: String,
    },
    #[error("{directory}: {path}: missing English translation")]
    MissingEnglish {
        directory: &'static str,
        path: String,
    },
    #[error("{directory}: {path}: expected matching translation leaves or nonempty groups")]
    MismatchedShape {
        directory: &'static str,
        path: String,
    },
    #[error("{directory}: {path}: translation path already owned by another feature")]
    DuplicateOwner {
        directory: &'static str,
        path: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Application {
    Complete,
    Simple,
    Sentinel,
    Extension,
}

#[derive(Clone, Copy, Debug)]
pub enum Locale {
    En,
    Ru,
}

#[derive(Clone, Copy)]
enum Owner {
    Shared,
    Errors,
    VaultShell,
    VaultAuth,
    VaultContent,
    ExtensionBridge,
    VaultSecrets,
    PasswordImport,
    Login,
    Keyrings,
    Join,
    Providers,
    Settings,
    BrowserExtension,
}

impl Owner {
    const ALL: [Self; 14] = [
        Self::Shared,
        Self::Errors,
        Self::VaultShell,
        Self::VaultAuth,
        Self::VaultContent,
        Self::ExtensionBridge,
        Self::VaultSecrets,
        Self::PasswordImport,
        Self::Login,
        Self::Keyrings,
        Self::Join,
        Self::Providers,
        Self::Settings,
        Self::BrowserExtension,
    ];

    const fn belongs_to(self, application: Application) -> bool {
        match application {
            Application::Complete => true,
            // Both vault entrypoints mount the shared vault-app. It presents the web side
            // of the extension handshake, but never renders the extension's own surfaces.
            Application::Simple | Application::Sentinel => !matches!(self, Self::BrowserExtension),
            Application::Extension => matches!(
                self,
                Self::Shared
                    | Self::Errors
                    | Self::VaultAuth
                    | Self::ExtensionBridge
                    | Self::VaultSecrets
                    | Self::Login
                    | Self::BrowserExtension
            ),
        }
    }
}

impl From<Owner> for &'static str {
    fn from(owner: Owner) -> Self {
        match owner {
            Owner::Shared => "nook-platform/nook-i18n/locales",
            Owner::Errors => "nook-platform/nook-core/src/errors/locales",
            Owner::VaultShell => "nook-web/nook-web-shared/src/vault-app/lib/app/locales",
            Owner::VaultAuth => "nook-web/nook-web-shared/src/vault-app/lib/auth/locales",
            Owner::VaultContent => "nook-web/nook-web-shared/src/vault-app/lib/content/locales",
            Owner::ExtensionBridge => {
                "nook-web/nook-web-shared/src/vault-app/lib/extension/locales"
            }
            Owner::VaultSecrets => "nook-web/nook-web-shared/src/vault-app/lib/vault/locales",
            Owner::PasswordImport => {
                "nook-web/nook-web-shared/src/vault-app/lib/components/password-import/locales"
            }
            Owner::Login => "nook-web/nook-web-shared/src/vault-app/lib/components/login/locales",
            Owner::Keyrings => {
                "nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/locales"
            }
            Owner::Join => "nook-web/nook-web-shared/src/vault-app/lib/components/join/locales",
            Owner::Providers => {
                "nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/locales"
            }
            Owner::Settings => {
                "nook-web/nook-web-shared/src/vault-app/lib/components/settings/locales"
            }
            Owner::BrowserExtension => "nook-web/nook-web-extension/src/locales",
        }
    }
}

impl From<Locale> for &'static str {
    fn from(locale: Locale) -> Self {
        match locale {
            Locale::En => "en",
            Locale::Ru => "ru",
        }
    }
}

impl Locale {
    fn path(self, root: &Path, owner: Owner) -> PathBuf {
        root.join(<&str>::from(owner))
            .join(format!("{}.json", <&str>::from(self)))
    }
}

#[derive(Debug)]
enum SourceNode {
    Text(String),
    Group(BTreeMap<String, Self>),
}

struct SourceVisitor;

impl<'de> Visitor<'de> for SourceVisitor {
    type Value = SourceNode;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a translation string or an object of named translations")
    }

    fn visit_str<E: DeserializeError>(self, value: &str) -> Result<Self::Value, E> {
        Ok(SourceNode::Text(value.to_owned()))
    }

    fn visit_string<E: DeserializeError>(self, value: String) -> Result<Self::Value, E> {
        Ok(SourceNode::Text(value))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
        let mut group = BTreeMap::new();
        while let Some((name, value)) = entries.next_entry::<String, SourceNode>()? {
            if name.is_empty() || name.contains('.') {
                return Err(A::Error::custom(format!(
                    "invalid catalog path segment {name:?}"
                )));
            }
            if group.contains_key(&name) {
                return Err(A::Error::custom(format!(
                    "duplicate translation key {name:?}"
                )));
            }
            group.insert(name, value);
        }
        Ok(SourceNode::Group(group))
    }
}

impl<'de> Deserialize<'de> for SourceNode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(SourceVisitor)
    }
}

impl SourceNode {
    fn read(path: &Path) -> Result<Self, CatalogError> {
        let bytes = fs::read(path).map_err(|source| CatalogError::Read {
            path: path.to_owned(),
            source,
        })?;
        serde_json::from_slice(&bytes).map_err(|source| CatalogError::Parse {
            path: path.to_owned(),
            source,
        })
    }
}

enum CatalogNode {
    Group(BTreeMap<String, Self>),
    Message {
        owner: Owner,
        en: String,
        ru: String,
    },
}

impl CatalogNode {
    fn pair(
        owner: Owner,
        path: &str,
        en: SourceNode,
        ru: SourceNode,
    ) -> Result<Self, CatalogError> {
        match (en, ru) {
            (SourceNode::Text(en), SourceNode::Text(ru)) if !path.is_empty() => {
                Ok(Self::Message { owner, en, ru })
            }
            (SourceNode::Group(en), SourceNode::Group(mut ru)) if !en.is_empty() => {
                let mut children = BTreeMap::new();
                for (name, value) in en {
                    let next = Self::child_path(path, &name);
                    let translated =
                        ru.remove(&name)
                            .ok_or_else(|| CatalogError::MissingRussian {
                                directory: owner.into(),
                                path: next.clone(),
                            })?;
                    children.insert(name, Self::pair(owner, &next, value, translated)?);
                }
                if let Some(name) = ru.keys().next() {
                    return Err(CatalogError::MissingEnglish {
                        directory: owner.into(),
                        path: Self::child_path(path, name),
                    });
                }
                Ok(Self::Group(children))
            }
            _ => Err(CatalogError::MismatchedShape {
                directory: owner.into(),
                path: path.to_owned(),
            }),
        }
    }

    fn child_path(parent: &str, name: &str) -> String {
        if parent.is_empty() {
            name.to_owned()
        } else {
            format!("{parent}.{name}")
        }
    }

    fn merge(self, owner: Owner, path: &str, other: Self) -> Result<Self, CatalogError> {
        match (self, other) {
            (Self::Group(mut existing), Self::Group(incoming)) => {
                for (name, node) in incoming {
                    let merged = if let Some(previous) = existing.remove(&name) {
                        previous.merge(owner, &Self::child_path(path, &name), node)?
                    } else {
                        node
                    };
                    existing.insert(name, merged);
                }
                Ok(Self::Group(existing))
            }
            _ => Err(CatalogError::DuplicateOwner {
                directory: owner.into(),
                path: path.to_owned(),
            }),
        }
    }

    fn project(&self, application: Application, locale: Locale) -> Option<Value> {
        match self {
            Self::Message { owner, en, ru } => owner.belongs_to(application).then(|| {
                Value::String(
                    match locale {
                        Locale::En => en,
                        Locale::Ru => ru,
                    }
                    .clone(),
                )
            }),
            Self::Group(children) => {
                let object: Map<String, Value> = children
                    .iter()
                    .filter_map(|(name, node)| {
                        node.project(application, locale)
                            .map(|value| (name.clone(), value))
                    })
                    .collect();
                (!object.is_empty()).then_some(Value::Object(object))
            }
        }
    }
}

pub struct Catalogs {
    root: CatalogNode,
}

impl Catalogs {
    pub fn source_files(app_root: &Path) -> impl Iterator<Item = [PathBuf; 2]> + '_ {
        Owner::ALL
            .into_iter()
            .map(move |owner| [Locale::En, Locale::Ru].map(|locale| locale.path(app_root, owner)))
    }

    pub fn load(app_root: &Path) -> Result<Self, CatalogError> {
        let mut root = CatalogNode::Group(BTreeMap::new());
        for (owner, [english, russian]) in Owner::ALL.into_iter().zip(Self::source_files(app_root))
        {
            let en = SourceNode::read(&english)?;
            let ru = SourceNode::read(&russian)?;
            root = root.merge(owner, "", CatalogNode::pair(owner, "", en, ru)?)?;
        }
        Ok(Self { root })
    }

    pub fn compose(&self, application: Application, locale: Locale) -> Value {
        self.root
            .project(application, locale)
            .unwrap_or_else(|| Value::Object(Map::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::{Application, CatalogNode, Catalogs, Locale, Owner, SourceNode};
    use serde_json::Value;
    use std::io;
    use std::path::Path;

    fn fragment(owner: Owner, en: &str, ru: &str) -> anyhow::Result<CatalogNode> {
        Ok(CatalogNode::pair(
            owner,
            "",
            serde_json::from_str(en)?,
            serde_json::from_str(ru)?,
        )?)
    }

    #[test]
    fn build_reads_bilingual_fragments_from_the_registered_feature_owners() -> anyhow::Result<()> {
        // The module is shared with the codegen tool, whose manifest is outside nook-app.
        let app_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .flat_map(|ancestor| [ancestor.to_owned(), ancestor.join("nook-app")])
            .find(|root| {
                root.join(<&str>::from(Owner::Shared))
                    .join("en.json")
                    .is_file()
            })
            .ok_or_else(|| io::Error::other("Nook application catalog root not found"))?;
        let catalogs = Catalogs::load(&app_root)?;
        for locale in [Locale::En, Locale::Ru] {
            let extension = catalogs.compose(Application::Extension, locale);
            let simple = catalogs.compose(Application::Simple, locale);
            assert!(extension.pointer("/extension/widget/open_vault").is_some());
            assert!(simple.pointer("/extension/widget/open_vault").is_none());
            assert!(simple.pointer("/extension/consent/title").is_some());
            assert!(simple.pointer("/vault_migration/title").is_some());
            assert!(extension.pointer("/vault_migration/title").is_none());
        }
        Ok(())
    }

    #[test]
    fn per_application_catalogs_include_their_features_in_both_languages() -> anyhow::Result<()> {
        let shared = fragment(
            Owner::Shared,
            r#"{"common":{"back":"Back"}}"#,
            r#"{"common":{"back":"Назад"}}"#,
        )?;
        let extension = fragment(
            Owner::BrowserExtension,
            r#"{"extension":{"popup":"Popup"}}"#,
            r#"{"extension":{"popup":"Расширение"}}"#,
        )?;
        let vault = fragment(
            Owner::Settings,
            r#"{"settings":{"idle":"Lock"}}"#,
            r#"{"settings":{"idle":"Заблокировать"}}"#,
        )?;
        let catalogs = Catalogs {
            root: shared
                .merge(Owner::BrowserExtension, "", extension)?
                .merge(Owner::Settings, "", vault)?,
        };
        for (locale, back, popup, idle) in [
            (Locale::En, "Back", "Popup", "Lock"),
            (Locale::Ru, "Назад", "Расширение", "Заблокировать"),
        ] {
            for app in [Application::Simple, Application::Sentinel] {
                let assembled = catalogs.compose(app, locale);
                assert_eq!(
                    assembled.pointer("/common/back").and_then(Value::as_str),
                    Some(back)
                );
                assert_eq!(
                    assembled.pointer("/settings/idle").and_then(Value::as_str),
                    Some(idle)
                );
                assert!(assembled.get("extension").is_none());
            }
            let assembled = catalogs.compose(Application::Extension, locale);
            assert_eq!(
                assembled
                    .pointer("/extension/popup")
                    .and_then(Value::as_str),
                Some(popup)
            );
            assert!(assembled.get("settings").is_none());
            let complete = catalogs.compose(Application::Complete, locale);
            assert!(complete.pointer("/extension/popup").is_some());
            assert!(complete.pointer("/settings/idle").is_some());
        }
        Ok(())
    }

    #[test]
    fn owners_can_share_a_group_but_must_not_define_the_same_leaf() -> anyhow::Result<()> {
        let bridge = r#"{"extension":{"consent":"Consent"}}"#;
        let popup = r#"{"extension":{"popup":"Popup"}}"#;
        let existing = fragment(Owner::ExtensionBridge, bridge, bridge)?.merge(
            Owner::BrowserExtension,
            "",
            fragment(Owner::BrowserExtension, popup, popup)?,
        )?;
        let Err(error) = existing.merge(
            Owner::BrowserExtension,
            "",
            fragment(Owner::BrowserExtension, bridge, bridge)?,
        ) else {
            return Err(io::Error::other("duplicate leaf was accepted").into());
        };
        assert!(error.to_string().contains("extension.consent"));
        Ok(())
    }

    #[test]
    fn asymmetric_locale_keys_report_the_missing_translation() {
        let english = r#"{"setup":{"title":"Title","next":"Next"}}"#;
        let russian = r#"{"setup":{"title":"Название"}}"#;
        let Err(error) = fragment(Owner::Login, english, russian) else {
            panic!("missing translation must fail assembly");
        };
        assert!(
            error
                .to_string()
                .contains("setup.next: missing Russian translation")
        );
        let Err(error) = fragment(Owner::Login, russian, english) else {
            panic!("extra translation must fail assembly");
        };
        assert!(
            error
                .to_string()
                .contains("setup.next: missing English translation")
        );
    }

    #[test]
    fn invalid_catalog_shapes_cannot_shadow_other_paths() {
        for source in [
            r#"{"key":"first","key":"second"}"#,
            r#"{"bad.key":"ambiguous"}"#,
            r#"{"key":7}"#,
        ] {
            assert!(
                serde_json::from_str::<SourceNode>(source).is_err(),
                "{source}"
            );
        }
        assert!(
            fragment(
                Owner::Login,
                r#"{"id":{"title":"Text"}}"#,
                r#"{"id":"Текст"}"#
            )
            .is_err()
        );
    }
}
