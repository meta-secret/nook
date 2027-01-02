use super::ForwardedExport;
use super::bindings::{BindingOrigin, ImportOrigin, MemberOrigin, ModuleBindings};
use super::exports::ExportCollector;
use crate::javascript_references::{JavaScriptName, ModuleLoad, ReferenceName};
use crate::javascript_scopes::{BindingQuery, BindingVisibility, GlobalOrigin};
use tree_sitter::Node;

enum CommonJsTarget {
    WholeModule,
    Named(JavaScriptName),
    Shadowed,
    Unsupported,
    Incomplete,
}

struct CommonJsReference<'tree> {
    node: Node<'tree>,
    global: JavaScriptName,
    target: CommonJsTarget,
}

enum CommonJsAssignment<'tree> {
    Object(Node<'tree>),
    Forwarded(ForwardedExport),
    Local,
    Unsupported,
    Incomplete,
}

enum CommonJsProperty {
    Forwarded(ForwardedExport),
    Local,
    Unsupported,
    Incomplete,
}

impl ExportCollector<'_, '_> {
    #[must_use]
    pub(super) fn common_js(mut self, node: Node<'_>) -> Self {
        match self.bindings.assignment(node) {
            CommonJsAssignment::Object(object) => {
                let mut cursor = object.walk();
                for property in object.named_children(&mut cursor) {
                    self = self.property(property);
                }
            }
            CommonJsAssignment::Forwarded(export) => self.exports.push(export),
            CommonJsAssignment::Unsupported
            | CommonJsAssignment::Local
            | CommonJsAssignment::Incomplete => {}
        }
        self
    }

    #[must_use]
    fn property(mut self, node: Node<'_>) -> Self {
        match self.bindings.property(node) {
            CommonJsProperty::Forwarded(export) => self.exports.push(export),
            CommonJsProperty::Local
            | CommonJsProperty::Unsupported
            | CommonJsProperty::Incomplete => {}
        }
        self
    }
}

impl ModuleBindings<'_> {
    fn common_js_target(&self, node: Node<'_>) -> CommonJsTarget {
        let Some(left) = node.child_by_field_name("left") else {
            return CommonJsTarget::Incomplete;
        };
        let module = JavaScriptName::from("module");
        let exports = JavaScriptName::from("exports");
        let module_exports = module.qualify(&exports);
        match self.source.name(left) {
            ReferenceName::Static(name) if name == module_exports => {
                return self.visible_target(CommonJsReference {
                    node: left,
                    global: module,
                    target: CommonJsTarget::WholeModule,
                });
            }
            ReferenceName::Incomplete => return CommonJsTarget::Incomplete,
            ReferenceName::Static(_) | ReferenceName::Dynamic | ReferenceName::Unsupported => {}
        }
        let Some(object) = left.child_by_field_name("object") else {
            return CommonJsTarget::Unsupported;
        };
        let global = match self.source.name(object) {
            ReferenceName::Static(name) if name == exports => exports,
            ReferenceName::Static(name) if name == module_exports => module,
            ReferenceName::Incomplete => return CommonJsTarget::Incomplete,
            ReferenceName::Static(_) | ReferenceName::Dynamic | ReferenceName::Unsupported => {
                return CommonJsTarget::Unsupported;
            }
        };
        match self.source.member_name(left) {
            ReferenceName::Static(name) => self.visible_target(CommonJsReference {
                node: left,
                global,
                target: CommonJsTarget::Named(name),
            }),
            ReferenceName::Dynamic | ReferenceName::Unsupported => CommonJsTarget::Unsupported,
            ReferenceName::Incomplete => CommonJsTarget::Incomplete,
        }
    }

    fn visible_target(&self, reference: CommonJsReference<'_>) -> CommonJsTarget {
        let CommonJsReference {
            node,
            global,
            target,
        } = reference;
        let query = BindingQuery {
            name: &global,
            source: self.source,
        };
        match query.global_origin(self.program) {
            GlobalOrigin::Local => CommonJsTarget::Shadowed,
            GlobalOrigin::Ambient => match query.root_visibility(node) {
                BindingVisibility::Visible => target,
                BindingVisibility::Shadowed | BindingVisibility::OutsideScope => {
                    CommonJsTarget::Shadowed
                }
            },
        }
    }

    fn assignment<'tree>(&self, node: Node<'tree>) -> CommonJsAssignment<'tree> {
        let target = self.common_js_target(node);
        let Some(value) = node.child_by_field_name("right") else {
            return CommonJsAssignment::Incomplete;
        };
        match target {
            CommonJsTarget::Unsupported | CommonJsTarget::Shadowed => {
                CommonJsAssignment::Unsupported
            }
            CommonJsTarget::Incomplete => CommonJsAssignment::Incomplete,
            CommonJsTarget::WholeModule if value.kind() == "object" => {
                CommonJsAssignment::Object(value)
            }
            CommonJsTarget::WholeModule
                if !matches!(value.kind(), "member_expression" | "subscript_expression") =>
            {
                self.whole_module(value)
            }
            CommonJsTarget::WholeModule | CommonJsTarget::Named(_) => {
                target.member_assignment(self.member_origin(value))
            }
        }
    }

    fn whole_module<'tree>(&self, value: Node<'tree>) -> CommonJsAssignment<'tree> {
        let module = match self.source.module_load(value) {
            ModuleLoad::StaticRequire(module) => module,
            ModuleLoad::OtherCall => match self.binding_origin(value) {
                BindingOrigin::Imported(ImportOrigin::Namespace(module)) => module,
                BindingOrigin::Incomplete => return CommonJsAssignment::Incomplete,
                BindingOrigin::Imported(ImportOrigin::Named(_))
                | BindingOrigin::Shadowed
                | BindingOrigin::Unbound
                | BindingOrigin::Other => return CommonJsAssignment::Local,
            },
            ModuleLoad::Incomplete => return CommonJsAssignment::Incomplete,
            ModuleLoad::StaticImport(_) | ModuleLoad::Dynamic | ModuleLoad::ShadowedRequire => {
                return CommonJsAssignment::Local;
            }
        };
        CommonJsAssignment::Forwarded(ForwardedExport::CommonJs { module })
    }

    fn property(&self, property: Node<'_>) -> CommonJsProperty {
        match property.kind() {
            "shorthand_property_identifier" | "shorthand_property_identifier_pattern" => {
                return self.shorthand(property);
            }
            "pair" => {}
            _ if property.is_missing() || property.is_error() => {
                return CommonJsProperty::Incomplete;
            }
            _ => return CommonJsProperty::Unsupported,
        }
        let Some(key) = property.child_by_field_name("key") else {
            return CommonJsProperty::Incomplete;
        };
        let exported = match self.source.name(key) {
            ReferenceName::Static(key) => key,
            ReferenceName::Dynamic | ReferenceName::Unsupported => {
                return CommonJsProperty::Unsupported;
            }
            ReferenceName::Incomplete => return CommonJsProperty::Incomplete,
        };
        let Some(value) = property.child_by_field_name("value") else {
            return CommonJsProperty::Incomplete;
        };
        match self.member_origin(value) {
            MemberOrigin::Imported(member) | MemberOrigin::Required(member) => {
                CommonJsProperty::Forwarded(ImportOrigin::Named(member).forward_as(exported))
            }
            MemberOrigin::Incomplete => CommonJsProperty::Incomplete,
            MemberOrigin::Dynamic => CommonJsProperty::Unsupported,
            MemberOrigin::NotNamespace
            | MemberOrigin::Unbound
            | MemberOrigin::Shadowed
            | MemberOrigin::Other => CommonJsProperty::Local,
        }
    }

    fn shorthand(&self, property: Node<'_>) -> CommonJsProperty {
        let ReferenceName::Static(exported) = self.source.name(property) else {
            return CommonJsProperty::Incomplete;
        };
        match self.binding_origin(property) {
            BindingOrigin::Imported(origin) => {
                CommonJsProperty::Forwarded(origin.forward_as(exported))
            }
            BindingOrigin::Incomplete => CommonJsProperty::Incomplete,
            BindingOrigin::Shadowed | BindingOrigin::Unbound | BindingOrigin::Other => {
                CommonJsProperty::Local
            }
        }
    }
}

impl CommonJsTarget {
    fn member_assignment(self, origin: MemberOrigin) -> CommonJsAssignment<'static> {
        let exported = match self {
            Self::WholeModule => "default".into(),
            Self::Named(name) => name,
            Self::Unsupported | Self::Shadowed => return CommonJsAssignment::Unsupported,
            Self::Incomplete => return CommonJsAssignment::Incomplete,
        };
        match origin {
            MemberOrigin::Imported(member) | MemberOrigin::Required(member) => {
                CommonJsAssignment::Forwarded(ImportOrigin::Named(member).forward_as(exported))
            }
            MemberOrigin::Incomplete => CommonJsAssignment::Incomplete,
            MemberOrigin::Dynamic
            | MemberOrigin::NotNamespace
            | MemberOrigin::Unbound
            | MemberOrigin::Shadowed
            | MemberOrigin::Other => CommonJsAssignment::Local,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::javascript_references::JavaScriptName;
    use crate::wasm_module_sources::inputs::ModuleInputs;
    use crate::wasm_module_sources::{ExportResolutionFailure, SymbolQuery};
    use std::fs;

    #[test]
    fn common_js_globals_obey_hoisted_program_bindings() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path().canonicalize()?;
        fs::write(
            root.join("bridge.ts"),
            r#"
            module.exports.first = require("$app-wasm").first;
            exports.second = require("$app-wasm").second;
            export function module() {}
            if (flag) { var exports; }
        "#,
        )?;
        for (file, declarations) in [
            (
                "wrapper.cjs",
                "var require, module; if (flag) { var exports; }",
            ),
            ("typed-wrapper.cts", "var require, module, exports;"),
            ("local.cjs", "var module = {}, exports = {};"),
            ("typed-local.cts", "var module = {}, exports = {};"),
        ] {
            fs::write(
                root.join(file),
                format!(
                    r#"
                    {declarations}
                    module.exports.first = require("$app-wasm").first;
                    exports.second = require("$app-wasm").second;
                "#
                ),
            )?;
        }
        let inputs = ModuleInputs::for_directory(&root)?;
        let consumer = root.join("consumer.ts");
        let source = inputs.source(&consumer);
        for name in ["first", "second"] {
            let exported_name = JavaScriptName::from(name);
            for module in ["./wrapper.cjs", "./typed-wrapper.cjs"] {
                assert_eq!(
                    SymbolQuery {
                        module: &module.into(),
                        exported_name: &exported_name,
                        source_path: &source,
                    }
                    .resolve()?,
                    exported_name
                );
            }
            for module in ["./bridge", "./local.cjs", "./typed-local.cjs"] {
                assert!(matches!(
                    SymbolQuery {
                        module: &module.into(),
                        exported_name: &exported_name,
                        source_path: &source,
                    }
                    .resolve(),
                    Err(ExportResolutionFailure::NoMatchingExport)
                ));
            }
        }
        inputs.finish()?;
        Ok(())
    }

    #[test]
    fn only_visible_common_js_targets_forward_checked_require_members() -> anyhow::Result<()> {
        let checkout = tempfile::tempdir()?;
        let root = checkout.path().canonicalize()?;
        fs::write(
            root.join("bridge.cjs"),
            r#"
            function first(module) { module.exports.hidden = require("$app-wasm").hidden; }
            function second(exports) { exports.local = require("$app-wasm").local; }
            function third(module) { module.exports = { inner: require("$app-wasm").inner }; }
            module.exports = { connect: require("$app-wasm").connect };
        "#,
        )?;
        let inputs = ModuleInputs::for_directory(&root)?;
        let consumer = root.join("consumer.ts");
        let source = inputs.source(&consumer);
        for name in ["hidden", "local", "inner"] {
            assert!(matches!(
                SymbolQuery {
                    module: &"./bridge.cjs".into(),
                    exported_name: &name.into(),
                    source_path: &source
                }
                .resolve(),
                Err(ExportResolutionFailure::NoMatchingExport)
            ));
        }
        assert_eq!(
            SymbolQuery {
                module: &"./bridge.cjs".into(),
                exported_name: &"connect".into(),
                source_path: &source
            }
            .resolve()?,
            JavaScriptName::from("connect")
        );
        inputs.finish()?;
        Ok(())
    }
}
