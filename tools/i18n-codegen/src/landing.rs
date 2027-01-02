//! Prepare browser rendering data at build time. Markup refers to the same
//! stable keys as the feature-owned English and Russian source catalogs.
mod catalog;
#[path = "../../../nook-app/nook-platform/nook-i18n/src/locale_option.rs"]
mod locale_option;
use crate::catalogs::{Catalogs, Locale};
use crate::render::{HEADER, Output, typescript_string};
use catalog::Messages;
use locale_option::LocaleOption;
use regex::Regex;
use serde::{
    Deserialize, Serialize,
    de::value::{Error as DecodeError, StrDeserializer},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fmt::Write,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

#[derive(Debug, thiserror::Error)]
pub(crate) enum LandingError {
    #[error("unclosed landing placeholder")]
    UnclosedPlaceholder,
    #[error("invalid landing placeholder in {0}")]
    InvalidPlaceholder(String),
    #[error("stray closing brace in {0}")]
    StrayClosingBrace(String),
    #[error("invalid landing placeholder: {0}")]
    UnknownPlaceholder(#[source] DecodeError),
    #[error("invalid landing attribute: {0}")]
    UnknownAttribute(#[source] DecodeError),
    #[error("cannot read landing catalog {}: {source}", .path.display())]
    ReadCatalog { path: PathBuf, source: io::Error },
    #[error("invalid landing catalog {}: {source}", .path.display())]
    InvalidCatalog {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("English and Russian landing keys differ")]
    LocaleMismatch,
    #[error("duplicate landing key variant {0}")]
    DuplicateVariant(String),
    #[error("unexpected landing placeholders for {0}")]
    UnexpectedPlaceholders(String),
    #[error("cannot read landing markup: {0}")]
    ReadMarkup(#[source] io::Error),
    #[error("cannot compile landing marker: {0}")]
    Marker(#[from] regex::Error),
    #[error("unknown landing markup key {0}")]
    UnknownMarkupKey(String),
    #[error("missing landing label {0}")]
    MissingLabel(&'static str),
    #[error("cannot format landing keys: {0}")]
    Format(#[from] std::fmt::Error),
    #[error("cannot encode landing views: {0}")]
    EncodeViews(#[source] serde_json::Error),
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SelectorError {
    #[error("could not run {} --version (expected {expected}): {source}", .tool.display())]
    Probe {
        tool: PathBuf,
        expected: &'static str,
        source: io::Error,
    },
    #[error("pre-engine generation requires {expected}; {} --version returned {status}\nstdout: {stdout}\nstderr: {stderr}", .tool.display())]
    VersionMismatch {
        tool: PathBuf,
        expected: &'static str,
        status: ExitStatus,
        stdout: String,
        stderr: String,
    },
    #[error("could not create pre-engine workspace: {0}")]
    Workspace(#[source] io::Error),
    #[error("could not start pre-engine Rust compiler: {0}")]
    StartCompiler(#[source] io::Error),
    #[error("could not compile pre-engine Rust: {status}\n{stderr}")]
    Compile { status: ExitStatus, stderr: String },
    #[error("could not start wasm2js: {0}")]
    StartEmitter(#[source] io::Error),
    #[error("could not emit pre-engine JS: {status}\n{stderr}")]
    Emit { status: ExitStatus, stderr: String },
    #[error("invalid pre-engine JavaScript output: {0}")]
    Javascript(#[from] std::string::FromUtf8Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum RenderAttribute {
    #[serde(rename = "data-i18n")]
    Text,
    #[serde(rename = "data-i18n-html")]
    Html,
    #[serde(rename = "data-i18n-aria-label")]
    AriaLabel,
    #[serde(rename = "data-i18n-detail")]
    Detail,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
struct LandingText(String);

#[derive(Serialize, Deserialize)]
struct RenderTarget {
    attribute: RenderAttribute,
    selector: String,
    text: LandingText,
}

#[derive(Serialize, Deserialize)]
struct LandingView {
    labels: BTreeMap<String, LandingText>,
    targets: Vec<RenderTarget>,
}

const APP: &str = "nook-app/nook-web/nook-web-app";
const SELECTOR_JS: &str = "nook-app/nook-web/nook-web-shared/src/generated/pre-engine.js";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Placeholder {
    Channel,
    Count,
    Detail,
    Term,
    Version,
}

struct LandingLabel {
    key: &'static str,
    placeholders: &'static [Placeholder],
}

impl LandingLabel {
    const fn plain(key: &'static str) -> Self {
        Self {
            key,
            placeholders: &[],
        }
    }

    const ALL: &'static [Self] = &[
        Self::plain("meta.title"),
        Self::plain("meta.description"),
        Self::plain("extension.unavailable"),
        Self::plain("extension.loading"),
        Self::plain("extension.add_store"),
        Self::plain("extension.download_zip"),
        Self {
            key: "extension.install_status",
            placeholders: &[Placeholder::Channel, Placeholder::Version],
        },
        Self::plain("github.link_label"),
        Self {
            key: "github.stars_accessible",
            placeholders: &[Placeholder::Count],
        },
        Self::plain("theme.switch_dark"),
        Self::plain("theme.switch_light"),
        Self {
            key: "crypto.term_detail",
            placeholders: &[Placeholder::Detail, Placeholder::Term],
        },
    ];
}

fn placeholders(template: &str) -> Result<BTreeSet<Placeholder>, LandingError> {
    let mut names = BTreeSet::new();
    let mut text = template;
    while let Some((prefix, tail)) = text.split_once('{') {
        let (name, rest) = tail
            .split_once('}')
            .ok_or(LandingError::UnclosedPlaceholder)?;
        if prefix.contains('}') {
            return Err(LandingError::InvalidPlaceholder(template.to_owned()));
        }
        names.insert(
            Placeholder::deserialize(StrDeserializer::<DecodeError>::new(name))
                .map_err(LandingError::UnknownPlaceholder)?,
        );
        text = rest;
    }
    if text.contains('}') {
        return Err(LandingError::StrayClosingBrace(template.to_owned()));
    }
    Ok(names)
}

struct LandingSources {
    english: Messages,
    russian: Messages,
}

impl LandingSources {
    fn read(landing: &Path) -> Result<Self, LandingError> {
        let read = |locale: Locale| {
            let path = landing.join("locales").join(match locale {
                Locale::En => "en.json",
                Locale::Ru => "ru.json",
            });
            let bytes = fs::read(&path).map_err(|source| LandingError::ReadCatalog {
                path: path.clone(),
                source,
            })?;
            catalog::read(&bytes).map_err(|source| LandingError::InvalidCatalog { path, source })
        };
        Ok(Self {
            english: read(Locale::En)?,
            russian: read(Locale::Ru)?,
        })
    }
}

struct LandingMessage {
    identifier: String,
    english: LandingText,
    russian: LandingText,
}

struct LandingCandidate<'a> {
    key: &'a str,
    identifier: String,
    english: String,
    russian: String,
}

impl TryFrom<LandingCandidate<'_>> for LandingMessage {
    type Error = LandingError;

    fn try_from(candidate: LandingCandidate<'_>) -> Result<Self, Self::Error> {
        let LandingCandidate {
            key,
            identifier,
            english,
            russian,
        } = candidate;
        let expected = LandingLabel::ALL
            .iter()
            .find(|label| label.key == key)
            .map(|label| label.placeholders)
            .unwrap_or_default();
        for message in [&english, &russian] {
            if !placeholders(message)?
                .into_iter()
                .eq(expected.iter().copied())
            {
                return Err(LandingError::UnexpectedPlaceholders(key.to_owned()));
            }
        }
        Ok(Self {
            identifier,
            english: LandingText(english),
            russian: LandingText(russian),
        })
    }
}

impl LandingMessage {
    fn translated(&self, locale: Locale) -> &LandingText {
        match locale {
            Locale::En => &self.english,
            Locale::Ru => &self.russian,
        }
    }
}

/// A key has one unambiguous identifier, both translations and the required
/// placeholders. Markup is bound only after the entire catalog passes.
pub(super) struct LandingCatalog {
    messages: BTreeMap<String, LandingMessage>,
}

impl TryFrom<LandingSources> for LandingCatalog {
    type Error = LandingError;

    fn try_from(sources: LandingSources) -> Result<Self, Self::Error> {
        let LandingSources {
            english,
            mut russian,
        } = sources;
        if !english.keys().eq(russian.keys()) {
            return Err(LandingError::LocaleMismatch);
        }
        let mut variants = BTreeSet::new();
        let mut messages = BTreeMap::new();
        for (key, text) in english {
            let identifier = Catalogs::pascal_case(&key);
            if !variants.insert(identifier.clone()) {
                return Err(LandingError::DuplicateVariant(identifier));
            }
            let translated = russian.remove(&key).ok_or(LandingError::LocaleMismatch)?;
            let message = LandingMessage::try_from(LandingCandidate {
                key: &key,
                identifier,
                english: text,
                russian: translated,
            })?;
            messages.insert(key, message);
        }
        Ok(Self { messages })
    }
}

struct MarkupTarget<'a> {
    attribute: RenderAttribute,
    selector: String,
    message: &'a LandingMessage,
}

impl LandingCatalog {
    fn targets(&self, markup: &str) -> Result<Vec<MarkupTarget<'_>>, LandingError> {
        let marker = Regex::new(r#"\b(data-i18n(?:-html|-aria-label|-detail)?)="([^"]+)""#)?;
        let paths = marker
            .captures_iter(markup)
            .map(|capture| (capture[1].to_owned(), capture[2].to_owned()))
            .collect::<BTreeSet<_>>();
        let mut targets = Vec::new();
        for (attribute, key) in paths {
            let message = self
                .messages
                .get(&key)
                .ok_or_else(|| LandingError::UnknownMarkupKey(key.clone()))?;
            targets.push(MarkupTarget {
                attribute: RenderAttribute::deserialize(StrDeserializer::<DecodeError>::new(
                    &attribute,
                ))
                .map_err(LandingError::UnknownAttribute)?,
                selector: format!("[{attribute}=\"{key}\"]"),
                message,
            });
        }
        Ok(targets)
    }

    fn render(&self, app: &Path) -> Result<Vec<Output>, LandingError> {
        let landing = app.join("src/landing");
        let mut keys = format!("{HEADER}\nexport const LANDING_MESSAGE_KEYS = {{\n");
        for (key, message) in &self.messages {
            writeln!(
                keys,
                "  {}: {},",
                message.identifier,
                typescript_string(key)
            )?;
        }
        keys.push_str("} as const\n\nexport type LandingMessageKey =\n  (typeof LANDING_MESSAGE_KEYS)[keyof typeof LANDING_MESSAGE_KEYS]\n");

        keys.push_str("\nexport const LANDING_LOCALE_OPTIONS = [\n");
        for option in [LocaleOption::ENGLISH, LocaleOption::RUSSIAN] {
            writeln!(
                keys,
                "  {{ code: {}, name: {}, label: {} }},",
                typescript_string(option.code),
                typescript_string(option.autonym),
                typescript_string(&option.code.to_ascii_uppercase()),
            )?;
        }
        keys.push_str("] as const\n");

        let markup =
            fs::read_to_string(app.join("index.html")).map_err(LandingError::ReadMarkup)?;
        let targets = self.targets(&markup)?;
        let mut views = BTreeMap::new();
        for locale in [Locale::En, Locale::Ru] {
            let rendered = targets
                .iter()
                .map(|target| RenderTarget {
                    attribute: target.attribute,
                    selector: target.selector.clone(),
                    text: target.message.translated(locale).clone(),
                })
                .collect();
            let mut labels = BTreeMap::new();
            for label in LandingLabel::ALL {
                let key = label.key;
                let message = self
                    .messages
                    .get(key)
                    .ok_or(LandingError::MissingLabel(key))?;
                labels.insert(
                    message.identifier.clone(),
                    message.translated(locale).clone(),
                );
            }
            views.insert(
                locale,
                LandingView {
                    labels,
                    targets: rendered,
                },
            );
        }
        let views = format!(
            "{}\n",
            serde_json::to_string_pretty(&views).map_err(LandingError::EncodeViews)?
        );
        Ok(vec![
            Output {
                path: landing.join("generated-message-keys.ts"),
                content: keys,
            },
            Output {
                path: landing.join("generated-views.json"),
                content: views,
            },
        ])
    }
}

impl LandingCatalog {
    pub(super) fn outputs(root: &Path) -> Result<Vec<Output>, LandingError> {
        let app = root.join(APP);
        let sources = LandingSources::read(&app.join("src/landing"))?;
        LandingCatalog::try_from(sources)?.render(&app)
    }
}

struct ToolVersion<'a> {
    tool: &'a OsStr,
    expected: &'static str,
}

impl ToolVersion<'_> {
    fn require(self) -> Result<(), SelectorError> {
        let Self { tool, expected } = self;
        let output = Command::new(tool)
            .arg("--version")
            .output()
            .map_err(|source| SelectorError::Probe {
                tool: PathBuf::from(tool),
                expected,
                source,
            })?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        if output.status.success()
            && stdout
                .strip_prefix(expected)
                .is_some_and(|rest| rest.starts_with(' '))
        {
            return Ok(());
        }
        Err(SelectorError::VersionMismatch {
            tool: PathBuf::from(tool),
            expected,
            status: output.status,
            stdout: stdout.trim_end().to_owned(),
            stderr: String::from_utf8_lossy(&output.stderr)
                .trim_end()
                .to_owned(),
        })
    }
}

pub(super) struct Selector;

impl Selector {
    /// Compile just the startup ABI into JavaScript, a checked-in output available
    /// even when the browser cannot instantiate or download the primary WASM engine.
    pub(super) fn compile(root: &Path) -> Result<Output, SelectorError> {
        let temp = tempfile::tempdir().map_err(SelectorError::Workspace)?;
        let wasm = temp.path().join("pre_engine.wasm");
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        ToolVersion {
            tool: OsStr::new("wasm2js"),
            expected: "wasm2js version 131",
        }
        .require()?;
        ToolVersion {
            tool: &rustc,
            expected: "rustc 1.97.0",
        }
        .require()?;
        let output = Command::new(rustc)
            .current_dir(root)
            .args([
                "--target",
                "wasm32-unknown-unknown",
                "--edition=2024",
                "--crate-type=cdylib",
                "-Copt-level=z",
                "-Cpanic=abort",
                "-Clto=fat",
                "-Clink-arg=-s",
                "-Clink-arg=-zstack-size=16384",
                "tools/i18n-codegen/src/landing/pre_engine.rs",
                "-o",
            ])
            .arg(&wasm)
            .output()
            .map_err(SelectorError::StartCompiler)?;
        if !output.status.success() {
            return Err(SelectorError::Compile {
                status: output.status,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        let output = Command::new("wasm2js")
            .arg(wasm)
            .args(["--enable-bulk-memory", "-Oz", "--emscripten"])
            .output()
            .map_err(SelectorError::StartEmitter)?;
        if !output.status.success() {
            return Err(SelectorError::Emit {
                status: output.status,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        let javascript = String::from_utf8(output.stdout)?;
        let body = javascript
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n");
        let module = format!(
            "{HEADER}\n// Compiled from landing/pre_engine.rs with Rust 1.97.0 and Binaryen 131.\n{body}\nexport {{ instantiate }}\nexport const BrowserLocale = {{ English: 'en', Russian: 'ru' }}\nexport const browserLocales = [BrowserLocale.English, BrowserLocale.Russian]\n"
        );
        Ok(Output {
            path: root.join(SELECTOR_JS),
            content: module,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    #[test]
    fn version_mismatch_reports_tool_output_and_status() -> anyhow::Result<()> {
        let cargo = OsStr::new(env!("CARGO"));
        let version = ToolVersion {
            tool: cargo,
            expected: "cargo 0.0.0",
        };
        let error = match version.require() {
            Err(error @ SelectorError::VersionMismatch { .. }) => error,
            Err(other) => return Err(other.into()),
            Ok(()) => anyhow::bail!("expected a mismatched cargo version"),
        };
        let diagnostic = error.to_string();
        assert!(diagnostic.contains("requires cargo 0.0.0"));
        assert!(diagnostic.contains("--version returned"));
        assert!(diagnostic.contains("stdout: cargo "));
        assert!(diagnostic.contains("stderr:"));
        Ok(())
    }

    fn fixture(
        locale: &Messages,
        russian: &Messages,
        html: &str,
    ) -> anyhow::Result<tempfile::TempDir> {
        let root = tempfile::tempdir()?;
        let app = root.path().join(APP);
        let locales = app.join("src/landing/locales");
        fs::create_dir_all(&locales)?;
        for (name, data) in [("en", locale), ("ru", russian)] {
            fs::write(
                locales.join(format!("{name}.json")),
                serde_json::to_vec(data)?,
            )?;
        }
        fs::write(app.join("index.html"), html)?;
        Ok(root)
    }

    fn messages() -> Messages {
        let mut messages: Messages = LandingLabel::ALL
            .iter()
            .map(|label| (label.key.to_owned(), label.key.to_owned()))
            .collect();
        for (key, template) in [
            ("extension.install_status", "{channel} · {version}"),
            ("github.stars_accessible", "{count}"),
            ("crypto.term_detail", "{term}: {detail}"),
        ] {
            messages.insert(key.to_owned(), template.to_owned());
        }
        messages
    }

    #[test]
    fn duplicate_and_invalid_source_keys_are_rejected() {
        for source in [
            r#"{"hero.title":"a","hero.title":"b"}"#,
            r#"{"hero..title":"a"}"#,
            r#"{"hero.title":""}"#,
            r#"{"hero.title":true}"#,
            r#"{"hero.title":"value"}true"#,
        ] {
            assert!(catalog::read(source.as_bytes()).is_err(), "{source}");
        }
    }

    #[test]
    fn language_gaps_and_variant_name_collisions_fail_generation() -> anyhow::Result<()> {
        let en = messages();
        let mut ru = en.clone();
        ru.remove("meta.title");
        assert!(matches!(
            LandingCatalog::outputs(fixture(&en, &ru, "")?.path()),
            Err(LandingError::LocaleMismatch)
        ));
        let mut colliding = en;
        colliding.insert("meta_title".to_owned(), "duplicate variant".to_owned());
        assert!(matches!(
            LandingCatalog::outputs(fixture(&colliding, &colliding, "")?.path()),
            Err(LandingError::DuplicateVariant(name)) if name == "MetaTitle"
        ));
        Ok(())
    }

    #[test]
    fn placeholder_diagnostics_distinguish_syntax_from_unknown_names() {
        assert!(matches!(
            placeholders("{version"),
            Err(LandingError::UnclosedPlaceholder)
        ));
        assert!(matches!(
            placeholders("{Version}"),
            Err(LandingError::UnknownPlaceholder(_))
        ));
        assert!(matches!(
            placeholders("{channel}} {version}"),
            Err(LandingError::InvalidPlaceholder(_))
        ));
        assert!(matches!(
            placeholders("{version}}"),
            Err(LandingError::StrayClosingBrace(_))
        ));
    }

    #[test]
    fn malformed_or_inconsistent_format_placeholders_fail_generation() -> anyhow::Result<()> {
        let en = messages();
        let mut ru = en.clone();
        ru.insert(
            "extension.install_status".to_owned(),
            "{channel}".to_owned(),
        );
        assert!(matches!(
            LandingCatalog::outputs(fixture(&en, &ru, "")?.path()),
            Err(LandingError::UnexpectedPlaceholders(key)) if key=="extension.install_status"
        ));
        Ok(())
    }

    #[test]
    fn renders_each_known_markup_target_and_rejects_unknown_paths() -> anyhow::Result<()> {
        let en = messages();
        let mut ru = en.clone();
        ru.insert("meta.title".to_owned(), "Русский заголовок".to_owned());
        let root = fixture(&en, &ru, r#"<h1 data-i18n="meta.title"></h1>"#)?;
        let generated = LandingCatalog::outputs(root.path())?;
        let views = generated
            .iter()
            .find(|output| output.path.ends_with("generated-views.json"))
            .context("missing generated views")?;
        let views: BTreeMap<String, LandingView> = serde_json::from_str(&views.content)?;
        assert_eq!(views["ru"].targets[0].attribute, RenderAttribute::Text);
        assert_eq!(
            views["ru"].targets[0].text,
            LandingText("Русский заголовок".to_owned())
        );
        assert_eq!(
            views["ru"].targets[0].selector,
            r#"[data-i18n="meta.title"]"#
        );
        let missing = fixture(&en, &ru, r#"<h1 data-i18n="missing.key"></h1>"#)?;
        assert!(matches!(
            LandingCatalog::outputs(missing.path()),
            Err(LandingError::UnknownMarkupKey(key)) if key == "missing.key"
        ));
        Ok(())
    }

    #[test]
    fn target_attributes_retain_their_html_spelling() -> serde_json::Result<()> {
        for (attribute, expected) in [
            (RenderAttribute::Text, "data-i18n"),
            (RenderAttribute::Html, "data-i18n-html"),
            (RenderAttribute::AriaLabel, "data-i18n-aria-label"),
            (RenderAttribute::Detail, "data-i18n-detail"),
        ] {
            let wire = serde_json::to_string(&attribute)?;
            assert_eq!(wire, serde_json::to_string(expected)?);
            assert_eq!(serde_json::from_str::<RenderAttribute>(&wire)?, attribute);
        }
        Ok(())
    }
}
