use super::FunctionShape;
use crate::typescript_runtime::TypeScriptRuntimeNode;
use tree_sitter::Node;

/// Only an operand that can supply a callable or class instance is relevant.
enum WasmValueSource<'tree> {
    Direct,
    Operand(Node<'tree>),
    Conditional,
    LogicalChoice,
    Incomplete,
}

impl<'tree> From<Node<'tree>> for WasmValueSource<'tree> {
    fn from(node: Node<'tree>) -> Self {
        let operand = match node.kind() {
            _ if node.is_missing() || node.is_error() => return Self::Incomplete,
            "sequence_expression" | "await_expression" => {
                let mut cursor = node.walk();
                node.named_children(&mut cursor)
                    .filter(|child| !child.is_extra())
                    .last()
            }
            "assignment_expression" => node.child_by_field_name("right"),
            "ternary_expression" => return Self::Conditional,
            "binary_expression" | "augmented_assignment_expression" => {
                match node.child_by_field_name("operator") {
                    // A callable or instance is truthy. On the left of &&
                    // it can only cause evaluation of the right operand.
                    Some(operator) if matches!(operator.kind(), "&&" | "&&=" | "||=" | "??=") => {
                        node.child_by_field_name("right")
                    }
                    Some(operator) if matches!(operator.kind(), "||" | "??") => {
                        return Self::LogicalChoice;
                    }
                    Some(_) => return Self::Direct,
                    None => return Self::Incomplete,
                }
            }
            _ => return Self::Direct,
        };
        match operand {
            Some(value) => Self::Operand(value),
            None => Self::Incomplete,
        }
    }
}

pub(crate) enum ExpressionValue<'tree> {
    Direct(Node<'tree>),
    Choice([Node<'tree>; 2]),
    Incomplete,
}

impl<'tree> From<Node<'tree>> for ExpressionValue<'tree> {
    fn from(mut node: Node<'tree>) -> Self {
        loop {
            node = node.runtime_expression();
            let fields = match WasmValueSource::from(node) {
                WasmValueSource::Direct => return Self::Direct(node),
                WasmValueSource::Operand(value) => {
                    node = value;
                    continue;
                }
                WasmValueSource::Conditional => ["consequence", "alternative"],
                WasmValueSource::LogicalChoice => ["left", "right"],
                WasmValueSource::Incomplete => return Self::Incomplete,
            };
            let arms = fields.map(|field| node.child_by_field_name(field));
            return match arms {
                [Some(left), Some(right)] => Self::Choice([left, right]),
                [None, _] | [_, None] => Self::Incomplete,
            };
        }
    }
}

pub(crate) enum FactorySite<'tree> {
    Body(Node<'tree>),
    Statement(Node<'tree>),
    Expression(Node<'tree>),
}

pub(crate) enum FactoryResult<'tree> {
    Statements(Node<'tree>),
    Choice([Node<'tree>; 2]),
    Constructor(Node<'tree>),
    NoConstructor,
    Incomplete,
}

impl<'tree> From<FactorySite<'tree>> for FactoryResult<'tree> {
    fn from(site: FactorySite<'tree>) -> Self {
        let expression = match site {
            FactorySite::Body(node) if node.kind() == "statement_block" => {
                return Self::Statements(node);
            }
            FactorySite::Body(node) | FactorySite::Expression(node) => node,
            FactorySite::Statement(node) if node.kind() == "return_statement" => {
                let mut cursor = node.walk();
                let Some(value) = node
                    .named_children(&mut cursor)
                    .find(|child| !child.is_extra())
                else {
                    return Self::NoConstructor;
                };
                value
            }
            FactorySite::Statement(node) => {
                // Nested functions and methods own their return statements.
                return match FunctionShape::from(node) {
                    FunctionShape::Declaration
                    | FunctionShape::Expression
                    | FunctionShape::Method => Self::NoConstructor,
                    FunctionShape::Other if node.is_missing() => Self::Incomplete,
                    FunctionShape::Other => Self::Statements(node),
                };
            }
        };
        match ExpressionValue::from(expression) {
            ExpressionValue::Direct(node) if node.kind() == "new_expression" => {
                Self::Constructor(node)
            }
            ExpressionValue::Direct(_) => Self::NoConstructor,
            ExpressionValue::Choice(arms) => Self::Choice(arms),
            ExpressionValue::Incomplete => Self::Incomplete,
        }
    }
}
