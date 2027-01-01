//! Build-time catalog ownership and application composition, shared with the Rust code generator.

use serde::Serialize;
use serde::de::{Deserialize, Deserializer, Error as DeserializeError, MapAccess, Visitor};
use std::collections::{BTreeMap, BTreeSet};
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
    #[error("{}: {path}: missing Russian translation", .directory.display())]
    MissingRussian { directory: PathBuf, path: String },
    #[error("{}: {path}: missing English translation", .directory.display())]
    MissingEnglish { directory: PathBuf, path: String },
    #[error("{}: {path}: expected matching translation leaves or nonempty groups", .directory.display())]
    MismatchedShape { directory: PathBuf, path: String },
    #[error("{}: {path}: translation path already owned by another feature", .directory.display())]
    DuplicateOwner { directory: PathBuf, path: String },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Application {
    Complete,
    Simple,
    Sentinel,
    Extension,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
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

    const fn audience(self, application: Application) -> Audience {
        match application {
            Application::Complete => Audience::Included,
            Application::Simple | Application::Sentinel => match self {
                Self::BrowserExtension => Audience::Excluded,
                Self::Shared
                | Self::Errors
                | Self::VaultShell
                | Self::VaultAuth
                | Self::VaultContent
                | Self::ExtensionBridge
                | Self::VaultSecrets
                | Self::PasswordImport
                | Self::Login
                | Self::Keyrings
                | Self::Join
                | Self::Providers
                | Self::Settings => Audience::Included,
            },
            Application::Extension => match self {
                Self::Shared
                | Self::Errors
                | Self::VaultAuth
                | Self::ExtensionBridge
                | Self::VaultSecrets
                | Self::Login
                | Self::BrowserExtension => Audience::Included,
                Self::VaultShell
                | Self::VaultContent
                | Self::PasswordImport
                | Self::Keyrings
                | Self::Join
                | Self::Providers
                | Self::Settings => Audience::Excluded,
            },
        }
    }

    fn sources(self, root: &Path) -> SourceFiles {
        let directory = self.source_directory(root);
        SourceFiles {
            owner: self,
            english: directory.join("en.json"),
            russian: directory.join("ru.json"),
        }
    }

    fn source_directory(self, root: &Path) -> PathBuf {
        root.join(match self {
            Self::Shared => "nook-platform/nook-i18n/locales",
            Self::Errors => "nook-platform/nook-core/src/errors/locales",
            Self::VaultShell => "nook-web/nook-web-shared/src/vault-app/lib/app/locales",
            Self::VaultAuth => "nook-web/nook-web-shared/src/vault-app/lib/auth/locales",
            Self::VaultContent => "nook-web/nook-web-shared/src/vault-app/lib/content/locales",
            Self::ExtensionBridge => "nook-web/nook-web-shared/src/vault-app/lib/extension/locales",
            Self::VaultSecrets => "nook-web/nook-web-shared/src/vault-app/lib/vault/locales",
            Self::PasswordImport => {
                "nook-web/nook-web-shared/src/vault-app/lib/components/password-import/locales"
            }
            Self::Login => "nook-web/nook-web-shared/src/vault-app/lib/components/login/locales",
            Self::Keyrings => {
                "nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/locales"
            }
            Self::Join => "nook-web/nook-web-shared/src/vault-app/lib/components/join/locales",
            Self::Providers => {
                "nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/locales"
            }
            Self::Settings => {
                "nook-web/nook-web-shared/src/vault-app/lib/components/settings/locales"
            }
            Self::BrowserExtension => "nook-web/nook-web-extension/src/locales",
        })
    }
}

enum Audience {
    Included,
    Excluded,
}

struct SourceFiles {
    owner: Owner,
    english: PathBuf,
    russian: PathBuf,
}

impl SourceFiles {
    fn read(self) -> Result<SourcePair, CatalogError> {
        Ok(SourcePair {
            owner: self.owner,
            path: String::new(),
            english: SourceNode::read(&self.english)?,
            russian: SourceNode::read(&self.russian)?,
        })
    }
}

#[derive(Debug)]
enum SourceNode {
    Text(Message),
    Group(BTreeMap<String, Self>),
}

// Serde's derived map decoder would silently replace repeated keys. Check
// names and duplicates while MapAccess still exposes every source entry.
struct SourceVisitor;

impl<'de> Visitor<'de> for SourceVisitor {
    type Value = SourceNode;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a translation string or an object of named translations")
    }

    fn visit_str<E: DeserializeError>(self, value: &str) -> Result<Self::Value, E> {
        Ok(SourceNode::Text(Message(value.to_owned())))
    }

    fn visit_string<E: DeserializeError>(self, value: String) -> Result<Self::Value, E> {
        Ok(SourceNode::Text(Message(value)))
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

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Message(String);

impl Message {
    /// Encode a bootstrap message directly into the generated `TypeScript` literal.
    pub fn write_literal(&self, output: &mut String) {
        let Self(text) = self;
        output.push('\'');
        for character in text.chars() {
            match character {
                '\\' => output.push_str("\\\\"),
                '\'' => output.push_str("\\'"),
                '\n' => output.push_str("\\n"),
                '\r' => output.push_str("\\r"),
                other => output.push(other),
            }
        }
        output.push('\'');
    }
}

/// Two independently decoded documents belonging to a single source.
struct SourcePair {
    owner: Owner,
    path: String,
    english: SourceNode,
    russian: SourceNode,
}

/// A feature that passed the bilateral shape check. Its root is always a group.
struct Feature {
    owner: Owner,
    entries: BTreeMap<String, CatalogNode>,
}

enum CatalogNode {
    Group(BTreeMap<String, Self>),
    Message {
        owner: Owner,
        translations: Translations,
    },
}

impl TryFrom<SourcePair> for Feature {
    type Error = CatalogError;

    fn try_from(pair: SourcePair) -> Result<Self, Self::Error> {
        let owner = pair.owner;
        match CatalogNode::try_from(pair)? {
            CatalogNode::Group(entries) => Ok(Self { owner, entries }),
            CatalogNode::Message { .. } => Err(CatalogError::MismatchedShape {
                directory: owner.source_directory(Path::new("")),
                path: String::new(),
            }),
        }
    }
}

impl TryFrom<SourcePair> for CatalogNode {
    type Error = CatalogError;

    fn try_from(pair: SourcePair) -> Result<Self, Self::Error> {
        let SourcePair {
            owner,
            path,
            english,
            russian,
        } = pair;
        match (english, russian) {
            (SourceNode::Text(english), SourceNode::Text(russian)) => Ok(Self::Message {
                owner,
                translations: Translations { english, russian },
            }),
            (SourceNode::Group(english), SourceNode::Group(russian)) if !english.is_empty() => {
                GroupPair {
                    owner,
                    path,
                    english,
                    russian,
                }
                .join()
            }
            _ => Err(CatalogError::MismatchedShape {
                directory: owner.source_directory(Path::new("")),
                path,
            }),
        }
    }
}

struct GroupPair {
    owner: Owner,
    path: String,
    english: BTreeMap<String, SourceNode>,
    russian: BTreeMap<String, SourceNode>,
}

impl GroupPair {
    fn join(self) -> Result<CatalogNode, CatalogError> {
        let Self {
            owner,
            path,
            english,
            mut russian,
        } = self;
        let mut children = BTreeMap::new();
        for (name, value) in english {
            let next = CatalogPrefix(&path).child(&name);
            let translated = russian
                .remove(&name)
                .ok_or_else(|| CatalogError::MissingRussian {
                    directory: owner.source_directory(Path::new("")),
                    path: next.clone(),
                })?;
            let pair = SourcePair {
                owner,
                path: next,
                english: value,
                russian: translated,
            };
            children.insert(name, CatalogNode::try_from(pair)?);
        }
        if let Some(name) = russian.keys().next() {
            return Err(CatalogError::MissingEnglish {
                directory: owner.source_directory(Path::new("")),
                path: CatalogPrefix(&path).child(name),
            });
        }
        Ok(CatalogNode::Group(children))
    }
}

struct Insertion {
    owner: Owner,
    path: String,
    node: CatalogNode,
}

struct CatalogPrefix<'a>(&'a str);

impl CatalogPrefix<'_> {
    fn child(self, name: &str) -> String {
        match self {
            Self("") => name.to_owned(),
            Self(parent) => format!("{parent}.{name}"),
        }
    }
}

impl CatalogNode {
    fn merge(self, incoming: Insertion) -> Result<Self, CatalogError> {
        let Insertion { owner, path, node } = incoming;
        let (Self::Group(mut existing), Self::Group(incoming)) = (self, node) else {
            return Err(CatalogError::DuplicateOwner {
                directory: owner.source_directory(Path::new("")),
                path,
            });
        };
        for (name, node) in incoming {
            let merged = match existing.remove(&name) {
                Some(previous) => previous.merge(Insertion {
                    owner,
                    path: CatalogPrefix(&path).child(&name),
                    node,
                })?,
                None => node,
            };
            existing.insert(name, merged);
        }
        Ok(Self::Group(existing))
    }

    fn project(&self, selection: Selection) -> Projection<'_> {
        match self {
            Self::Message {
                owner,
                translations,
            } => match owner.audience(selection.application) {
                Audience::Excluded => Projection::Excluded,
                Audience::Included => {
                    Projection::Included(Entry::Message(translations.select(selection.locale)))
                }
            },
            Self::Group(children) => selection.project_group(children),
        }
    }
}

struct Translations {
    english: Message,
    russian: Message,
}

impl Translations {
    fn select(&self, locale: Locale) -> &Message {
        match locale {
            Locale::En => &self.english,
            Locale::Ru => &self.russian,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Selection {
    pub application: Application,
    pub locale: Locale,
}

impl Selection {
    fn project_group(self, children: &BTreeMap<String, CatalogNode>) -> Projection<'_> {
        let mut visible = BTreeMap::new();
        for (name, child) in children {
            if let Projection::Included(entry) = child.project(self) {
                visible.insert(name.as_str(), entry);
            }
        }
        match visible.len() {
            0 => Projection::Excluded,
            _ => Projection::Included(Entry::Group(visible)),
        }
    }
}

enum Projection<'a> {
    Included(Entry<'a>),
    Excluded,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Entry<'a> {
    Message(&'a Message),
    Group(BTreeMap<&'a str, Self>),
}

/// A locale projection can only contain text or nested translation groups.
#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Bundle<'a> {
    entries: BTreeMap<&'a str, Entry<'a>>,
}

pub enum Lookup<'a> {
    Missing,
    Message(&'a Message),
    Group(&'a BTreeMap<&'a str, Entry<'a>>),
}

impl Bundle<'_> {
    #[must_use]
    pub fn lookup(&self, path: &str) -> Lookup<'_> {
        let mut current = Lookup::Group(&self.entries);
        for part in path.split('.') {
            let Lookup::Group(group) = current else {
                return Lookup::Missing;
            };
            current = match group.get(part) {
                Some(Entry::Message(message)) => Lookup::Message(message),
                Some(Entry::Group(group)) => Lookup::Group(group),
                None => return Lookup::Missing,
            };
        }
        current
    }
}

#[derive(Default)]
struct Assembly {
    entries: BTreeMap<String, CatalogNode>,
}

impl Assembly {
    fn add(mut self, feature: Feature) -> Result<Self, CatalogError> {
        let Feature { owner, entries } = feature;
        for (name, node) in entries {
            let merged = match self.entries.remove(&name) {
                Some(previous) => previous.merge(Insertion {
                    owner,
                    path: name.clone(),
                    node,
                })?,
                None => node,
            };
            self.entries.insert(name, merged);
        }
        Ok(self)
    }
}

pub struct Catalogs {
    contents: Assembly,
}

impl Catalogs {
    /// Identical Rust identifiers for the checked-in keys and their message conversions.
    #[must_use]
    pub fn pascal_case(key: &str) -> String {
        key.split(|ch: char| !ch.is_ascii_alphanumeric())
            .filter_map(|word| {
                let mut chars = word.chars();
                let first = chars.next()?;
                Some(format!("{}{}", first.to_ascii_uppercase(), chars.as_str()))
            })
            .collect()
    }

    pub fn source_files(app_root: &Path) -> impl Iterator<Item = [PathBuf; 2]> + '_ {
        Owner::ALL.into_iter().map(move |owner| {
            let files = owner.sources(app_root);
            [files.english, files.russian]
        })
    }

    /// # Errors
    /// Rejects unreadable, malformed, asymmetric or multiply owned fragments.
    pub fn load(app_root: &Path) -> Result<Self, CatalogError> {
        let mut contents = Assembly::default();
        for owner in Owner::ALL {
            let pair = owner.sources(app_root).read()?;
            contents = contents.add(Feature::try_from(pair)?)?;
        }
        Ok(Self { contents })
    }

    #[must_use]
    pub fn compose(&self, selection: Selection) -> Bundle<'_> {
        let mut entries = BTreeMap::new();
        for (name, node) in &self.contents.entries {
            if let Projection::Included(entry) = node.project(selection) {
                entries.insert(name.as_str(), entry);
            }
        }
        Bundle { entries }
    }

    /// Dotted key names come directly from the checked bilingual tree.
    #[must_use]
    pub fn generated_paths(&self) -> BTreeSet<String> {
        let mut paths = BTreeSet::new();
        let mut pending: Vec<_> = self
            .contents
            .entries
            .iter()
            .map(|(key, node)| (key.clone(), node))
            .collect();
        while let Some((path, node)) = pending.pop() {
            let CatalogNode::Group(children) = node else {
                paths.insert(path);
                continue;
            };
            for (name, child) in children {
                pending.push((CatalogPrefix(&path).child(name), child));
            }
        }
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use std::path::Path;

    struct FixturePair<'a> {
        english: &'a str,
        russian: &'a str,
    }

    impl FixturePair<'_> {
        fn feature(self, owner: Owner) -> anyhow::Result<Feature> {
            Ok(Feature::try_from(SourcePair {
                owner,
                path: String::new(),
                english: serde_json::from_str(self.english)?,
                russian: serde_json::from_str(self.russian)?,
            })?)
        }
    }

    impl Catalogs {
        /// Assemble a browser fixture using the same parser and ownership checks.
        ///
        /// # Errors
        /// Rejects malformed or empty fixture data.
        pub fn extension_fixture(input: &str) -> anyhow::Result<Self> {
            let feature = FixturePair {
                english: input,
                russian: input,
            }
            .feature(Owner::BrowserExtension)?;
            Ok(Self {
                contents: Assembly::default().add(feature)?,
            })
        }
    }

    #[test]
    fn build_reads_bilingual_fragments_from_the_registered_feature_owners() -> anyhow::Result<()> {
        // The module is shared with the codegen tool, whose manifest is outside nook-app.
        let app_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .flat_map(|ancestor| [ancestor.to_owned(), ancestor.join("nook-app")])
            .find(|root| Owner::Shared.sources(root).english.is_file())
            .ok_or_else(|| io::Error::other("Nook application catalog root not found"))?;
        let catalogs = Catalogs::load(&app_root)?;
        for (locale, back, settings, popup) in [
            (Locale::En, "Back", "Settings", "Password fields"),
            (Locale::Ru, "Назад", "Настройки", "Поля пароля"),
        ] {
            for application in [
                Application::Complete,
                Application::Simple,
                Application::Sentinel,
                Application::Extension,
            ] {
                let document = serde_json::to_value(catalogs.compose(Selection {
                    application,
                    locale,
                }))?;
                assert_eq!(
                    document
                        .pointer("/common/back")
                        .and_then(serde_json::Value::as_str),
                    Some(back)
                );
                let vault = application != Application::Extension;
                let browser = matches!(application, Application::Complete | Application::Extension);
                assert_eq!(
                    document
                        .pointer("/settings/title")
                        .and_then(serde_json::Value::as_str),
                    vault.then_some(settings)
                );
                assert_eq!(
                    document
                        .pointer("/extension/popup/password_fields")
                        .and_then(serde_json::Value::as_str),
                    browser.then_some(popup)
                );
                assert_eq!(
                    document
                        .pointer("/extension/widget/open_vault")
                        .and_then(serde_json::Value::as_str)
                        .is_some(),
                    browser
                );
                assert_eq!(
                    document
                        .pointer("/vault_migration/title")
                        .and_then(serde_json::Value::as_str)
                        .is_some(),
                    vault
                );
                assert!(
                    document
                        .pointer("/extension/consent/title")
                        .and_then(serde_json::Value::as_str)
                        .is_some()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn owners_can_share_a_group_but_must_not_define_the_same_leaf() -> anyhow::Result<()> {
        let bridge = r#"{"extension":{"consent":"Consent"}}"#;
        let popup = r#"{"extension":{"popup":"Popup"}}"#;
        let pair = |source| FixturePair {
            english: source,
            russian: source,
        };
        let existing = Assembly::default()
            .add(pair(bridge).feature(Owner::ExtensionBridge)?)?
            .add(pair(popup).feature(Owner::BrowserExtension)?)?;
        assert!(matches!(
            existing.add(pair(bridge).feature(Owner::BrowserExtension)?),
            Err(CatalogError::DuplicateOwner {path,..}) if path == "extension.consent"
        ));
        Ok(())
    }

    #[test]
    fn asymmetric_locale_keys_report_the_missing_translation() {
        let english = r#"{"setup":{"title":"Title","next":"Next"}}"#;
        let russian = r#"{"setup":{"title":"Название"}}"#;
        let Err(error) = (FixturePair { english, russian }).feature(Owner::Login) else {
            panic!("missing translation must fail assembly");
        };
        assert!(
            error
                .to_string()
                .contains("setup.next: missing Russian translation")
        );
        let Err(error) = (FixturePair {
            english: russian,
            russian: english,
        })
        .feature(Owner::Login) else {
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
            FixturePair {
                english: r#""title""#,
                russian: r#""Заголовок""#
            }
            .feature(Owner::Login)
            .is_err()
        );
        assert!(
            FixturePair {
                english: "{}",
                russian: "{}"
            }
            .feature(Owner::Login)
            .is_err()
        );
        assert!(
            FixturePair {
                english: r#"{"id":{"title":"Text"}}"#,
                russian: r#"{"id":"Текст"}"#
            }
            .feature(Owner::Login)
            .is_err()
        );
    }
}
