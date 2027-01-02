use super::ForwardedExport;
use super::bindings::{BindingOrigin, ImportOrigin, MemberOrigin, ModuleBindings};
use super::exports::ExportCollector;
use crate::javascript_references::{JavaScriptName, ModuleLoad, ReferenceName};
use tree_sitter::Node;

enum CommonJsTarget {
    WholeModule,
    Named(JavaScriptName),
    Unsupported,
    Incomplete,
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
        let module_exports = JavaScriptName::from("module").qualify(&"exports".into());
        match self.source.name(left) {
            ReferenceName::Static(name) if name == module_exports => {
                return CommonJsTarget::WholeModule;
            }
            ReferenceName::Incomplete => return CommonJsTarget::Incomplete,
            ReferenceName::Static(_) | ReferenceName::Dynamic | ReferenceName::Unsupported => {}
        }
        let Some(object) = left.child_by_field_name("object") else {
            return CommonJsTarget::Unsupported;
        };
        match self.source.name(object) {
            ReferenceName::Static(name) if name == "exports" || name == module_exports => {}
            ReferenceName::Incomplete => return CommonJsTarget::Incomplete,
            ReferenceName::Static(_) | ReferenceName::Dynamic | ReferenceName::Unsupported => {
                return CommonJsTarget::Unsupported;
            }
        }
        match self.source.member_name(left) {
            ReferenceName::Static(name) => CommonJsTarget::Named(name),
            ReferenceName::Dynamic | ReferenceName::Unsupported => CommonJsTarget::Unsupported,
            ReferenceName::Incomplete => CommonJsTarget::Incomplete,
        }
    }

    fn assignment<'tree>(&self, node: Node<'tree>) -> CommonJsAssignment<'tree> {
        let target = self.common_js_target(node);
        let Some(value) = node.child_by_field_name("right") else {
            return CommonJsAssignment::Incomplete;
        };
        match target {
            CommonJsTarget::Unsupported => CommonJsAssignment::Unsupported,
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
            MemberOrigin::Imported(member) => {
                CommonJsProperty::Forwarded(ImportOrigin::Named(member).forward_as(exported))
            }
            MemberOrigin::Incomplete => CommonJsProperty::Incomplete,
            MemberOrigin::Dynamic => CommonJsProperty::Unsupported,
            MemberOrigin::Required(_)
            | MemberOrigin::NotNamespace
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
            Self::Unsupported => return CommonJsAssignment::Unsupported,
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
