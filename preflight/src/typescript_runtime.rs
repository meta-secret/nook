use tree_sitter::Node;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportUse {
    TypeOnly,
    Runtime,
}

impl From<Node<'_>> for ImportUse {
    fn from(site: Node<'_>) -> Self {
        let mut ancestor = Some(site);
        while let Some(node) = ancestor {
            let mut cursor = node.walk();
            match node.kind() {
                "import_statement" | "import_specifier"
                    if node
                        .children(&mut cursor)
                        .any(|child| matches!(child.kind(), "type" | "typeof")) =>
                {
                    return Self::TypeOnly;
                }
                "import_statement" => return Self::Runtime,
                _ => ancestor = node.parent(),
            }
        }
        Self::Runtime
    }
}

pub(crate) trait TypeScriptRuntimeNode {
    fn runtime_expression(self) -> Self;
}

impl TypeScriptRuntimeNode for Node<'_> {
    fn runtime_expression(self) -> Self {
        let mut node = self;
        while matches!(
            node.kind(),
            "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression"
                | "type_assertion"
        ) {
            let mut cursor = node.walk();
            let Some(value) = node.named_children(&mut cursor).find(|child| {
                !child.is_extra()
                    && child.kind() != "type_annotation"
                    && !child.kind().contains("type")
            }) else {
                break;
            };
            node = value;
        }
        node
    }
}
