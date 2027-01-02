use super::FunctionShape;
use crate::typescript_runtime::TypeScriptRuntimeNode;
use tree_sitter::Node;

/// Operands which can supply the value of a JavaScript expression.
pub(crate) enum ExpressionValue<'tree> {
    Direct(Node<'tree>),
    Choice([Node<'tree>; 2]),
    Incomplete,
}

impl<'tree> From<Node<'tree>> for ExpressionValue<'tree> {
    fn from(mut node: Node<'tree>) -> Self {
        loop {
            node = node.runtime_expression();
            if node.is_missing() || node.is_error() {
                return Self::Incomplete;
            }
            let fields = match node.kind() {
                "sequence_expression" | "await_expression" => {
                    let mut cursor = node.walk();
                    let Some(value) = node
                        .named_children(&mut cursor)
                        .filter(|child| !child.is_extra())
                        .last()
                    else {
                        return Self::Incomplete;
                    };
                    node = value;
                    continue;
                }
                "assignment_expression" => {
                    let Some(value) = node.child_by_field_name("right") else {
                        return Self::Incomplete;
                    };
                    node = value;
                    continue;
                }
                "ternary_expression" => ["consequence", "alternative"],
                "binary_expression" => match node.child_by_field_name("operator") {
                    Some(operator) if matches!(operator.kind(), "&&" | "||" | "??") => {
                        ["left", "right"]
                    }
                    Some(_) => return Self::Direct(node),
                    None => return Self::Incomplete,
                },
                _ => return Self::Direct(node),
            };
            return match fields.map(|field| node.child_by_field_name(field)) {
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
