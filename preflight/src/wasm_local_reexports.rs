use crate::javascript_references::{CheckedSource, JavaScriptName, ReferenceName};
pub struct LocalWasmReexports<'scan> {
    pub node: tree_sitter::Node<'scan>,
    pub source: &'scan CheckedSource,
    pub first_line: usize,
    pub imported_callable_bindings: &'scan HashSet<JavaScriptName>,
    pub lines: Vec<usize>,
}
use std::collections::HashSet;

impl LocalWasmReexports<'_> {
    pub fn collect_local_wasm_reexport_aliases(self) -> Vec<usize> {
        let Self {
            node,
            source,
            first_line,
            imported_callable_bindings,
            mut lines,
        } = self;
        if node.kind() == "export_statement" && node.child_by_field_name("source").is_none() {
            lines = LocalWasmReexports::collect_local_callable_alias_specifiers(
                node,
                source,
                first_line,
                imported_callable_bindings,
                lines,
            );
            return lines;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            lines = (LocalWasmReexports {
                node: child,
                source,
                first_line,
                imported_callable_bindings,
                lines,
            })
            .collect_local_wasm_reexport_aliases();
        }
        lines
    }
}

impl LocalWasmReexports<'_> {
    fn collect_local_callable_alias_specifiers(
        node: tree_sitter::Node<'_>,
        source: &CheckedSource,
        first_line: usize,
        imported_callable_bindings: &HashSet<JavaScriptName>,
        mut lines: Vec<usize>,
    ) -> Vec<usize> {
        if node.kind() == "export_specifier"
            && let Some(local_name) = node.child_by_field_name("name")
            && let Some(alias) = node.child_by_field_name("alias")
            && let ReferenceName::Static(local_name_text) = source.name(local_name)
            && imported_callable_bindings.contains(&local_name_text)
            && matches!(source.name(alias), ReferenceName::Static(alias_text) if alias_text != local_name_text)
        {
            lines.push(first_line + local_name.start_position().row);
            return lines;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            lines = LocalWasmReexports::collect_local_callable_alias_specifiers(
                child,
                source,
                first_line,
                imported_callable_bindings,
                lines,
            );
        }
        lines
    }
}
