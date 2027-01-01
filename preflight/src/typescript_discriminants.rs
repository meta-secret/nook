use crate::typescript_state::TypeScriptApplicationState;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Discriminant {
    Action,
    Kind,
    Mode,
    Operation,
    Phase,
    Stage,
    Status,
    Type,
    Variant,
}

impl Discriminant {
    const NAMES: [(&'static str, Self); 9] = [
        ("action", Self::Action),
        ("kind", Self::Kind),
        ("mode", Self::Mode),
        ("operation", Self::Operation),
        ("phase", Self::Phase),
        ("stage", Self::Stage),
        ("status", Self::Status),
        ("type", Self::Type),
        ("variant", Self::Variant),
    ];

    pub(crate) fn matches_value(
        self,
        values: &HashMap<String, HashSet<String>>,
        value: &str,
    ) -> bool {
        let Some(names) = values.get(value) else {
            return false;
        };
        Self::NAMES.into_iter().any(|(suffix, kind)| {
            self == kind
                && names
                    .iter()
                    .any(|name| name.to_ascii_lowercase().ends_with(suffix))
        })
    }
}

impl TypeScriptApplicationState<'_> {
    pub(crate) fn enclosing_enum_name<'a>(
        mut node: tree_sitter::Node<'_>,
        source: &'a str,
    ) -> EnumContext<'a> {
        while let Some(parent) = node.parent() {
            if parent.kind() == "enum_declaration" {
                return match parent
                    .child_by_field_name("name")
                    .and_then(|name| name.utf8_text(source.as_bytes()).ok())
                {
                    Some(name) => EnumContext::Named(name),
                    None => EnumContext::Malformed,
                };
            }
            node = parent;
        }
        EnumContext::Outside
    }
}

impl TypeScriptApplicationState<'_> {
    pub(crate) fn discriminant_name(node: tree_sitter::Node<'_>, source: &str) -> DiscriminantName {
        let name_node = match node.kind() {
            "identifier" => node,
            "member_expression" => match node.child_by_field_name("property") {
                Some(property) => property,
                None => return DiscriminantName::Unrecognized,
            },
            _ => return DiscriminantName::Unrecognized,
        };
        match name_node.utf8_text(source.as_bytes()) {
            Ok(name) => DiscriminantName::from(name),
            Err(_) => DiscriminantName::Unrecognized,
        }
    }
}

pub(crate) enum EnumContext<'source> {
    Named(&'source str),
    Outside,
    Malformed,
}
pub(crate) enum DiscriminantName {
    Recognized(Discriminant),
    Unrecognized,
}

impl From<&str> for DiscriminantName {
    fn from(name: &str) -> Self {
        match Discriminant::NAMES
            .into_iter()
            .find(|&(spelling, _)| spelling == name)
        {
            Some((_, kind)) => Self::Recognized(kind),
            None => Self::Unrecognized,
        }
    }
}

impl DiscriminantName {
    // The variant spelling is reserved for comparisons, not object declarations.
    pub(crate) fn property(name: &str) -> Self {
        match Self::from(name.trim()) {
            Self::Recognized(Discriminant::Variant) | Self::Unrecognized => Self::Unrecognized,
            Self::Recognized(kind) => Self::Recognized(kind),
        }
    }
}
