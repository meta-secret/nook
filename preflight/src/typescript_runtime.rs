use tree_sitter::Node;

pub(crate) trait TypeScriptRuntimeNode {
    fn is_type_only_import(&self) -> bool;
    fn runtime_expression(self) -> Self;
}

impl TypeScriptRuntimeNode for Node<'_> {
    fn is_type_only_import(&self) -> bool {
        let mut ancestor = Some(*self);
        while let Some(node) = ancestor {
            let mut cursor = node.walk();
            match node.kind() {
                "import_statement" | "import_specifier"
                    if node
                        .children(&mut cursor)
                        .any(|child| matches!(child.kind(), "type" | "typeof")) =>
                {
                    return true;
                }
                "import_statement" => return false,
                _ => ancestor = node.parent(),
            }
        }
        false
    }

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
