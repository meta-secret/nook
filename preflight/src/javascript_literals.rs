use crate::javascript_scopes::ScopedBinding;
use crate::typescript_runtime::TypeScriptRuntimeNode;
use std::str::Utf8Error;
pub struct JavaScriptLiteral<'scan> {
    pub node: tree_sitter::Node<'scan>,
    pub source: &'scan str,
}
use std::str::Chars;

impl JavaScriptLiteral<'_> {
    /// Parse a source span as a static string, rejecting interpolation before decoding escapes.
    pub(super) fn decode_static_literal(self) -> Result<String, JavaScriptLiteralFailure> {
        let Self { node, source } = self;
        match node.kind() {
            "template_string" if self.contains_template_substitution() => {
                return Err(JavaScriptLiteralFailure::DynamicTemplate);
            }
            _ => {}
        }
        let literal = node.utf8_text(source.as_bytes())?;
        let delimiter = match literal.chars().next() {
            Some('"') if literal.ends_with('"') && !Self::has_javascript_escape(literal) => {
                return Ok(serde_json::from_str(literal)?);
            }
            Some('"') if literal.ends_with('"') => '"',
            Some(quote @ ('\'' | '`')) if literal.ends_with(quote) => quote,
            _ => return Err(JavaScriptLiteralFailure::InvalidDelimiter),
        };
        let inner = literal
            .strip_prefix(delimiter)
            .and_then(|value| value.strip_suffix(delimiter))
            .ok_or(JavaScriptLiteralFailure::InvalidDelimiter)?;
        JavaScriptLiteral::decode_javascript_escapes(inner)
    }
}

impl JavaScriptLiteral<'_> {
    pub(super) fn semantic_javascript_name(self) -> Result<String, JavaScriptLiteralFailure> {
        let Self { node, source } = self;
        let text = node.utf8_text(source.as_bytes())?;
        if matches!(node.kind(), "string" | "template_string") {
            self.decode_static_literal()
        } else {
            JavaScriptLiteral::decode_javascript_escapes(text)
        }
    }
}

impl JavaScriptLiteral<'_> {
    pub(super) fn callable_expression_name(self) -> Result<String, JavaScriptLiteralFailure> {
        let Self { node, source } = self;
        let property = match node.kind() {
            "identifier" => node,
            "member_expression" => node
                .child_by_field_name("property")
                .ok_or(JavaScriptLiteralFailure::MissingCallableName)?,
            "subscript_expression" => node
                .child_by_field_name("index")
                .ok_or(JavaScriptLiteralFailure::MissingCallableName)?,
            _ => return Err(JavaScriptLiteralFailure::UnsupportedCallable),
        };
        (JavaScriptLiteral {
            node: property,
            source,
        })
        .semantic_javascript_name()
    }
}

impl JavaScriptLiteral<'_> {
    fn contains_template_substitution(&self) -> bool {
        let node = self.node;
        let mut cursor = node.walk();
        node.named_children(&mut cursor)
            .any(|child| child.kind() == "template_substitution")
    }
}

impl JavaScriptLiteral<'_> {
    // A tree may be searched many times and stop at the first matching alias.
    // Validate its static reference tokens before an unrelated match can win.
    pub(super) fn check_static_references(self) -> Result<(), JavaScriptLiteralFailure> {
        let node = self.node;
        let source = self.source;
        if self.is_escaped_reference_name() {
            self.semantic_javascript_name()?;
            return Ok(());
        }
        if matches!(node.kind(), "string" | "template_string")
            && !node.is_missing()
            && self.is_reference_token()
            && !self.contains_template_substitution()
        {
            match self.decode_static_literal() {
                Ok(_) => return Ok(()),
                Err(JavaScriptLiteralFailure::InvalidDelimiter) if node.has_error() => {
                    return Ok(());
                }
                Err(error) => return Err(error),
            }
        }
        if node.named_child_count() == 0 {
            return Ok(());
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            Self {
                node: child,
                source,
            }
            .check_static_references()?;
        }
        Ok(())
    }

    fn is_escaped_reference_name(&self) -> bool {
        let node = self.node;
        if !matches!(
            node.kind(),
            "identifier"
                | "property_identifier"
                | "private_property_identifier"
                | "shorthand_property_identifier"
                | "shorthand_property_identifier_pattern"
                | "type_identifier"
        ) || !self
            .source
            .get(node.byte_range())
            .is_some_and(|name| name.contains('\\'))
        {
            return false;
        }
        // Observe the same runtime binding as the alias collector, including
        // assignments through parentheses and TypeScript assertions.
        let mut parent = node.parent();
        while let Some(wrapper) = parent.filter(|host| host.runtime_expression().id() == node.id())
        {
            parent = wrapper.parent();
        }
        let Some(parent) = parent else {
            return false;
        };
        match parent.kind() {
            "required_parameter" | "optional_parameter" => {
                parent.child_by_field_name("value").is_some()
            }
            "assignment_pattern" | "object_assignment_pattern" => parent
                .child_by_field_name("left")
                .is_some_and(|left| left.runtime_expression().id() == node.id()),
            "import_clause"
            | "namespace_import"
            | "import_specifier"
            | "import_require_clause"
            | "export_specifier"
            | "export_statement"
            | "variable_declarator"
            | "assignment_expression"
            | "augmented_assignment_expression"
            | "member_expression"
            | "subscript_expression"
            | "call_expression"
            | "new_expression"
            | "function_declaration"
            | "function_expression"
            | "generator_function_declaration"
            | "generator_function"
            | "class_declaration"
            | "public_field_definition"
            | "pair"
            | "pair_pattern"
            | "object"
            | "object_pattern"
            | "array_pattern" => true,
            _ => false,
        }
    }

    fn is_reference_token(&self) -> bool {
        let Some(parent) = self.node.parent() else {
            return false;
        };
        match parent.kind() {
            "import_statement" | "export_statement" | "import_require_clause" => parent
                .child_by_field_name("source")
                .is_some_and(|module| module.id() == self.node.id()),
            "import_specifier" | "export_specifier" => true,
            "pair" | "pair_pattern" => parent
                .child_by_field_name("key")
                .is_some_and(|key| key.id() == self.node.id()),
            "subscript_expression" => parent
                .child_by_field_name("index")
                .is_some_and(|index| index.id() == self.node.id()),
            "arguments" => {
                let Some(function) = parent
                    .parent()
                    .and_then(|call| call.child_by_field_name("function"))
                else {
                    return false;
                };
                function.kind() == "import"
                    || (self.source.get(function.byte_range()) == Some("require")
                        && ScopedBinding::root_binding_is_visible(function, "require", self.source))
            }
            _ => false,
        }
    }

    // Decide which grammar applies before decoding. JSON-compatible strings
    // retain serde_json's Unicode handling and original decoder diagnostics.
    fn has_javascript_escape(literal: &str) -> bool {
        let mut chars = literal.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                continue;
            }
            match chars.next() {
                Some('u') if chars.clone().next() == Some('{') => return true,
                Some('u' | '"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't') | None => {}
                Some(_) => return true,
            }
        }
        false
    }

    fn decode_javascript_escapes(source: &str) -> Result<String, JavaScriptLiteralFailure> {
        let mut decoded = String::with_capacity(source.len());
        let mut chars = source.chars();
        while let Some(character) = chars.next() {
            if character != '\\' {
                decoded.push(character);
                continue;
            }
            let escape = chars
                .next()
                .ok_or(JavaScriptLiteralFailure::TruncatedEscape)?;
            match escape {
                '\'' => decoded.push('\''),
                '"' => decoded.push('"'),
                '`' => decoded.push('`'),
                '\\' => decoded.push('\\'),
                'b' => decoded.push('\u{0008}'),
                'f' => decoded.push('\u{000c}'),
                'n' => decoded.push('\n'),
                'r' => decoded.push('\r'),
                't' => decoded.push('\t'),
                'v' => decoded.push('\u{000b}'),
                '0' => decoded.push('\0'),
                'x' => decoded.push(
                    char::from_u32(Self::decode_fixed_hex(&mut chars, 2)?)
                        .ok_or(JavaScriptLiteralFailure::InvalidCodePoint)?,
                ),
                'u' => decoded.push(JavaScriptLiteral::decode_unicode_escape(&mut chars)?),
                '\n' => {}
                '\r' => {
                    if chars.clone().next() == Some('\n') {
                        chars.next();
                    }
                }
                other => decoded.push(other),
            }
        }
        Ok(decoded)
    }
}

impl JavaScriptLiteral<'_> {
    fn decode_unicode_escape(chars: &mut Chars<'_>) -> Result<char, JavaScriptLiteralFailure> {
        if chars.clone().next() == Some('{') {
            chars.next();
            let mut value = 0_u32;
            let mut digits = 0;
            loop {
                let character = chars
                    .next()
                    .ok_or(JavaScriptLiteralFailure::TruncatedEscape)?;
                if character == '}' {
                    if digits == 0 {
                        return Err(JavaScriptLiteralFailure::InvalidEscape);
                    }
                    return char::from_u32(value).ok_or(JavaScriptLiteralFailure::InvalidCodePoint);
                }
                value = value
                    .checked_mul(16)
                    .ok_or(JavaScriptLiteralFailure::InvalidCodePoint)?
                    .checked_add(
                        character
                            .to_digit(16)
                            .ok_or(JavaScriptLiteralFailure::InvalidEscape)?,
                    )
                    .ok_or(JavaScriptLiteralFailure::InvalidCodePoint)?;
                digits += 1;
            }
        }
        let first = Self::decode_fixed_hex(chars, 4)?;
        if !(0xd800..=0xdbff).contains(&first) {
            return char::from_u32(first).ok_or(JavaScriptLiteralFailure::InvalidCodePoint);
        }
        if chars.next() != Some('\\') || chars.next() != Some('u') {
            return Err(JavaScriptLiteralFailure::InvalidCodePoint);
        }
        let second = Self::decode_fixed_hex(chars, 4)?;
        if !(0xdc00..=0xdfff).contains(&second) {
            return Err(JavaScriptLiteralFailure::InvalidCodePoint);
        }
        let scalar = 0x1_0000 + ((first - 0xd800) << 10) + second - 0xdc00;
        char::from_u32(scalar).ok_or(JavaScriptLiteralFailure::InvalidCodePoint)
    }
}

impl JavaScriptLiteral<'_> {
    fn decode_fixed_hex(
        chars: &mut Chars<'_>,
        digits: usize,
    ) -> Result<u32, JavaScriptLiteralFailure> {
        let mut value = 0_u32;
        for _ in 0..digits {
            value = value
                .checked_mul(16)
                .ok_or(JavaScriptLiteralFailure::InvalidCodePoint)?
                .checked_add(
                    chars
                        .next()
                        .ok_or(JavaScriptLiteralFailure::TruncatedEscape)?
                        .to_digit(16)
                        .ok_or(JavaScriptLiteralFailure::InvalidEscape)?,
                )
                .ok_or(JavaScriptLiteralFailure::InvalidCodePoint)?;
        }
        Ok(value)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum JavaScriptLiteralFailure {
    #[error("template contains a dynamic substitution")]
    DynamicTemplate,
    #[error("invalid UTF-8 source span")]
    InvalidSource(#[from] Utf8Error),
    #[error("invalid string delimiter")]
    InvalidDelimiter,
    #[error("invalid escape")]
    InvalidEscape,
    #[error("invalid double-quoted literal")]
    QuotedLiteral(#[from] serde_json::Error),
    #[error("truncated escape")]
    TruncatedEscape,
    #[error("invalid Unicode code point")]
    InvalidCodePoint,
    #[error("missing callable name")]
    MissingCallableName,
    #[error("unsupported callable expression")]
    UnsupportedCallable,
}

#[cfg(test)]
mod tests {
    use super::{JavaScriptLiteral, JavaScriptLiteralFailure};
    use anyhow::Context;

    #[test]
    fn static_literals_decode_escapes_and_reject_template_expressions() -> anyhow::Result<()> {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())?;
        let source =
            r#""a\u002db"; 'c\x2dd'; `e-f`; "a\x2d\uD83D\uDD10"; "\uD83D\uDD10"; `g-${name}`;"#;
        let tree = parser.parse(source, None).context("literal source")?;
        let mut cursor = tree.walk();
        let mut statements = tree.root_node().named_children(&mut cursor);
        for expected in ["a-b", "c-d", "e-f", "a-🔐", "🔐"] {
            let expression = statements.next().context("static expression")?;
            let node = expression.named_child(0).context("static literal")?;
            assert_eq!(
                JavaScriptLiteral { node, source }.decode_static_literal()?,
                expected
            );
        }
        let expression = statements.next().context("dynamic expression")?;
        let node = expression.named_child(0).context("dynamic literal")?;
        assert!(matches!(
            JavaScriptLiteral { node, source }.decode_static_literal(),
            Err(JavaScriptLiteralFailure::DynamicTemplate)
        ));
        Ok(())
    }

    #[test]
    fn unicode_and_truncated_escapes_keep_their_distinct_admission_results()
    -> Result<(), JavaScriptLiteralFailure> {
        assert_eq!(
            JavaScriptLiteral::decode_javascript_escapes("vault-🔐")?,
            "vault-🔐"
        );
        assert!(matches!(
            JavaScriptLiteral::decode_javascript_escapes("vault-\\u12"),
            Err(JavaScriptLiteralFailure::TruncatedEscape)
        ));
        Ok(())
    }
}
