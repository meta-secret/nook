use crate::wasm_module_sources::inputs::{CheckedScript, ModuleReadFailure, ScriptInput};
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::str;
use tree_sitter::Node;

/// Component scripts and module scripts have separate bindings but share the
/// original file's byte and line coordinates. Project resolution happens later.
pub(super) struct SvelteScripts {
    pub(super) instance: CheckedScript,
    pub(super) module: CheckedScript,
}

impl TryFrom<&Path> for SvelteScripts {
    type Error = ModuleReadFailure;
    fn try_from(path: &Path) -> Result<Self, Self::Error> {
        let source = fs::read_to_string(path).map_err(|source| ModuleReadFailure::SourceRead {
            path: path.to_path_buf(),
            source,
        })?;
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_svelte_next::LANGUAGE.into())
            .map_err(|source| ModuleReadFailure::Language {
                path: path.to_path_buf(),
                source,
            })?;
        let tree =
            parser
                .parse(&source, None)
                .ok_or_else(|| ModuleReadFailure::ParseUnavailable {
                    path: path.to_path_buf(),
                })?;
        let Projection {
            instance, module, ..
        } = Projection::from(source.as_str()).collect(tree.root_node())?;
        Ok(Self {
            instance: instance.admit(path)?,
            module: module.admit(path)?,
        })
    }
}

enum ScriptContext {
    Instance,
    Module,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Composite(Vec<u8>);

struct Projection<'a> {
    source: &'a str,
    instance: Composite,
    module: Composite,
}

struct SourceRange<'a> {
    source: &'a str,
    range: Range<usize>,
}

impl<'a> From<&'a str> for Projection<'a> {
    fn from(source: &'a str) -> Self {
        let blank = Composite(
            source
                .bytes()
                .map(|byte| match byte {
                    b'\n' => byte,
                    _ => b' ',
                })
                .collect(),
        );
        Self {
            source,
            instance: blank.clone(),
            module: blank,
        }
    }
}

impl Composite {
    fn admit(self, path: &Path) -> Result<CheckedScript, ModuleReadFailure> {
        let Self(bytes) = self;
        CheckedScript::try_from(ScriptInput {
            path,
            source: str::from_utf8(&bytes)?,
        })
    }

    fn copy(mut self, input: SourceRange<'_>) -> Result<Self, ModuleReadFailure> {
        let SourceRange { source, range } = input;
        let value = source
            .get(range.clone())
            .ok_or(ModuleReadFailure::InvalidProjection)?;
        let destination = self
            .0
            .get_mut(range)
            .ok_or(ModuleReadFailure::InvalidProjection)?;
        destination.copy_from_slice(value.as_bytes());
        Ok(self)
    }

    fn const_tag(mut self, tag: SourceRange<'_>) -> Result<Self, ModuleReadFailure> {
        let SourceRange { source, range } = tag;
        let start = range
            .start
            .checked_add("{@const".len())
            .ok_or(ModuleReadFailure::InvalidProjection)?;
        let end = range
            .end
            .checked_sub(1)
            .ok_or(ModuleReadFailure::InvalidProjection)?;
        self = self.copy(SourceRange {
            source,
            range: start..end,
        })?;
        let terminator = self
            .0
            .get_mut(end)
            .ok_or(ModuleReadFailure::InvalidProjection)?;
        *terminator = b';';
        Ok(self)
    }

    fn block(mut self, block: BlockScope<'_>) -> Result<Self, ModuleReadFailure> {
        let BlockScope { range, binding } = block;
        let declaration = match binding.as_bytes().first() {
            Some(b'{' | b'[') => format!("{{let {binding}=0;"),
            Some(_) => format!("{{let {binding};"),
            None => return Ok(self),
        };
        let end = range
            .start
            .checked_add(declaration.len())
            .ok_or(ModuleReadFailure::InvalidProjection)?;
        match end {
            // Incomplete block headers may not have room for a synthesized declaration.
            end if end >= range.end => return Ok(self),
            _ => {}
        }
        let destination = self
            .0
            .get_mut(range.start..end)
            .ok_or(ModuleReadFailure::InvalidProjection)?;
        destination.copy_from_slice(declaration.as_bytes());
        let closing = range
            .end
            .checked_sub(1)
            .ok_or(ModuleReadFailure::InvalidProjection)?;
        *self
            .0
            .get_mut(closing)
            .ok_or(ModuleReadFailure::InvalidProjection)? = b'}';
        Ok(self)
    }
}

struct BlockScope<'a> {
    range: Range<usize>,
    binding: &'a str,
}

impl Projection<'_> {
    fn collect(mut self, node: Node<'_>) -> Result<Self, ModuleReadFailure> {
        let span = SourceRange {
            source: self.source,
            range: node.byte_range(),
        };
        match node.kind() {
            "raw_text" => return self.script(node),
            "const_tag" => {
                self.instance = self.instance.const_tag(span)?;
                return Ok(self);
            }
            "expression" => {
                self.instance = self.instance.copy(span)?;
                return Ok(self);
            }
            "each_statement" | "snippet_statement" | "then_block" | "catch_block" => {
                self = self.scope(node)?
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self = self.collect(child)?;
        }
        Ok(self)
    }

    fn script(mut self, node: Node<'_>) -> Result<Self, ModuleReadFailure> {
        let Some(script) = node
            .parent()
            .filter(|parent| parent.kind() == "script_element")
        else {
            return Ok(self);
        };
        let body = SourceRange {
            source: self.source,
            range: node.byte_range(),
        };
        match self.script_context(script)? {
            ScriptContext::Module => self.module = self.module.copy(body)?,
            ScriptContext::Instance => self.instance = self.instance.copy(body)?,
        }
        Ok(self)
    }

    fn script_context(&self, script: Node<'_>) -> Result<ScriptContext, ModuleReadFailure> {
        let mut cursor = script.walk();
        let tag = script
            .named_children(&mut cursor)
            .find(|child| child.kind() == "start_tag")
            .ok_or(ModuleReadFailure::InvalidProjection)?;
        let mut cursor = tag.walk();
        let attributes = tag
            .named_children(&mut cursor)
            .filter(|child| child.kind() == "attribute");
        for attribute in attributes {
            let text = attribute.utf8_text(self.source.as_bytes())?;
            match text.split_once('=') {
                None if text.trim() == "module" => return Ok(ScriptContext::Module),
                Some((name, value))
                    if name.trim() == "context"
                        && matches!(value.trim(), "module" | "\"module\"" | "'module'") =>
                {
                    return Ok(ScriptContext::Module);
                }
                _ => {}
            }
        }
        Ok(ScriptContext::Instance)
    }

    fn scope(mut self, node: Node<'_>) -> Result<Self, ModuleReadFailure> {
        let text = node.utf8_text(self.source.as_bytes())?;
        let Some((header, _)) = text.split_once('}') else {
            return Ok(self);
        };
        let binding = match node.kind() {
            "each_statement" => header.split_once(" as ").map(|(_, value)| value),
            "snippet_statement" => header
                .split_once('(')
                .and_then(|(_, value)| value.split_once(')').map(|(params, _)| params)),
            "then_block" | "catch_block" => header.split_once(' ').map(|(_, value)| value),
            _ => None,
        };
        if let Some(binding) = binding {
            self.instance = self.instance.block(BlockScope {
                range: node.byte_range(),
                binding: binding.trim(),
            })?;
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::{Composite, ModuleReadFailure, SourceRange};

    #[test]
    fn checked_source_ranges_preserve_unicode_and_reject_truncation() -> anyhow::Result<()> {
        let source = "🔐vault";
        let complete = Composite(vec![b' '; source.len()]).copy(SourceRange {
            source,
            range: 0..source.len(),
        })?;
        assert_eq!(complete, Composite(source.as_bytes().to_vec()));
        let truncated = Composite(vec![b' '; source.len() - 1]);
        assert!(matches!(
            truncated.copy(SourceRange {
                source,
                range: 0..source.len()
            }),
            Err(ModuleReadFailure::InvalidProjection)
        ));
        Ok(())
    }
}
