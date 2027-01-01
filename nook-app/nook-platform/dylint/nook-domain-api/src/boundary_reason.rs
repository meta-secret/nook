//! Only checked, item-scoped expectations may justify an exception.
use rustc_hir::Attribute;
use rustc_span::sym;

pub(super) enum LintControl<'a> {
    Enforcement,
    Allow,
    Expect(Expectation<'a>),
}

pub(super) struct Expectation<'a> {
    attribute: &'a Attribute,
}

impl<'a> From<&'a Attribute> for LintControl<'a> {
    fn from(attribute: &'a Attribute) -> Self {
        match attribute {
            attr if attr.has_name(sym::allow) => Self::Allow,
            attr if attr.has_name(sym::expect) => Self::Expect(Expectation { attribute }),
            _ => Self::Enforcement,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum ExpectationSite {
    NumericBoundary,
    FreeFunction,
    Blanket,
}

pub(super) enum ExpectationReview {
    Justified,
    Blanket,
    MissingReason,
    WrongBoundary,
}

impl Expectation<'_> {
    pub(super) fn review(self, site: ExpectationSite) -> ExpectationReview {
        let reason = match site {
            ExpectationSite::Blanket => return ExpectationReview::Blanket,
            ExpectationSite::NumericBoundary | ExpectationSite::FreeFunction => {
                BoundaryReason::from(self.attribute)
            }
        };
        match reason {
            BoundaryReason::Undeclared => ExpectationReview::MissingReason,
            BoundaryReason::Declared(Boundary::Ffi) => ExpectationReview::Justified,
            BoundaryReason::Declared(Boundary::Serialization | Boundary::Database)
                if matches!(site, ExpectationSite::NumericBoundary) =>
            {
                ExpectationReview::Justified
            }
            BoundaryReason::Declared(Boundary::Framework)
                if matches!(site, ExpectationSite::FreeFunction) =>
            {
                ExpectationReview::Justified
            }
            BoundaryReason::Malformed
            | BoundaryReason::Declared(
                Boundary::Serialization | Boundary::Database | Boundary::Framework,
            ) => ExpectationReview::WrongBoundary,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum BoundaryReason {
    Undeclared,
    Malformed,
    Declared(Boundary),
}

#[derive(Debug, PartialEq, Eq)]
enum Boundary {
    Serialization,
    Database,
    Ffi,
    Framework,
}

impl From<&str> for BoundaryReason {
    fn from(reason: &str) -> Self {
        let Some((category, detail)) = reason.split_once(':') else {
            return Self::Malformed;
        };
        match category {
            _ if detail.trim().is_empty() => Self::Malformed,
            "serialization boundary" => Self::Declared(Boundary::Serialization),
            "database boundary" => Self::Declared(Boundary::Database),
            "FFI boundary" => Self::Declared(Boundary::Ffi),
            "framework boundary" => Self::Declared(Boundary::Framework),
            _ => Self::Malformed,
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
                return Self::from(reason.as_str());
            }
        }
        Self::Undeclared
    }
}

#[cfg(test)]
mod tests {
    use super::{Boundary, BoundaryReason};

    #[test]
    fn categories_require_exact_names_and_concrete_details() {
        assert_eq!(
            BoundaryReason::from("serialization boundary: wire"),
            BoundaryReason::Declared(Boundary::Serialization)
        );
        assert_eq!(
            BoundaryReason::from("database boundary: row"),
            BoundaryReason::Declared(Boundary::Database)
        );
        assert_eq!(
            BoundaryReason::from("FFI boundary: JsValue"),
            BoundaryReason::Declared(Boundary::Ffi)
        );
        assert_eq!(
            BoundaryReason::from("framework boundary: test::run"),
            BoundaryReason::Declared(Boundary::Framework)
        );
        for invalid in [
            "ffi boundary: call",
            "database boundary",
            "FFI boundary:  ",
            "other: x",
        ] {
            assert_eq!(BoundaryReason::from(invalid), BoundaryReason::Malformed);
        }
    }
}
