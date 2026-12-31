use crate::typescript_discriminants::DiscriminantName;
use crate::typescript_discriminants::EnumContext;
pub struct TypeScriptApplicationState<'scan> {
    pub root: &'scan Path,
}
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use crate::Violation;
use crate::wasm_web_sources::NEXT_WASM_PACKAGE;
use language_dispatch::{AuthoredFile, ExpressionRule, StateRule};

mod language_dispatch;
mod literal_nodes;
mod source_files;
mod svelte_fragments;

/// Finds every authored JavaScript, TypeScript, and Svelte use of `undefined`,
/// nullish coalescing, nullish assignment, or an assertion matcher that
/// encodes the same implicit absence contract.
///
/// Authored code must model absence explicitly. Optional object shape may use
/// `?`, callbacks with no value return `void`, and external/browser absence is
/// normalized by a narrow boundary adapter before it enters application code.
/// Alternate values are selected only through explicit normalized state, never
/// a nullish operator.
/// Quoting the sentinel in a `typeof value === "undefined"` comparison is also
/// forbidden: structural boundaries use property/capability checks, while
/// application state uses a named tagged union.
/// Generated declarations, dependencies, build output, and generated WASM
/// bindings are excluded because they mirror contracts Nook does not author.
///
/// # Errors
///
/// Returns an error when the repository source tree cannot be read.
impl TypeScriptApplicationState<'_> {
    /// # Errors
    ///
    /// Returns an error when the repository source tree cannot be read.
    pub fn typescript_implicit_application_state(self) -> io::Result<Vec<Violation>> {
        self.scan_violations(StateRule::Expression(ExpressionRule::Undefined))
    }
}

/// Finds every authored JavaScript, TypeScript, and Svelte use of `null`.
///
/// Generated declarations may mirror nullable external contracts, but authored
/// adapters normalize those contracts without storing or returning `null`.
///
/// # Errors
///
/// Returns an error when the repository source tree cannot be read.
impl TypeScriptApplicationState<'_> {
    /// # Errors
    ///
    /// Returns an error when the repository source tree cannot be read.
    pub fn typescript_null_absence_sentinels(root: &Path) -> io::Result<Vec<Violation>> {
        TypeScriptApplicationState { root }
            .scan_violations(StateRule::Expression(ExpressionRule::Null))
    }
}

/// Finds TypeScript/Svelte unions that disguise absence as `void`.
///
/// `void` is TypeScript's unit/effect type for function returns, callbacks,
/// promises, and intentionally discarded results. Any value-or-void contract
/// must instead use an explicit tagged state because `T | void` represents
/// unnamed absence regardless of whether it appears in storage, a parameter,
/// a return type, or a nested generic.
///
/// # Errors
///
/// Returns an error when the repository source tree cannot be read.
impl TypeScriptApplicationState<'_> {
    /// # Errors
    ///
    /// Returns an error when the repository source tree cannot be read.
    pub fn typescript_mutable_void_state(root: &Path) -> io::Result<Vec<Violation>> {
        TypeScriptApplicationState { root }.scan_violations(StateRule::MutableVoid)
    }
}

/// Finds generic Option-style wrappers that hide the meaning of application state.
///
/// # Errors
///
/// Returns an error when the repository source tree cannot be read.
impl TypeScriptApplicationState<'_> {
    /// # Errors
    ///
    /// Returns an error when the repository source tree cannot be read.
    pub fn typescript_generic_optional_state(root: &Path) -> io::Result<Vec<Violation>> {
        TypeScriptApplicationState { root }.scan_violations(StateRule::GenericOptional)
    }
}

/// Finds authored closed string vocabularies and runtime discriminants that
/// should be owned by enums.
///
/// Closed state and protocol vocabularies must have a named enum declaration.
/// The serialized values may remain strings for compatibility, but union
/// variants, message shapes, constructors, and comparisons refer to enum
/// members instead of repeating raw literals.
///
/// # Errors
///
/// Returns an error when the repository source tree cannot be read.
impl TypeScriptApplicationState<'_> {
    /// # Errors
    ///
    /// Returns an error when the repository source tree cannot be read.
    pub fn typescript_raw_string_discriminants(root: &Path) -> io::Result<Vec<Violation>> {
        TypeScriptApplicationState { root }
            .scan_violations(StateRule::Expression(ExpressionRule::RawDiscriminant))
    }
}

impl TypeScriptApplicationState<'_> {
    fn scan_violations(self, rule: StateRule) -> io::Result<Vec<Violation>> {
        let Self { root } = self;
        let files = source_files::AuthoredSourceFiles {
            directory: root,
            next_wasm_package: &root.join(NEXT_WASM_PACKAGE),
        }
        .collect()?;
        let mut violations = Vec::new();
        for path in files {
            let checked = AuthoredFile::read(&path)?.check(rule)?;
            violations.extend(checked.violations(root));
        }
        violations
            .sort_by(|left, right| left.path.cmp(&right.path).then(left.line.cmp(&right.line)));
        violations.dedup();
        Ok(violations)
    }

    fn collect_raw_string_discriminant_nodes(request: DiscriminantTraversal<'_>) {
        let DiscriminantTraversal {
            node,
            source,
            first_line,
            catalog,
            lines,
        } = request;

        if node.kind() == "property_signature" {
            let name = node
                .child_by_field_name("name")
                .and_then(|value| value.utf8_text(source.as_bytes()).ok())
                .map(DiscriminantName::property);
            let declared_type = node.child_by_field_name("type");
            if matches!(name, Some(DiscriminantName::Recognized(_)))
                && declared_type.is_some_and(|value| {
                    TypeScriptApplicationState::is_string_literal_type(value, source)
                })
            {
                lines.push(first_line + node.start_position().row);
                return;
            }
        }
        if node.kind() == "union_type"
            && TypeScriptApplicationState::union_contains_direct_string_literal(node, source)
            && !TypeScriptApplicationState::is_type_utility_key_union(node, source)
        {
            lines.push(first_line + node.start_position().row);
            return;
        }
        if node.kind() == "pair" {
            let name = node
                .child_by_field_name("key")
                .and_then(|value| value.utf8_text(source.as_bytes()).ok())
                .map(DiscriminantName::property);
            let value = node.child_by_field_name("value");
            if let Some(DiscriminantName::Recognized(kind)) = name
                && value.is_some_and(|literal| {
                    let literal_nodes::LiteralValue::Text(literal) =
                        TypeScriptApplicationState::string_literal_value(literal, source)
                    else {
                        return false;
                    };
                    match catalog {
                        DiscriminantSource::Script(values) => kind.matches_value(values, literal),
                        DiscriminantSource::Template => true,
                    }
                })
            {
                lines.push(first_line + node.start_position().row);
                return;
            }
        }
        if node.kind() == "binary_expression" {
            let left = node.child_by_field_name("left");
            let right = node.child_by_field_name("right");
            if left.zip(right).is_some_and(|(left, right)| {
                let (literal, discriminant) = if let DiscriminantName::Recognized(discriminant) =
                    TypeScriptApplicationState::discriminant_name(left, source)
                {
                    (
                        TypeScriptApplicationState::string_literal_value(right, source),
                        discriminant,
                    )
                } else if let DiscriminantName::Recognized(discriminant) =
                    TypeScriptApplicationState::discriminant_name(right, source)
                {
                    (
                        TypeScriptApplicationState::string_literal_value(left, source),
                        discriminant,
                    )
                } else {
                    return false;
                };
                let literal_nodes::LiteralValue::Text(value) = literal else {
                    return false;
                };
                TypeScriptApplicationState::is_equality_comparison(node, left, right, source) && {
                    match catalog {
                        DiscriminantSource::Script(values) => {
                            discriminant.matches_value(values, value)
                        }
                        DiscriminantSource::Template => true,
                    }
                }
            }) {
                lines.push(first_line + node.start_position().row);
                return;
            }
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            TypeScriptApplicationState::collect_raw_string_discriminant_nodes(
                DiscriminantTraversal {
                    node: child,
                    source,
                    first_line,
                    catalog,
                    lines,
                },
            );
        }
    }
}

impl TypeScriptApplicationState<'_> {
    fn is_equality_comparison(
        expression: tree_sitter::Node<'_>,
        left: tree_sitter::Node<'_>,
        right: tree_sitter::Node<'_>,
        source: &str,
    ) -> bool {
        if expression.kind() != "binary_expression" {
            return false;
        }
        source
            .get(left.end_byte()..right.start_byte())
            .is_some_and(|operator| matches!(operator.trim(), "==" | "===" | "!=" | "!=="))
    }
}

impl TypeScriptApplicationState<'_> {
    fn collect_enum_string_values(
        node: tree_sitter::Node<'_>,
        source: &str,
        values: &mut HashMap<String, HashSet<String>>,
    ) {
        if node.kind() == "enum_assignment"
            && let Some(value) = node.child_by_field_name("value")
            && let literal_nodes::LiteralValue::Text(literal) =
                TypeScriptApplicationState::string_literal_value(value, source)
            && let EnumContext::Named(enum_name) =
                TypeScriptApplicationState::enclosing_enum_name(node, source)
        {
            values
                .entry(literal.to_owned())
                .or_default()
                .insert(enum_name.to_owned());
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            TypeScriptApplicationState::collect_enum_string_values(child, source, values);
        }
    }
}

impl TypeScriptApplicationState<'_> {
    fn collect_generic_optional_state_nodes(
        node: tree_sitter::Node<'_>,
        source: &str,
        first_line: usize,
        lines: &mut Vec<usize>,
    ) {
        const BANNED_NAMES: [&str; 6] = [
            "EMPTY_VALUE",
            "ValueState",
            "omittedValue",
            "presentValue",
            "valueState",
            "valueFromState",
        ];
        if matches!(node.kind(), "identifier" | "type_identifier")
            && node
                .utf8_text(source.as_bytes())
                .is_ok_and(|text| BANNED_NAMES.contains(&text))
        {
            lines.push(first_line + node.start_position().row);
            return;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            TypeScriptApplicationState::collect_generic_optional_state_nodes(
                child, source, first_line, lines,
            );
        }
    }
}

impl TypeScriptApplicationState<'_> {
    fn collect_mutable_void_nodes(
        node: tree_sitter::Node<'_>,
        source: &str,
        first_line: usize,
        lines: &mut Vec<usize>,
    ) {
        if node.kind() == "union_type"
            && TypeScriptApplicationState::union_contains_void(node, source)
            && TypeScriptApplicationState::union_contains_non_effect_value(node, source)
        {
            lines.push(first_line + node.start_position().row);
            return;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            TypeScriptApplicationState::collect_mutable_void_nodes(
                child, source, first_line, lines,
            );
        }
    }
}

impl TypeScriptApplicationState<'_> {
    fn union_contains_void(node: tree_sitter::Node<'_>, source: &str) -> bool {
        let mut cursor = node.walk();
        node.named_children(&mut cursor).any(|child| {
            if child.kind() == "union_type" {
                return TypeScriptApplicationState::union_contains_void(child, source);
            }
            TypeScriptApplicationState::type_text_without_whitespace(child, source) == "void"
        })
    }
}

impl TypeScriptApplicationState<'_> {
    fn union_contains_non_effect_value(node: tree_sitter::Node<'_>, source: &str) -> bool {
        let mut cursor = node.walk();
        node.named_children(&mut cursor).any(|child| {
            if child.kind() == "union_type" {
                return TypeScriptApplicationState::union_contains_non_effect_value(child, source);
            }
            !matches!(
                TypeScriptApplicationState::type_text_without_whitespace(child, source).as_str(),
                "void" | "Promise<void>" | "globalThis.Promise<void>"
            )
        })
    }
}

impl TypeScriptApplicationState<'_> {
    fn type_text_without_whitespace(node: tree_sitter::Node<'_>, source: &str) -> String {
        node.utf8_text(source.as_bytes())
            .map_or_else(|_| String::new(), |text| text.split_whitespace().collect())
    }
}

impl TypeScriptApplicationState<'_> {
    fn collect_undefined_nodes(
        node: tree_sitter::Node<'_>,
        source: &str,
        first_line: usize,
        lines: &mut Vec<usize>,
    ) {
        if matches!(
            node.kind(),
            "binary_expression" | "augmented_assignment_expression"
        ) && node
            .child_by_field_name("operator")
            .is_some_and(|operator| matches!(operator.kind(), "??" | "??="))
        {
            lines.push(first_line + node.start_position().row);
        }
        if node.kind() == "undefined" || node.kind() == "undefined_type" {
            lines.push(first_line + node.start_position().row);
            return;
        }
        if node.kind() == "property_identifier"
            && node
                .utf8_text(source.as_bytes())
                .is_ok_and(|text| matches!(text, "toBeDefined" | "toBeNull" | "toBeUndefined"))
        {
            lines.push(first_line + node.start_position().row);
            return;
        }
        if node.kind() == "binary_expression"
            && TypeScriptApplicationState::is_typeof_undefined_comparison(node, source)
        {
            lines.push(first_line + node.start_position().row);
            return;
        }
        if node.kind() == "call_expression"
            && TypeScriptApplicationState::is_parameterless_bindable(node, source)
        {
            lines.push(first_line + node.start_position().row);
            return;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            TypeScriptApplicationState::collect_undefined_nodes(child, source, first_line, lines);
        }
    }
}

impl TypeScriptApplicationState<'_> {
    fn is_parameterless_bindable(node: tree_sitter::Node<'_>, source: &str) -> bool {
        let function_is_bindable = node
            .child_by_field_name("function")
            .and_then(|function| function.utf8_text(source.as_bytes()).ok())
            .is_some_and(|function| function == "$bindable");
        let has_arguments = node
            .child_by_field_name("arguments")
            .is_some_and(|arguments| arguments.named_child_count() > 0);
        function_is_bindable && !has_arguments
    }
}

impl TypeScriptApplicationState<'_> {
    fn collect_null_nodes(node: tree_sitter::Node<'_>, first_line: usize, lines: &mut Vec<usize>) {
        if node.kind() == "null" {
            lines.push(first_line + node.start_position().row);
            return;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            TypeScriptApplicationState::collect_null_nodes(child, first_line, lines);
        }
    }
}

impl TypeScriptApplicationState<'_> {
    fn is_typeof_undefined_comparison(node: tree_sitter::Node<'_>, source: &str) -> bool {
        let mut child_cursor = node.walk();
        let compares_equality = node
            .children(&mut child_cursor)
            .any(|child| matches!(child.kind(), "===" | "!==" | "==" | "!="));
        if !compares_equality {
            return false;
        }

        let mut cursor = node.walk();
        let operands: Vec<_> = node.named_children(&mut cursor).collect();
        let [left, right] = operands.as_slice() else {
            return false;
        };
        (TypeScriptApplicationState::is_typeof_expression(*left)
            && TypeScriptApplicationState::is_undefined_string(*right, source))
            || (TypeScriptApplicationState::is_undefined_string(*left, source)
                && TypeScriptApplicationState::is_typeof_expression(*right))
    }
}

impl TypeScriptApplicationState<'_> {
    fn is_typeof_expression(node: tree_sitter::Node<'_>) -> bool {
        if node.kind() != "unary_expression" {
            return false;
        }
        let mut cursor = node.walk();
        node.children(&mut cursor)
            .any(|child| child.kind() == "typeof")
    }
}

impl TypeScriptApplicationState<'_> {
    fn is_undefined_string(node: tree_sitter::Node<'_>, source: &str) -> bool {
        matches!(node.kind(), "string" | "template_string")
            && node.utf8_text(source.as_bytes()).is_ok_and(|text| {
                matches!(text.trim(), "'undefined'" | "\"undefined\"" | "`undefined`")
            })
    }
}

enum DiscriminantSource {
    Script(HashMap<String, HashSet<String>>),
    Template,
}

struct DiscriminantTraversal<'a> {
    node: tree_sitter::Node<'a>,
    source: &'a str,
    first_line: usize,
    catalog: &'a DiscriminantSource,
    lines: &'a mut Vec<usize>,
}

#[cfg(test)]
mod tests {
    use super::language_dispatch::{
        ExpressionRule, ParsedScript, ScriptCheck, ScriptFragment, StateRule,
    };
    use std::io;

    #[test]
    fn reports_every_code_and_type_token_but_not_prose() -> io::Result<()> {
        let source = r#"
// undefined is discussed here
type State = { kind: 'empty' } | { kind: 'ready'; value: string }
const config: { optional?: string } = {}
let timer: ReturnType<typeof setTimeout> | undefined
const missing = value === undefined
const word = 'undefined'
const hidden = typeof value === 'undefined'
const reversed = "undefined" != typeof another
const parenthesized = typeof(value)===`undefined`
expect(value).toBeUndefined()
expect(value).not.toBeDefined()
expect(value).toBeNull()
let implicitBinding = $bindable()
const logical = value || fallback
const prose = "value ?? fallback"
"#;

        assert_eq!(
            ParsedScript::try_from(ScriptFragment::from(source))?.check(ScriptCheck::Script(
                StateRule::Expression(ExpressionRule::Undefined)
            )),
            vec![5, 6, 8, 9, 10, 11, 12, 13, 14]
        );
        Ok(())
    }

    #[test]
    fn reports_value_or_void_contracts_but_not_unit_effects() -> io::Result<()> {
        let source = r"
let timer: ReturnType<typeof setTimeout> | void
const parser = (): string | void => {}
let request: ValueState<Promise<string | void>> = { kind: 'empty' }
let selected = $state<string | void>()
const command = (): void => {}
const effect = async (): Promise<void> => {}
const callback: (value: string) => void = () => {}
const maybeEffect = (): void | Promise<void> => {}
void effect()
";

        assert_eq!(
            ParsedScript::try_from(ScriptFragment::from(source))?
                .check(ScriptCheck::Script(StateRule::MutableVoid)),
            vec![2, 3, 4, 5]
        );
        Ok(())
    }

    #[test]
    fn reports_generic_option_style_state_names_but_not_prose() -> io::Result<()> {
        let source = r"
// ValueState and EMPTY_VALUE are discussed here
type ValueState<T> = { kind: 'empty' } | { kind: 'present'; value: T }
const EMPTY_VALUE = { kind: 'empty' }
const state = presentValue(value)
";

        assert_eq!(
            ParsedScript::try_from(ScriptFragment::from(source))?
                .check(ScriptCheck::Script(StateRule::GenericOptional)),
            vec![3, 4, 5]
        );
        Ok(())
    }

    #[test]
    fn variant_is_a_discriminant_only_in_comparisons() -> io::Result<()> {
        let source = "enum DialogVariant { Open = 'open' }
const style = { variant: 'open' }
if ('open' === dialog.variant) show()
if (dialog.kind === 'open') skip()";
        assert_eq!(
            ParsedScript::try_from(ScriptFragment::from(source))?.check(ScriptCheck::Script(
                StateRule::Expression(ExpressionRule::RawDiscriminant)
            )),
            vec![3]
        );
        Ok(())
    }

    #[test]
    fn reports_raw_string_vocabularies_and_runtime_discriminants() -> io::Result<()> {
        let source = r"
enum SessionKind {
  Closed = 'closed',
  Open = 'open',
}
enum ProviderKind {
  Local = 'local',
}
type SessionState =
  | { kind: 'closed' }
  | { kind: SessionKind.Open; handle: number }
type Message = { type: 'nook:open'; payload: string }
type Description = { label: 'static copy' }
type Panel = 'closed' | 'open'
function choose(mode: 'closed' | 'open') { return mode }
const state: SessionState = { kind: 'closed' }
if (state.kind === 'closed') console.log('closed')
if ('closed' !== state.kind) console.log('open')
if (provider.type === 'local') console.log('unrelated enum value')
if (server.transport.type !== 'stdio') console.log('external protocol')
const progress = { status: `${completedCount} complete` }
const description = { label: 'static copy' }
const externalKind = state.kind ?? 'external-value'
type SelectedFields = Pick<SessionState, 'kind' | 'handle'>
type ToolArguments = ToolCall['args'] | void
";

        assert_eq!(
            ParsedScript::try_from(ScriptFragment::from(source))?.check(ScriptCheck::Script(
                StateRule::Expression(ExpressionRule::RawDiscriminant)
            )),
            vec![10, 12, 14, 15, 16, 17, 18]
        );
        Ok(())
    }
}
