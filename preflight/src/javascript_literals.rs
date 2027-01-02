use crate::javascript_references::{ModuleSpecifier, ReferenceName};
use std::str::{Chars, Utf8Error};

pub struct JavaScriptLiteral<'scan> {
    pub node: tree_sitter::Node<'scan>,
    pub source: &'scan str,
}

/// Only the decoder owns the text. Each grammar role admits it into its own key.
#[derive(Debug, Eq, PartialEq)]
enum LiteralValue {
    Static(String),
    Dynamic,
    Incomplete,
}

pub(super) enum ModuleArgument {
    Static(ModuleSpecifier),
    Dynamic,
    Incomplete,
}

impl TryFrom<JavaScriptLiteral<'_>> for ModuleArgument {
    type Error = JavaScriptLiteralFailure;
    fn try_from(token: JavaScriptLiteral<'_>) -> Result<Self, Self::Error> {
        Ok(match LiteralValue::try_from(token)? {
            LiteralValue::Static(text) => Self::Static(text.into()),
            LiteralValue::Dynamic => Self::Dynamic,
            LiteralValue::Incomplete => Self::Incomplete,
        })
    }
}

impl TryFrom<JavaScriptLiteral<'_>> for ReferenceName {
    type Error = JavaScriptLiteralFailure;
    fn try_from(token: JavaScriptLiteral<'_>) -> Result<Self, Self::Error> {
        let JavaScriptLiteral { node, source } = token;
        match node.kind() {
            "identifier"
            | "property_identifier"
            | "private_property_identifier"
            | "shorthand_property_identifier"
            | "shorthand_property_identifier_pattern"
            | "type_identifier"
            | "this" => {
                let text = match node.is_missing() {
                    true => return Ok(Self::Incomplete),
                    false => node.utf8_text(source.as_bytes())?,
                };
                Ok(Self::Static(
                    JavaScriptLiteral::decode_javascript_escapes(text)?.into(),
                ))
            }
            "string" | "template_string" => token.quoted_name(),
            _ => Ok(Self::Unsupported),
        }
    }
}

impl TryFrom<JavaScriptLiteral<'_>> for LiteralValue {
    type Error = JavaScriptLiteralFailure;
    fn try_from(token: JavaScriptLiteral<'_>) -> Result<Self, Self::Error> {
        let node = token.node;
        let mut cursor = node.walk();
        match node.kind() {
            _ if node.is_missing() || node.is_error() => Ok(Self::Incomplete),
            "template_string"
                if node
                    .named_children(&mut cursor)
                    .any(|child| child.kind() == "template_substitution") =>
            {
                Ok(Self::Dynamic)
            }
            "string" | "template_string" => match token.decode_static_literal() {
                Ok(text) => Ok(Self::Static(text)),
                Err(JavaScriptLiteralFailure::InvalidDelimiter) if node.has_error() => {
                    Ok(Self::Incomplete)
                }
                Err(error) => Err(error),
            },
            _ => Ok(Self::Dynamic),
        }
    }
}

impl JavaScriptLiteral<'_> {
    fn decode_static_literal(self) -> Result<String, JavaScriptLiteralFailure> {
        let Self { node, source } = self;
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
    fn quoted_name(self) -> Result<ReferenceName, JavaScriptLiteralFailure> {
        let Some(parent) = self.node.parent() else {
            return Ok(ReferenceName::Unsupported);
        };
        match parent.kind() {
            "import_specifier" | "export_specifier" | "namespace_export" => {}
            "pair" | "pair_pattern" if parent.child_by_field_name("key") == Some(self.node) => {}
            "public_field_definition" if parent.child_by_field_name("name") == Some(self.node) => {}
            "subscript_expression" if parent.child_by_field_name("index") == Some(self.node) => {}
            _ => return Ok(ReferenceName::Unsupported),
        }
        Ok(match LiteralValue::try_from(self)? {
            LiteralValue::Static(text) => ReferenceName::Static(text.into()),
            LiteralValue::Dynamic => ReferenceName::Dynamic,
            LiteralValue::Incomplete => ReferenceName::Incomplete,
        })
    }
}

impl JavaScriptLiteral<'_> {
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
}

#[cfg(test)]
mod tests {
    use super::{JavaScriptLiteral, JavaScriptLiteralFailure, LiteralValue};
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
                LiteralValue::try_from(JavaScriptLiteral { node, source })?,
                LiteralValue::Static(expected.into())
            );
        }
        let expression = statements.next().context("dynamic expression")?;
        let node = expression.named_child(0).context("dynamic literal")?;
        assert_eq!(
            LiteralValue::try_from(JavaScriptLiteral { node, source })?,
            LiteralValue::Dynamic
        );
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
