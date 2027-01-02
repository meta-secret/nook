use crate::javascript_references::{
    CheckedSource, ExportOrigin, JavaScriptName, Specifier, SpecifierName,
};
use std::collections::HashSet;

pub struct LocalWasmReexports<'scan> {
    pub node: tree_sitter::Node<'scan>,
    pub source: &'scan CheckedSource,
    pub first_line: usize,
    pub imported_callable_bindings: &'scan HashSet<JavaScriptName>,
    pub lines: Vec<usize>,
}

impl LocalWasmReexports<'_> {
    pub fn collect_local_wasm_reexport_aliases(mut self) -> Vec<usize> {
        match self.node.kind() {
            "export_statement" => match self.source.export_origin(self.node) {
                ExportOrigin::Local => {}
                ExportOrigin::ReExport(_) | ExportOrigin::Incomplete => return self.lines,
            },
            "export_specifier" => {
                if let Specifier::Named(specifier) = self.source.specifier(self.node)
                    && let SpecifierName::Renamed(_) = specifier.spelling
                    && self
                        .imported_callable_bindings
                        .contains(&specifier.imported)
                {
                    self.lines.push(self.first_line + specifier.position.row);
                }
                return self.lines;
            }
            _ => {}
        }
        let mut cursor = self.node.walk();
        for node in self.node.named_children(&mut cursor) {
            self.lines = Self { node, ..self }.collect_local_wasm_reexport_aliases();
        }
        self.lines
    }
}
