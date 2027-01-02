use super::language_dispatch::{
    ExpressionRule, ParsedScript, ScriptCheck, ScriptFragment, StateRule,
};
use crate::ScanError;
use std::io;
use tree_sitter::{Node, Parser, Tree};

pub(super) struct SvelteDocument<'a> {
    source: &'a str,
    tree: Tree,
}

impl<'a> TryFrom<&'a str> for SvelteDocument<'a> {
    type Error = io::Error;

    fn try_from(source: &'a str) -> io::Result<Self> {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_svelte_next::LANGUAGE.into())
            .map_err(ScanError::Language)?;
        let tree = parser
            .parse(source, None)
            .ok_or(io::ErrorKind::InvalidData)?;
        Ok(Self { source, tree })
    }
}

impl SvelteDocument<'_> {
    pub(super) fn check(self, rule: StateRule) -> io::Result<Vec<usize>> {
        let mut lines = SvelteScan {
            source: self.source,
            rule,
            lines: Vec::new(),
        }
        .visit(self.tree.root_node())?
        .lines;
        lines.sort_unstable();
        lines.dedup();
        Ok(lines)
    }
}

struct SvelteScan<'a> {
    source: &'a str,
    rule: StateRule,
    lines: Vec<usize>,
}

impl SvelteScan<'_> {
    fn visit(mut self, node: Node<'_>) -> io::Result<Self> {
        let check = match node.kind() {
            "raw_text"
                if node
                    .parent()
                    .is_some_and(|parent| parent.kind() == "script_element") =>
            {
                ScriptCheck::Script(self.rule)
            }
            "svelte_raw_text" => match self.rule {
                StateRule::Expression(rule) => ScriptCheck::Template(rule),
                StateRule::MutableVoid | StateRule::GenericOptional => return Ok(self),
            },
            _ if node.child_count() == 0
                && matches!(self.rule, StateRule::Expression(ExpressionRule::Undefined))
                && node
                    .utf8_text(self.source.as_bytes())
                    .is_ok_and(|text| text == "undefined") =>
            {
                self.lines.push(node.start_position().row + 1);
                return Ok(self);
            }
            _ => {
                let mut cursor = node.walk();
                for child in node.children(&mut cursor) {
                    self = self.visit(child)?;
                }
                return Ok(self);
            }
        };
        let source = node
            .utf8_text(self.source.as_bytes())
            .map_err(ScanError::ScriptText)?;
        let parsed = ParsedScript::try_from(ScriptFragment {
            source,
            first_line: node.start_position().row + 1,
        })?;
        self.lines.extend(parsed.check(check));
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::{ExpressionRule, StateRule, SvelteDocument};
    use std::io;

    #[test]
    fn reports_script_and_template_nullish_operators() -> io::Result<()> {
        let source = r#"
<script lang="ts">
  const selected = value ?? fallback
  state.value ??= fallback
</script>
<p>{value ?? fallback}</p>
<button onclick={() => (state.value ??= fallback)}>Update</button>
<p>Documentation about ?? and ??= stays prose.</p>
"#;

        assert_eq!(
            SvelteDocument::try_from(source)?
                .check(StateRule::Expression(ExpressionRule::Undefined))?,
            vec![3, 4, 6, 7]
        );
        Ok(())
    }
    #[test]
    fn reports_raw_discriminants_in_template_expressions() -> io::Result<()> {
        let source = r#"
<script lang="ts">
  enum SessionKind { Open = 'open' }
  const state = { kind: SessionKind.Open }
</script>
<button class:active={state.kind === 'open'}>
  {state.kind === 'open' ? 'Close' : 'Open'}
</button>
"#;

        assert_eq!(
            SvelteDocument::try_from(source)?
                .check(StateRule::Expression(ExpressionRule::RawDiscriminant))?,
            vec![6, 7]
        );
        Ok(())
    }

    #[test]
    fn reports_bare_variant_comparisons() -> io::Result<()> {
        let source = r#"
<script lang="ts">
  enum DialogVariant { NeedsRequest = 'needs_request' }
  const variant = DialogVariant.NeedsRequest
</script>
{#if variant === 'needs_request'}
  <button>Join</button>
{/if}
"#;

        assert_eq!(
            SvelteDocument::try_from(source)?
                .check(StateRule::Expression(ExpressionRule::RawDiscriminant))?,
            vec![6]
        );
        Ok(())
    }
}
