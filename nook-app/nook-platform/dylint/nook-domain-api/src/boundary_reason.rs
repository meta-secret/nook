//! Declared boundary justification in a lint attribute.
use rustc_hir::Attribute;
use rustc_span::sym;

pub(super) enum BoundaryReason {
    Undeclared,
    Declared(Boundary),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Boundary {
    Serialization,
    Database,
    Ffi,
    Framework,
    Invalid,
}

impl From<&str> for Boundary {
    fn from(reason: &str) -> Self {
        let Some((category, detail)) = reason.split_once(':') else {
            return Self::Invalid;
        };
        if detail.trim().is_empty() {
            return Self::Invalid;
        }
        match category {
            "serialization boundary" => Self::Serialization,
            "database boundary" => Self::Database,
            "FFI boundary" => Self::Ffi,
            "framework boundary" => Self::Framework,
            _ => Self::Invalid,
        }
    }
}

impl From<&Attribute> for BoundaryReason {
    fn from(attribute: &Attribute) -> Self {
        let Some(items) = attribute.meta_item_list() else {
            return Self::Undeclared;
        };
        for item in items {
            if let Some(meta) = item.meta_item()
                && meta.has_name(sym::reason)
                && let Some(reason) = meta.value_str()
            {
                return Self::Declared(Boundary::from(reason.as_str()));
            }
        }
        Self::Undeclared
    }
}

#[cfg(test)]
mod tests {
    use super::Boundary;

    #[test]
    fn categories_require_exact_names_and_concrete_details() {
        assert_eq!(
            Boundary::from("serialization boundary: wire"),
            Boundary::Serialization
        );
        assert_eq!(Boundary::from("database boundary: row"), Boundary::Database);
        assert_eq!(Boundary::from("FFI boundary: JsValue"), Boundary::Ffi);
        assert_eq!(
            Boundary::from("framework boundary: test::run"),
            Boundary::Framework
        );
        for invalid in [
            "ffi boundary: call",
            "database boundary",
            "FFI boundary:  ",
            "other: x",
        ] {
            assert_eq!(Boundary::from(invalid), Boundary::Invalid);
        }
    }
}
