//! Chrome loads named messages from _locales before a content script needs WASM.
use crate::catalogs::{Bundle, Entry, Lookup, Message};
use crate::render::{HEADER, pascal_case};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ExtensionError {
    #[error("missing extension.{0} message group")]
    MissingGroup(&'static str),
    #[error("extension.{section}.{key} must be a message")]
    InvalidMessage { section: &'static str, key: String },
    #[error("invalid Chrome message key {0}")]
    InvalidKey(String),
    #[error("invalid Chrome message identifier {0}")]
    InvalidIdentifier(String),
    #[error("duplicate Chrome message identifier {0}")]
    DuplicateIdentifier(String),
    #[error("missing extension.setup.status_locked message")]
    MissingLockedMessage,
    #[error("cannot encode Chrome messages: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("cannot format browser message keys: {0}")]
    Format(#[from] std::fmt::Error),
}

const SECTIONS: [(&str, &str); 3] = [
    ("widget", "widget"),
    ("passkey", "passkey"),
    ("personal_picker", "personalPicker"),
];

struct ChromeField<'a> {
    prefix: &'static str,
    key: &'a str,
}

#[derive(Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
struct ChromeName(String);

impl TryFrom<ChromeField<'_>> for ChromeName {
    type Error = ExtensionError;

    fn try_from(field: ChromeField<'_>) -> Result<Self, Self::Error> {
        let ChromeField { prefix, key } = field;
        let mut name = prefix.to_owned();
        for word in key.split('_') {
            let mut chars = word.chars();
            let first = chars
                .next()
                .ok_or_else(|| ExtensionError::InvalidKey(key.to_owned()))?;
            name.push(first.to_ascii_uppercase());
            name.push_str(chars.as_str());
        }
        if !name.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err(ExtensionError::InvalidIdentifier(name));
        }
        Ok(Self(name))
    }
}

impl ChromeName {
    fn write_binding(&self, source: &mut String) -> std::fmt::Result {
        use std::fmt::Write;
        let Self(name) = self;
        writeln!(source, "  {}: '{name}',", pascal_case(name))
    }

    fn duplicate(self) -> ExtensionError {
        let Self(name) = self;
        ExtensionError::DuplicateIdentifier(name)
    }
}

#[derive(Serialize)]
struct ChromeMessage<'a> {
    message: &'a Message,
}

/// Chrome and the browser API must be emitted from the same validated names.
pub(crate) struct ChromeMessages<'a> {
    entries: BTreeMap<ChromeName, ChromeMessage<'a>>,
}

impl<'a> TryFrom<&'a Bundle<'_>> for ChromeMessages<'a> {
    type Error = ExtensionError;

    fn try_from(catalog: &'a Bundle<'_>) -> Result<Self, Self::Error> {
        let mut messages = BTreeMap::new();
        for (section, prefix) in SECTIONS {
            let Lookup::Group(branch) = catalog.lookup(&format!("extension.{section}")) else {
                return Err(ExtensionError::MissingGroup(section));
            };
            for (&key, value) in branch {
                let Entry::Message(message) = value else {
                    return Err(ExtensionError::InvalidMessage {
                        section,
                        key: key.to_owned(),
                    });
                };
                let name = ChromeName::try_from(ChromeField { prefix, key })?;
                if messages.contains_key(&name) {
                    return Err(name.duplicate());
                }
                messages.insert(name, ChromeMessage { message });
            }
        }
        // The widget's public Chrome identifier predates the shared setup message.
        let Lookup::Message(message) = catalog.lookup("extension.setup.status_locked") else {
            return Err(ExtensionError::MissingLockedMessage);
        };
        if messages
            .insert(
                ChromeName("widgetVaultLocked".into()),
                ChromeMessage { message },
            )
            .is_some()
        {
            return Err(ExtensionError::DuplicateIdentifier(
                "widgetVaultLocked".to_owned(),
            ));
        }
        Ok(Self { entries: messages })
    }
}

impl ChromeMessages<'_> {
    pub(crate) fn chrome_messages(&self) -> Result<String, ExtensionError> {
        Ok(serde_json::to_string_pretty(&self.entries)? + "\n")
    }

    pub(crate) fn browser_message_keys(&self) -> Result<String, ExtensionError> {
        let mut source = format!("{HEADER}\nexport const BROWSER_MESSAGE_KEYS = {{\n");
        for name in self.entries.keys() {
            name.write_binding(&mut source)?;
        }
        source.push_str("} as const\n\nexport type BrowserMessageKey =\n  (typeof BROWSER_MESSAGE_KEYS)[keyof typeof BROWSER_MESSAGE_KEYS]\n");
        Ok(source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogs::{Application, Catalogs, Locale, Selection};
    use serde_json::{Value, json};

    const EXTENSION: Selection = Selection {
        application: Application::Extension,
        locale: Locale::En,
    };

    #[test]
    fn chrome_and_typescript_share_native_names_and_preserve_substitutions() -> anyhow::Result<()> {
        let catalog = json!({"extension": {
            "widget": {"saved_login": "Сохранён логин $1"}, "personal_picker":{"no_results":"Пусто"},
            "passkey":{"save_title": "Save for $1?"}, "setup":{"status_locked":"Locked"}
        }});
        let catalogs = Catalogs::extension_fixture(&catalog.to_string())?;
        let bundle = catalogs.compose(EXTENSION);
        let messages = ChromeMessages::try_from(&bundle)?;
        let actual: Value = serde_json::from_str(&messages.chrome_messages()?)?;
        assert_eq!(
            actual,
            json!({
                "widgetSavedLogin": {"message":"Сохранён логин $1"},
                "personalPickerNoResults": {"message":"Пусто"},
                "passkeySaveTitle": {"message":"Save for $1?"},
                "widgetVaultLocked": {"message":"Locked"}
            })
        );
        let bindings = messages.browser_message_keys()?;
        assert!(bindings.contains("PasskeySaveTitle: 'passkeySaveTitle'"));
        Ok(())
    }

    #[test]
    fn conflicting_names_are_rejected_instead_of_replacing_shipped_messages() -> anyhow::Result<()>
    {
        let catalog = json!({"extension": {
            "widget":{"vault_locked":"conflict"}, "personal_picker":{"empty":"Empty"}, "passkey":{"save":"Save"},
            "setup":{"status_locked":"locked"}
        }});
        let catalogs = Catalogs::extension_fixture(&catalog.to_string())?;
        let bundle = catalogs.compose(EXTENSION);
        assert!(matches!(
            ChromeMessages::try_from(&bundle),
            Err(ExtensionError::DuplicateIdentifier(name)) if name == "widgetVaultLocked"
        ));
        Ok(())
    }
}
