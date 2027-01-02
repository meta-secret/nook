use super::svelte_fragments::SvelteDocument;
use super::{DiscriminantSource, DiscriminantTraversal, TypeScriptApplicationState};
use crate::ScanError;
use crate::Violation;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use tree_sitter::{Parser, Tree};

#[derive(Clone, Copy)]
pub(super) enum StateRule {
    Expression(ExpressionRule),
    MutableVoid,
    GenericOptional,
}

/// Only these checks also apply to expressions in Svelte markup.
#[derive(Clone, Copy)]
pub(super) enum ExpressionRule {
    Undefined,
    Null,
    RawDiscriminant,
}

pub(super) struct AuthoredFile<'a> {
    path: &'a Path,
    text: String,
}

pub(super) struct CheckedFile<'a> {
    path: &'a Path,
    lines: Vec<usize>,
}

impl<'a> AuthoredFile<'a> {
    pub(super) fn read(path: &'a Path) -> io::Result<Self> {
        let text = fs::read_to_string(path)?;
        Ok(Self { path, text })
    }

    pub(super) fn check(self, rule: StateRule) -> io::Result<CheckedFile<'a>> {
        let lines = match self.path.extension() {
            Some(extension) if extension == "svelte" => {
                SvelteDocument::try_from(self.text.as_str())?.check(rule)?
            }
            _ => ParsedScript::try_from(ScriptFragment::from(self.text.as_str()))?
                .check(ScriptCheck::Script(rule)),
        };
        Ok(CheckedFile {
            path: self.path,
            lines,
        })
    }
}

impl CheckedFile<'_> {
    pub(super) fn violations(self, root: &Path) -> impl Iterator<Item = Violation> + use<> {
        let path = self
            .path
            .strip_prefix(root)
            .unwrap_or(self.path)
            .to_path_buf();
        self.lines.into_iter().map(move |line| Violation {
            path: path.clone(),
            line,
        })
    }
}

pub(super) struct ScriptFragment<'a> {
    pub(super) source: &'a str,
    pub(super) first_line: usize,
}

impl<'a> From<&'a str> for ScriptFragment<'a> {
    fn from(source: &'a str) -> Self {
        Self {
            source,
            first_line: 1,
        }
    }
}

pub(super) struct ParsedScript<'a> {
    fragment: ScriptFragment<'a>,
    tree: Tree,
}

impl<'a> TryFrom<ScriptFragment<'a>> for ParsedScript<'a> {
    type Error = io::Error;

    fn try_from(fragment: ScriptFragment<'a>) -> io::Result<Self> {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .map_err(ScanError::Language)?;
        let tree = parser
            .parse(fragment.source, None)
            .ok_or(io::ErrorKind::InvalidData)?;
        Ok(Self { fragment, tree })
    }
}

pub(super) enum ScriptCheck {
    Script(StateRule),
    Template(ExpressionRule),
}

impl ParsedScript<'_> {
    pub(super) fn check(self, check: ScriptCheck) -> Vec<usize> {
        let ScriptFragment { source, first_line } = self.fragment;
        let node = self.tree.root_node();
        let mut lines = Vec::new();
        match check {
            ScriptCheck::Script(StateRule::MutableVoid) => {
                TypeScriptApplicationState::collect_mutable_void_nodes(
                    node, source, first_line, &mut lines,
                )
            }
            ScriptCheck::Script(StateRule::GenericOptional) => {
                TypeScriptApplicationState::collect_generic_optional_state_nodes(
                    node, source, first_line, &mut lines,
                )
            }
            ScriptCheck::Script(StateRule::Expression(ExpressionRule::Null))
            | ScriptCheck::Template(ExpressionRule::Null) => {
                TypeScriptApplicationState::collect_null_nodes(node, first_line, &mut lines)
            }
            ScriptCheck::Script(StateRule::Expression(ExpressionRule::Undefined))
            | ScriptCheck::Template(ExpressionRule::Undefined) => {
                TypeScriptApplicationState::collect_undefined_nodes(
                    node, source, first_line, &mut lines,
                )
            }
            ScriptCheck::Script(StateRule::Expression(ExpressionRule::RawDiscriminant)) => {
                let mut values = HashMap::new();
                TypeScriptApplicationState::collect_enum_string_values(node, source, &mut values);
                TypeScriptApplicationState::collect_raw_string_discriminant_nodes(
                    DiscriminantTraversal {
                        node,
                        source,
                        first_line,
                        catalog: &DiscriminantSource::Script(values),
                        lines: &mut lines,
                    },
                );
            }
            ScriptCheck::Template(ExpressionRule::RawDiscriminant) => {
                TypeScriptApplicationState::collect_raw_string_discriminant_nodes(
                    DiscriminantTraversal {
                        node,
                        source,
                        first_line,
                        catalog: &DiscriminantSource::Template,
                        lines: &mut lines,
                    },
                );
            }
        }
        lines.sort_unstable();
        lines.dedup();
        lines
    }
}
