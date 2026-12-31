use super::boundary_reason::{ExpectationReview, ExpectationSite, LintControl};
use clippy_utils::{diagnostics::span_lint_and_help, is_test_function};
use rustc_ast::attr::AttributeExt;
use rustc_hir::{Attribute, HirId, Item, ItemKind, Node, def::DefKind};
use rustc_lint::{LateContext, LateLintPass};
use rustc_session::{declare_lint, declare_lint_pass};
use rustc_span::Span;

declare_lint! {
    /// Detects authored free functions, including private and nested definitions.
    /// An owning type states where an operation belongs; semantic cohesion and
    /// valid typestate transitions still require domain review.
    /// Compiler entrypoints, test modules, registered tests, and external macro
    /// output have external owners. Required standalone callbacks need a checked
    /// expectation.
    pub UNOWNED_FUNCTION,
    Allow,
    "authored function has no struct, enum, or trait owner"
}

declare_lint! {
    /// Requires a free-function `expect` with a concrete FFI or framework reason.
    /// Blanket allowances and expectations on any other scope are forbidden.
    pub INVALID_UNOWNED_FUNCTION_SUPPRESSION,
    Allow,
    "invalid suppression of unowned_function"
}

declare_lint_pass! {
    FunctionOwnership => [UNOWNED_FUNCTION, INVALID_UNOWNED_FUNCTION_SUPPRESSION]
}

#[derive(Clone, Copy)]
struct FunctionOwnershipRequest<'cx, 'tcx> {
    cx: &'cx LateContext<'tcx>,
    item_hir_id: HirId,
}

#[derive(Clone, Copy)]
struct SourceScanRequest<'cx, 'tcx> {
    cx: &'cx LateContext<'tcx>,
    span: Span,
}

struct FunctionCandidate<'cx, 'tcx> {
    cx: &'cx LateContext<'tcx>,
    item: &'tcx Item<'tcx>,
}

enum FunctionSite {
    Exempt,
    Authored(AuthoredFunction),
}

struct AuthoredFunction {
    hir_id: HirId,
    name: Span,
}

impl FunctionOwnership {
    fn is_test_code(request: FunctionOwnershipRequest<'_, '_>) -> bool {
        Self::has_test_configuration_before(SourceScanRequest {
            cx: request.cx,
            span: request.cx.tcx.hir_span(request.item_hir_id),
        }) || request
            .cx
            .tcx
            .hir_parent_iter(request.item_hir_id)
            .any(|(_, node)| match node {
                Node::Item(item) => Self::has_test_configuration_before(SourceScanRequest {
                    cx: request.cx,
                    span: item.span,
                }),
                _ => false,
            })
    }

    fn has_test_configuration_before(request: SourceScanRequest<'_, '_>) -> bool {
        let source_file = request
            .cx
            .tcx
            .sess
            .source_map()
            .lookup_char_pos(request.span.lo())
            .file;
        let Some(source) = source_file.src.as_deref() else {
            return false;
        };
        let offset = (request.span.lo() - source_file.start_pos).0 as usize;
        let Some(prefix) = source.get(..offset) else {
            return false;
        };
        for line in prefix.lines().rev().take(16) {
            let line = line.trim();
            if line.is_empty() || line.starts_with("//") {
                continue;
            }
            if line.starts_with("#[") {
                if Self::is_test_only_configuration(line) {
                    return true;
                }
                continue;
            }
            break;
        }
        false
    }

    fn is_test_only_configuration(line: &str) -> bool {
        let Some(predicate) = line
            .strip_prefix("#[cfg(")
            .and_then(|line| line.strip_suffix(")]"))
        else {
            return false;
        };
        let predicate = predicate.trim();
        if predicate == "test" {
            return true;
        }
        let Some(inner) = predicate
            .strip_prefix("all(")
            .and_then(|predicate| predicate.strip_suffix(')'))
        else {
            return false;
        };
        inner.split(',').map(str::trim).any(|term| term == "test")
            && inner
                .split(',')
                .map(str::trim)
                .all(|term| !term.starts_with("not(") && !term.starts_with("any("))
    }

    fn has_unowned_function_attribute(request: FunctionOwnershipRequest<'_, '_>) -> bool {
        request
            .cx
            .tcx
            .hir_attrs(request.item_hir_id)
            .iter()
            .any(Self::mentions_lint)
    }
}

impl From<FunctionCandidate<'_, '_>> for FunctionSite {
    fn from(FunctionCandidate { cx, item }: FunctionCandidate<'_, '_>) -> Self {
        let ItemKind::Fn { ident, .. } = item.kind else {
            return FunctionSite::Exempt;
        };
        let def_id = item.owner_id.def_id;
        let request = FunctionOwnershipRequest {
            cx,
            item_hir_id: item.hir_id(),
        };
        // Only a module-level function can be a registered test. A nested
        // helper can shadow the name of a generated test descriptor.
        match item.span {
            span if span.in_external_macro(cx.tcx.sess.source_map()) => FunctionSite::Exempt,
            _ if cx
                .tcx
                .entry_fn(())
                .is_some_and(|(entry, _)| entry == def_id.to_def_id()) =>
            {
                FunctionSite::Exempt
            }
            _ if FunctionOwnership::is_test_code(request)
                && !FunctionOwnership::has_unowned_function_attribute(request) =>
            {
                FunctionSite::Exempt
            }
            _ if cx.tcx.def_kind(cx.tcx.parent(def_id.to_def_id())) == DefKind::Mod
                && is_test_function(cx.tcx, def_id) =>
            {
                FunctionSite::Exempt
            }
            _ => FunctionSite::Authored(AuthoredFunction {
                hir_id: item.hir_id(),
                name: ident.span,
            }),
        }
    }
}

impl FunctionOwnership {
    fn expectation_site(cx: &LateContext<'_>) -> ExpectationSite {
        let Node::Item(item) = cx.tcx.hir_node(cx.last_node_with_lint_attrs) else {
            return ExpectationSite::Blanket;
        };
        match FunctionSite::from(FunctionCandidate { cx, item }) {
            FunctionSite::Authored(_) => ExpectationSite::FreeFunction,
            FunctionSite::Exempt => ExpectationSite::Blanket,
        }
    }

    fn mentions_lint(attribute: &Attribute) -> bool {
        attribute.meta_item_list().is_some_and(|items| {
            items.iter().any(|item| {
                item.meta_item().is_some_and(|meta| {
                    meta.path
                        .segments
                        .last()
                        .is_some_and(|segment| segment.ident.name.as_str() == "unowned_function")
                })
            })
        })
    }
}

impl AuthoredFunction {
    fn diagnose(self, cx: &LateContext<'_>) {
        // A boundary exception belongs only to the function carrying it.
        match cx
            .tcx
            .lint_level_spec_at_node(UNOWNED_FUNCTION, self.hir_id)
            .lint_id()
        {
            Some(expectation) if expectation.hir_id != self.hir_id => span_lint_and_help(
                cx,
                INVALID_UNOWNED_FUNCTION_SUPPRESSION,
                self.name,
                "inherited suppression of `unowned_function`",
                None,
                "move this function to its owning type or give this required callback its own boundary expectation",
            ),
            Some(_) | None => {}
        }
        span_lint_and_help(
            cx,
            UNOWNED_FUNCTION,
            self.name,
            "authored function has no struct, enum, or trait owner",
            None,
            "move the operation to its meaningful owning type; required standalone callbacks need a boundary expectation",
        );
    }
}

impl<'tcx> LateLintPass<'tcx> for FunctionOwnership {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        if let FunctionSite::Authored(function) = FunctionSite::from(FunctionCandidate { cx, item })
        {
            function.diagnose(cx);
        }
    }

    fn check_attribute(&mut self, cx: &LateContext<'tcx>, attribute: &'tcx Attribute) {
        if !Self::mentions_lint(attribute)
            || attribute.span().in_external_macro(cx.tcx.sess.source_map())
        {
            return;
        }
        let problem = match LintControl::from(attribute) {
            LintControl::Enforcement => return,
            LintControl::Allow => "use `expect`, not `allow`, for a required standalone callback",
            LintControl::Expect(expectation) => {
                let site = Self::expectation_site(cx);
                match expectation.review(site) {
                    ExpectationReview::Justified => return,
                    ExpectationReview::Blanket => {
                        "expectations must be on an authored free function requiring a boundary exception"
                    }
                    ExpectationReview::MissingReason => {
                        "a nonempty boundary reason must be present"
                    }
                    ExpectationReview::WrongBoundary => {
                        "reason must name a concrete `FFI boundary:` or `framework boundary:`"
                    }
                }
            }
        };
        span_lint_and_help(
            cx,
            INVALID_UNOWNED_FUNCTION_SUPPRESSION,
            attribute.path_span().unwrap_or_else(|| attribute.span()),
            "invalid suppression of `unowned_function`",
            None,
            problem,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::FunctionOwnership;

    #[test]
    fn test_only_configuration_requires_positive_test_gate() {
        assert!(FunctionOwnership::is_test_only_configuration(
            "#[cfg(test)]"
        ));
        assert!(FunctionOwnership::is_test_only_configuration(
            "#[cfg(all(test, feature = \"fixtures\"))]"
        ));
        assert!(!FunctionOwnership::is_test_only_configuration(
            "#[cfg(not(test))]"
        ));
        assert!(!FunctionOwnership::is_test_only_configuration(
            "#[cfg(any(test, feature = \"fixtures\"))]"
        ));
        assert!(!FunctionOwnership::is_test_only_configuration(
            "#[cfg_attr(test, allow(dead_code))]"
        ));
    }
}
