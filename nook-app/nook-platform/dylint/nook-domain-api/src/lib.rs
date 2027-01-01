#![feature(rustc_private)]
#![feature(coverage_attribute)]
#![warn(unused_extern_crates)]

extern crate rustc_ast;
extern crate rustc_hir;
extern crate rustc_lint;
extern crate rustc_middle;
extern crate rustc_session;
extern crate rustc_span;

use clippy_utils::diagnostics::span_lint_and_help;
use rustc_ast::attr::AttributeExt;
use rustc_hir::def::{DefKind, Res};
use rustc_hir::intravisit::{self, FnKind, Visitor, VisitorExt};
use rustc_hir::{
    AmbigArg, Attribute, CRATE_HIR_ID, FieldDef, FnDecl, ForeignItem, ForeignItemKind, HirId,
    ImplItem, ImplItemKind, Item, ItemKind, Node, PrimTy, QPath, TraitFn, TraitItem, TraitItemKind,
    Ty as HirTy, TyKind as HirTyKind, Variant,
};
use rustc_lint::{LateContext, LateLintPass, LintStore};
use rustc_middle::ty::{self, AssocKind, Ty};
use rustc_session::{Session, declare_lint, declare_lint_pass};
use rustc_span::{
    Span,
    def_id::{DefId, LocalDefId},
    sym,
};

mod boundary_reason;
mod function_ownership;
mod implementation_surface;
mod trusted_value_declarations;
use boundary_reason::{ExpectationReview, ExpectationSite, LintControl};
use implementation_surface::{ImplementationSurface, NumericNewtype, NumericNewtypePrimitive};

dylint_linting::dylint_library!();

declare_lint! {
    /// ### What it does
    ///
    /// Rejects raw numeric primitives in effectively public function parameters,
    /// return types, and struct or enum fields. Numeric types nested in aliases,
    /// tuples, collections, generic contracts, inherited trait methods, and
    /// reachable external reexports are included.
    ///
    /// ### Why is this bad?
    ///
    /// A primitive conveys representation but not domain meaning. Distinct values
    /// such as identifiers, versions, counts, timestamps, and byte payloads can be
    /// exchanged accidentally when their APIs use the same primitive type.
    ///
    /// ### Known problems
    ///
    /// Legitimate serialization, database, and FFI conversion items require a
    /// narrow, reason-bearing `expect` annotation. The companion suppression lint
    /// validates its placement and reason.
    ///
    /// ### Example
    ///
    /// ```rust
    /// pub fn user(id: u64) -> Option<u64> {
    ///     Some(id)
    /// }
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust
    /// pub struct UserId(u64);
    /// pub struct AccountBalance(u64);
    ///
    /// pub fn user(id: UserId) -> Option<AccountBalance> {
    ///     let _ = id;
    ///     None
    /// }
    /// ```
    pub RAW_NUMERIC_PUBLIC_API,
    Allow,
    "raw numeric primitive exposed through an effectively public domain API"
}

declare_lint! {
    /// ### What it does
    ///
    /// Enforces narrow, reason-bearing suppression of `raw_numeric_public_api`.
    /// Suppression is accepted only as an item-level `expect` on a callable,
    /// field, or narrow public re-export and only for serialization, database,
    /// or FFI boundaries.
    ///
    /// ### Why is this bad?
    ///
    /// Broad, unexplained, or unrelated suppression silently weakens the domain
    /// API contract for code that is not an infrastructure boundary.
    pub INVALID_RAW_NUMERIC_API_SUPPRESSION,
    Allow,
    "invalid suppression of raw_numeric_public_api"
}

declare_lint_pass! {
    DomainApi => [RAW_NUMERIC_PUBLIC_API, INVALID_RAW_NUMERIC_API_SUPPRESSION]
}

#[allow(
    clippy::no_mangle_with_rust_abi,
    reason = "Dylint requires this Rust ABI loader entry point"
)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: Dylint loader requires register_lints entrypoint"
    )
)]
#[unsafe(no_mangle)]
pub fn register_lints(session: &Session, lint_store: &mut LintStore) {
    dylint_linting::init_config(session);
    lint_store.register_lints(&[RAW_NUMERIC_PUBLIC_API, INVALID_RAW_NUMERIC_API_SUPPRESSION]);
    lint_store.register_late_lint_pass(Box::new(|_| Box::new(DomainApi)));
    lint_store.register_lints(&[
        function_ownership::UNOWNED_FUNCTION,
        function_ownership::INVALID_UNOWNED_FUNCTION_SUPPRESSION,
    ]);
    lint_store.register_late_lint_pass(Box::new(|_| {
        Box::new(function_ownership::FunctionOwnership)
    }));
    lint_store.register_lints(&[
        trusted_value_declarations::VALIDATED_ID_TRANSPARENT_DESERIALIZE,
        trusted_value_declarations::SECRET_PLAINTEXT_FORMATTING,
        trusted_value_declarations::PUBLIC_UNCHECKED_SECRET_CONSTRUCTOR,
    ]);
    lint_store.register_late_lint_pass(Box::new(|_| {
        Box::new(trusted_value_declarations::TrustedValueDeclarations)
    }));
}

impl<'tcx> LateLintPass<'tcx> for DomainApi {
    fn check_crate(&mut self, cx: &LateContext<'tcx>) {
        BoundarySuppression {
            cx,
            attributes: cx.tcx.hir_krate_attrs(),
            scope: SuppressionScope::Broad,
        }
        .check();
    }

    fn check_mod(
        &mut self,
        cx: &LateContext<'tcx>,
        _module: &'tcx rustc_hir::Mod<'tcx>,
        hir_id: HirId,
    ) {
        if hir_id != CRATE_HIR_ID {
            BoundarySuppression {
                cx,
                attributes: cx.tcx.hir_attrs(hir_id),
                scope: SuppressionScope::Broad,
            }
            .check();
        }
    }

    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        match item.kind {
            ItemKind::Fn { .. } | ItemKind::Mod(..) => {}
            ItemKind::Use(..) => {
                BoundarySuppression {
                    cx,
                    attributes: cx.tcx.hir_attrs(item.hir_id()),
                    scope: SuppressionScope::BoundaryItem,
                }
                .check();
            }
            _ => BoundarySuppression {
                cx,
                attributes: cx.tcx.hir_attrs(item.hir_id()),
                scope: SuppressionScope::Broad,
            }
            .check(),
        }
        if item.span.from_expansion() {
            return;
        }
        let reachable = cx.effective_visibilities.is_reachable(item.owner_id.def_id);
        if reachable
            && matches!(
                item.kind,
                ItemKind::Struct(..)
                    | ItemKind::Enum(..)
                    | ItemKind::Trait { .. }
                    | ItemKind::TyAlias(..)
            )
            && definition_surface_contains_raw(
                cx,
                item.owner_id.def_id.to_def_id(),
                &mut Vec::new(),
            )
        {
            emit_api_diagnostic(cx, item.span, "reachable generic declaration");
        }
        if reachable
            && let ItemKind::Use(path, _) = item.kind
            && path
                .res
                .present_items()
                .filter_map(|res| res.opt_def_id())
                .any(|id| !id.is_local() && external_surface_contains_raw(cx, id, &mut Vec::new()))
        {
            emit_api_diagnostic(cx, path.span, "reachable external reexport");
        }
        if reachable
            && matches!(item.kind, ItemKind::ExternCrate(..))
            && cx
                .tcx
                .extern_mod_stmt_cnum(item.owner_id.def_id)
                .is_some_and(|crate_num| {
                    external_surface_contains_raw(cx, crate_num.as_def_id(), &mut Vec::new())
                })
        {
            emit_api_diagnostic(cx, item.span, "reachable external crate reexport");
        }
        if let ItemKind::Impl(implementation) = &item.kind
            && (local_type_is_reachable(
                cx,
                cx.tcx
                    .type_of(item.owner_id)
                    .instantiate_identity()
                    .skip_normalization(),
            ) || (CanonicalNumericConversion {
                cx,
                impl_id: item.owner_id.def_id.to_def_id(),
            })
            .canonical())
            && (ImplementationSurface {
                cx,
                impl_id: item.owner_id.def_id,
                implementation,
            })
            .exposes_reachable_surface()
        {
            let impl_id = item.owner_id.def_id.to_def_id();
            if definition_surface_contains_raw(cx, impl_id, &mut Vec::new()) {
                emit_api_diagnostic(cx, item.span, "reachable impl generic declaration");
            } else if (ImplementationSurface {
                cx,
                impl_id: item.owner_id.def_id,
                implementation,
            })
            .inherited_surface_contains_raw()
            {
                emit_api_diagnostic(cx, item.span, "reachable inherited trait method");
            }
        }
    }

    fn check_fn(
        &mut self,
        cx: &LateContext<'tcx>,
        _kind: FnKind<'tcx>,
        declaration: &'tcx FnDecl<'tcx>,
        _body: &'tcx rustc_hir::Body<'tcx>,
        span: Span,
        local_def_id: LocalDefId,
    ) {
        let hir_id = cx.tcx.local_def_id_to_hir_id(local_def_id);
        BoundarySuppression {
            cx,
            attributes: cx.tcx.hir_attrs(hir_id),
            scope: SuppressionScope::BoundaryItem,
        }
        .check();
        CallableSurface {
            cx,
            local_def_id,
            span,
            declaration,
        }
        .check();
    }

    fn check_trait_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx TraitItem<'tcx>) {
        match item.kind {
            TraitItemKind::Fn(signature, TraitFn::Required(_)) => {
                BoundarySuppression {
                    cx,
                    attributes: cx.tcx.hir_attrs(item.hir_id()),
                    scope: SuppressionScope::BoundaryItem,
                }
                .check();
                CallableSurface {
                    cx,
                    local_def_id: item.owner_id.def_id,
                    span: item.ident.span,
                    declaration: signature.decl,
                }
                .check();
            }
            TraitItemKind::Fn(_, TraitFn::Provided(_)) => {}
            _ => BoundarySuppression {
                cx,
                attributes: cx.tcx.hir_attrs(item.hir_id()),
                scope: SuppressionScope::Broad,
            }
            .check(),
        }
    }

    fn check_impl_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx ImplItem<'tcx>) {
        if !matches!(item.kind, ImplItemKind::Fn(..)) {
            BoundarySuppression {
                cx,
                attributes: cx.tcx.hir_attrs(item.hir_id()),
                scope: SuppressionScope::Broad,
            }
            .check();
        }
    }

    fn check_foreign_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx ForeignItem<'tcx>) {
        match item.kind {
            ForeignItemKind::Fn(signature, ..) => {
                BoundarySuppression {
                    cx,
                    attributes: cx.tcx.hir_attrs(item.hir_id()),
                    scope: SuppressionScope::BoundaryItem,
                }
                .check();
                CallableSurface {
                    cx,
                    local_def_id: item.owner_id.def_id,
                    span: item.ident.span,
                    declaration: signature.decl,
                }
                .check();
            }
            _ => BoundarySuppression {
                cx,
                attributes: cx.tcx.hir_attrs(item.hir_id()),
                scope: SuppressionScope::Broad,
            }
            .check(),
        }
    }

    fn check_field_def(&mut self, cx: &LateContext<'tcx>, field: &'tcx FieldDef<'tcx>) {
        if !is_struct_or_enum_field(cx, field.hir_id) {
            return;
        }
        BoundarySuppression {
            cx,
            attributes: cx.tcx.hir_attrs(field.hir_id),
            scope: SuppressionScope::BoundaryItem,
        }
        .check();
        if field.span.from_expansion() || !cx.effective_visibilities.is_reachable(field.def_id) {
            return;
        }

        let field_ty = cx
            .tcx
            .type_of(field.def_id)
            .instantiate_identity()
            .skip_normalization();
        let mut visitor = RawNumericHirVisitor(cx, false);
        visitor.visit_ty_unambig(field.ty);
        if contains_raw_numeric(cx, field_ty) || visitor.1 {
            emit_api_diagnostic(cx, field.ty.span, "reachable struct or enum field");
        }
    }

    fn check_variant(&mut self, cx: &LateContext<'tcx>, variant: &'tcx Variant<'tcx>) {
        BoundarySuppression {
            cx,
            attributes: cx.tcx.hir_attrs(variant.hir_id),
            scope: SuppressionScope::Broad,
        }
        .check();
    }
}

fn is_struct_or_enum_field(cx: &LateContext<'_>, hir_id: HirId) -> bool {
    matches!(
        cx.tcx.parent_hir_node(hir_id),
        Node::Variant(_)
            | Node::Item(Item {
                kind: ItemKind::Struct(..),
                ..
            })
    )
}

fn contains_raw_numeric<'tcx>(cx: &LateContext<'tcx>, ty: Ty<'tcx>) -> bool {
    let Ok(normalized) = cx
        .tcx
        .try_normalize_erasing_regions(cx.typing_env(), ty::Unnormalized::new(ty))
    else {
        return unresolved_type_contains_raw(cx, ty);
    };
    let raw_args = |args: ty::GenericArgsRef<'tcx>| {
        args.types()
            .any(|argument| contains_raw_numeric(cx, argument))
    };

    match normalized.kind() {
        ty::Int(_) | ty::Uint(_) | ty::Float(_) => true,
        ty::Adt(_, arguments) => raw_args(arguments),
        ty::FnDef(_, arguments) => raw_args(arguments.skip_binder()),
        ty::Array(element, _)
        | ty::Slice(element)
        | ty::RawPtr(element, _)
        | ty::Ref(_, element, _) => contains_raw_numeric(cx, *element),
        ty::Tuple(elements) => elements
            .iter()
            .any(|element| contains_raw_numeric(cx, element)),
        ty::FnPtr(signature, _) => signature
            .skip_binder()
            .inputs_and_output
            .iter()
            .any(|element| contains_raw_numeric(cx, element)),
        ty::Dynamic(predicates, _) => {
            predicates
                .iter()
                .any(|predicate| match predicate.skip_binder() {
                    ty::ExistentialPredicate::Trait(trait_ref) => raw_args(trait_ref.args),
                    ty::ExistentialPredicate::Projection(projection) => projection
                        .term
                        .as_type()
                        .is_some_and(|term| contains_raw_numeric(cx, term)),
                    ty::ExistentialPredicate::AutoTrait(_) => false,
                })
        }
        ty::Alias(_, alias) => {
            raw_args(alias.args) || alias_bounds_contain_raw(cx, alias, &mut Vec::new())
        }
        _ => false,
    }
}

fn unresolved_type_contains_raw<'tcx>(cx: &LateContext<'tcx>, ty: Ty<'tcx>) -> bool {
    unresolved_type_contains_raw_inner(cx, ty, &mut Vec::new())
}

fn unresolved_type_contains_raw_inner<'tcx>(
    cx: &LateContext<'tcx>,
    ty: Ty<'tcx>,
    stack: &mut Vec<DefId>,
) -> bool {
    match ty.kind() {
        ty::Int(_) | ty::Uint(_) | ty::Float(_) => true,
        ty::FnDef(_, arguments) => unresolved_args_contain_raw(cx, arguments.skip_binder(), stack),
        ty::Adt(_, arguments) => unresolved_args_contain_raw(cx, arguments, stack),
        ty::Array(element, _)
        | ty::Slice(element)
        | ty::RawPtr(element, _)
        | ty::Ref(_, element, _) => unresolved_type_contains_raw_inner(cx, *element, stack),
        ty::Tuple(elements) => elements
            .iter()
            .any(|element| unresolved_type_contains_raw_inner(cx, element, stack)),
        ty::FnPtr(signature, _) => signature
            .skip_binder()
            .inputs_and_output
            .iter()
            .any(|element| unresolved_type_contains_raw_inner(cx, element, stack)),
        ty::Dynamic(predicates, _) => {
            predicates
                .iter()
                .any(|predicate| match predicate.skip_binder() {
                    ty::ExistentialPredicate::Trait(trait_ref) => {
                        unresolved_args_contain_raw(cx, trait_ref.args, stack)
                    }
                    ty::ExistentialPredicate::Projection(projection) => projection
                        .term
                        .as_type()
                        .is_some_and(|term| unresolved_type_contains_raw_inner(cx, term, stack)),
                    ty::ExistentialPredicate::AutoTrait(_) => false,
                })
        }
        ty::Alias(_, alias) => {
            unresolved_args_contain_raw(cx, alias.args, stack)
                || alias_bounds_contain_raw(cx, alias, stack)
        }
        _ => false,
    }
}

fn unresolved_args_contain_raw<'tcx>(
    cx: &LateContext<'tcx>,
    args: ty::GenericArgsRef<'tcx>,
    stack: &mut Vec<DefId>,
) -> bool {
    args.types()
        .any(|argument| unresolved_type_contains_raw_inner(cx, argument, stack))
}

fn alias_bounds_contain_raw<'tcx>(
    cx: &LateContext<'tcx>,
    alias: &ty::AliasTy<'tcx>,
    stack: &mut Vec<DefId>,
) -> bool {
    let def_id = match alias.kind {
        ty::AliasTyKind::Projection { def_id }
        | ty::AliasTyKind::Inherent { def_id }
        | ty::AliasTyKind::Opaque { def_id }
        | ty::AliasTyKind::Free { def_id } => def_id,
    };
    if stack.contains(&def_id) {
        return false;
    }
    stack.push(def_id);
    let found = cx
        .tcx
        .explicit_item_bounds(def_id)
        .iter_instantiated_copied(cx.tcx, alias.args)
        .map(ty::Unnormalized::skip_normalization)
        .any(|(clause, _)| clause_contains_raw(cx, clause, stack));
    stack.pop();
    found
}

fn clause_contains_raw<'tcx>(
    cx: &LateContext<'tcx>,
    clause: ty::Clause<'tcx>,
    stack: &mut Vec<DefId>,
) -> bool {
    match clause.kind().skip_binder() {
        ty::ClauseKind::Trait(predicate) => {
            predicate
                .trait_ref
                .args
                .types()
                .any(|ty| unresolved_type_contains_raw_inner(cx, ty, stack))
                || named_trait_contains_raw(cx, predicate.def_id(), predicate.trait_ref.args, stack)
        }
        ty::ClauseKind::Projection(predicate) => {
            predicate
                .projection_term
                .args
                .types()
                .any(|ty| unresolved_type_contains_raw_inner(cx, ty, stack))
                || predicate
                    .term
                    .as_type()
                    .is_some_and(|ty| unresolved_type_contains_raw_inner(cx, ty, stack))
        }
        ty::ClauseKind::TypeOutlives(predicate) => {
            unresolved_type_contains_raw_inner(cx, predicate.0, stack)
        }
        ty::ClauseKind::HostEffect(predicate) => {
            predicate
                .trait_ref
                .args
                .types()
                .any(|ty| unresolved_type_contains_raw_inner(cx, ty, stack))
                || named_trait_contains_raw(cx, predicate.def_id(), predicate.trait_ref.args, stack)
        }
        _ => false,
    }
}

fn named_trait_contains_raw<'tcx>(
    cx: &LateContext<'tcx>,
    def_id: DefId,
    args: ty::GenericArgsRef<'tcx>,
    stack: &mut Vec<DefId>,
) -> bool {
    if stack.contains(&def_id) {
        return false;
    }
    stack.push(def_id);
    let found = cx
        .tcx
        .explicit_implied_clauses_of(def_id)
        .iter_instantiated_copied(cx.tcx, args)
        .map(ty::Unnormalized::skip_normalization)
        .any(|(clause, _)| clause_contains_raw(cx, clause, stack));
    stack.pop();
    found
}

fn definition_surface_contains_raw(
    cx: &LateContext<'_>,
    def_id: DefId,
    stack: &mut Vec<DefId>,
) -> bool {
    let args = ty::GenericArgs::identity_for_item(cx.tcx, def_id);
    instantiated_definition_surface_contains_raw(cx, def_id, args, stack)
}

fn instantiated_definition_surface_contains_raw<'tcx>(
    cx: &LateContext<'tcx>,
    def_id: DefId,
    args: ty::GenericArgsRef<'tcx>,
    stack: &mut Vec<DefId>,
) -> bool {
    let defaults = cx.tcx.generics_of(def_id).own_params.iter().any(|param| {
        !matches!(param.kind, ty::GenericParamDefKind::Const { .. })
            && param.default_value(cx.tcx).is_some_and(|value| {
                contains_raw_numeric(
                    cx,
                    value
                        .instantiate(cx.tcx, args)
                        .skip_normalization()
                        .expect_ty(),
                )
            })
    });
    defaults
        || cx
            .tcx
            .explicit_clauses_of(def_id)
            .instantiate_own(cx.tcx, args)
            .any(|(clause, _)| clause_contains_raw(cx, clause.skip_normalization(), stack))
        || (cx.tcx.def_kind(def_id) == DefKind::Trait
            && cx
                .tcx
                .associated_items(def_id)
                .in_definition_order()
                .any(|item| {
                    matches!(item.kind, AssocKind::Type { .. })
                        && associated_type_surface_contains_raw(cx, item.def_id, stack)
                }))
}

fn associated_type_surface_contains_raw(
    cx: &LateContext<'_>,
    def_id: DefId,
    stack: &mut Vec<DefId>,
) -> bool {
    definition_surface_contains_raw(cx, def_id, stack)
        || cx
            .tcx
            .explicit_item_bounds(def_id)
            .iter_identity_copied()
            .map(ty::Unnormalized::skip_normalization)
            .any(|(clause, _)| clause_contains_raw(cx, clause, stack))
        || (cx.tcx.defaultness(def_id).has_value()
            && contains_raw_numeric(
                cx,
                cx.tcx
                    .type_of(def_id)
                    .instantiate_identity()
                    .skip_normalization(),
            ))
}

fn callable_surface_contains_raw(cx: &LateContext<'_>, def_id: DefId) -> bool {
    let args = ty::GenericArgs::identity_for_item(cx.tcx, def_id);
    instantiated_callable_surface_contains_raw(cx, def_id, args)
}

fn instantiated_callable_surface_contains_raw<'tcx>(
    cx: &LateContext<'tcx>,
    def_id: DefId,
    args: ty::GenericArgsRef<'tcx>,
) -> bool {
    cx.tcx
        .fn_sig(def_id)
        .instantiate(cx.tcx, args)
        .skip_binder()
        .inputs_and_output
        .iter()
        .any(|ty| contains_raw_numeric(cx, ty))
        || instantiated_definition_surface_contains_raw(cx, def_id, args, &mut Vec::new())
}

fn external_surface_contains_raw(
    cx: &LateContext<'_>,
    def_id: DefId,
    seen: &mut Vec<DefId>,
) -> bool {
    if seen.contains(&def_id) {
        return false;
    }
    seen.push(def_id);
    match cx.tcx.def_kind(def_id) {
        DefKind::Fn | DefKind::AssocFn => callable_surface_contains_raw(cx, def_id),
        DefKind::Struct | DefKind::Enum => {
            definition_surface_contains_raw(cx, def_id, &mut Vec::new())
                || cx.tcx.adt_def(def_id).all_fields().any(|field| {
                    cx.tcx.visibility(field.did).is_public()
                        && contains_raw_numeric(
                            cx,
                            cx.tcx
                                .type_of(field.did)
                                .instantiate_identity()
                                .skip_normalization(),
                        )
                })
                || cx.tcx.inherent_impls(def_id).iter().any(|impl_id| {
                    definition_surface_contains_raw(cx, *impl_id, &mut Vec::new())
                        || cx
                            .tcx
                            .associated_items(*impl_id)
                            .in_definition_order()
                            .any(|item| {
                                matches!(item.kind, AssocKind::Fn { .. })
                                    && cx.tcx.visibility(item.def_id).is_public()
                                    && callable_surface_contains_raw(cx, item.def_id)
                            })
                })
        }
        DefKind::Trait => {
            definition_surface_contains_raw(cx, def_id, &mut Vec::new())
                || cx
                    .tcx
                    .associated_items(def_id)
                    .in_definition_order()
                    .any(|item| {
                        matches!(item.kind, AssocKind::Fn { .. })
                            && callable_surface_contains_raw(cx, item.def_id)
                    })
        }
        DefKind::TyAlias => {
            definition_surface_contains_raw(cx, def_id, &mut Vec::new())
                || contains_raw_numeric(
                    cx,
                    cx.tcx
                        .type_of(def_id)
                        .instantiate_identity()
                        .skip_normalization(),
                )
        }
        DefKind::Mod => cx.tcx.module_children(def_id).iter().any(|child| {
            child.vis.is_public()
                && child
                    .res
                    .opt_def_id()
                    .is_some_and(|id| external_surface_contains_raw(cx, id, seen))
        }),
        _ => false,
    }
}

fn local_type_is_reachable(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    match ty.kind() {
        ty::Adt(adt, _) if adt.did().is_local() => cx
            .effective_visibilities
            .is_reachable(adt.did().expect_local()),
        ty::Adt(adt, args) if adt.is_fundamental() => {
            args.types().any(|ty| local_type_is_reachable(cx, ty))
        }
        ty::Ref(_, inner, _) => local_type_is_reachable(cx, *inner),
        _ => false,
    }
}

struct RawNumericHirVisitor<'a, 'tcx>(&'a LateContext<'tcx>, bool);

impl<'tcx> Visitor<'tcx> for RawNumericHirVisitor<'_, 'tcx> {
    fn visit_ty(&mut self, hir_ty: &'tcx HirTy<'tcx, AmbigArg>) {
        let raw = match hir_ty.kind {
            HirTyKind::Path(QPath::Resolved(_, path)) => match path.res {
                Res::PrimTy(PrimTy::Int(_) | PrimTy::Uint(_) | PrimTy::Float(_)) => true,
                Res::Def(DefKind::TyAlias, id) => contains_raw_numeric(
                    self.0,
                    self.0
                        .tcx
                        .type_of(id)
                        .instantiate_identity()
                        .skip_normalization(),
                ),
                _ => false,
            },
            _ => false,
        };
        if raw {
            self.1 = true;
        } else {
            intravisit::walk_ty(self, hir_ty);
        }
    }
}

fn declaration_contains_raw_numeric<'tcx>(
    cx: &LateContext<'tcx>,
    declaration: &'tcx FnDecl<'tcx>,
) -> bool {
    let mut visitor = RawNumericHirVisitor(cx, false);
    visitor.visit_fn_decl(declaration);
    visitor.1
}

struct CallableSurface<'cx, 'tcx> {
    cx: &'cx LateContext<'tcx>,
    local_def_id: LocalDefId,
    span: Span,
    declaration: &'tcx FnDecl<'tcx>,
}
impl CallableSurface<'_, '_> {
    fn check(self) {
        let Self {
            cx,
            local_def_id,
            span,
            declaration,
        } = self;
        if span.from_expansion() || !cx.effective_visibilities.is_reachable(local_def_id) {
            return;
        }
        if cx
            .tcx
            .impl_of_assoc(local_def_id.to_def_id())
            .is_some_and(|impl_id| (CanonicalNumericConversion { cx, impl_id }).canonical())
        {
            return;
        }

        let signature = cx.tcx.fn_sig(local_def_id).instantiate_identity();
        let signature = signature.skip_binder();
        let def_id = local_def_id.to_def_id();
        if signature
            .inputs_and_output
            .iter()
            .any(|ty| contains_raw_numeric(cx, ty))
            || declaration_contains_raw_numeric(cx, declaration)
            || definition_surface_contains_raw(cx, def_id, &mut Vec::new())
        {
            let diagnostic_span = cx.tcx.def_ident_span(local_def_id).unwrap_or(span);
            emit_api_diagnostic(cx, diagnostic_span, "reachable function signature");
        }
    }
}

struct CanonicalNumericConversion<'cx, 'tcx> {
    cx: &'cx LateContext<'tcx>,
    impl_id: DefId,
}
impl CanonicalNumericConversion<'_, '_> {
    fn canonical(self) -> bool {
        let Self { cx, impl_id } = self;
        let Some(trait_ref) = cx.tcx.impl_opt_trait_ref(impl_id) else {
            return false;
        };
        let trait_ref = trait_ref.instantiate_identity().skip_normalization();
        if !cx.tcx.is_diagnostic_item(sym::From, trait_ref.def_id) {
            return false;
        }

        let mut types = trait_ref.args.types();
        let (Some(target), Some(source), None) = (types.next(), types.next(), types.next()) else {
            return false;
        };
        [(target, source), (source, target)]
            .into_iter()
            .any(|(ty, counterpart)| {
                matches!(
                    NumericNewtypePrimitive::from(NumericNewtype { cx, ty }),
                    NumericNewtypePrimitive::Numeric(primitive) if primitive == counterpart
                )
            })
    }
}

#[derive(Clone, Copy)]
enum SuppressionScope {
    BoundaryItem,
    Broad,
}

impl From<SuppressionScope> for ExpectationSite {
    fn from(scope: SuppressionScope) -> Self {
        match scope {
            SuppressionScope::BoundaryItem => Self::NumericBoundary,
            SuppressionScope::Broad => Self::Blanket,
        }
    }
}

struct BoundarySuppression<'cx, 'tcx> {
    cx: &'cx LateContext<'tcx>,
    attributes: &'cx [Attribute],
    scope: SuppressionScope,
}
impl BoundarySuppression<'_, '_> {
    fn check(self) {
        for attribute in self.attributes {
            self.check_attribute(attribute);
        }
    }

    fn check_attribute(&self, attribute: &Attribute) {
        if !attribute_mentions_api_lint(attribute) || attribute.span().from_expansion() {
            return;
        }
        let problem = match LintControl::from(attribute) {
            LintControl::Enforcement => return,
            LintControl::Allow => "use `expect`, not `allow`, for a reviewed boundary exception",
            LintControl::Expect(expectation) => match expectation.review(self.scope.into()) {
                ExpectationReview::Justified => return,
                ExpectationReview::Blanket => {
                    "crate, module, type, variant, and other blanket expectations are forbidden"
                }
                ExpectationReview::MissingReason => "a nonempty boundary reason must be present",
                ExpectationReview::WrongBoundary => {
                    "reason must identify exactly a serialization, database, or FFI boundary"
                }
            },
        };

        let diagnostic_span = attribute.path_span().unwrap_or_else(|| attribute.span());
        span_lint_and_help(
            self.cx,
            INVALID_RAW_NUMERIC_API_SUPPRESSION,
            diagnostic_span,
            "invalid suppression of `raw_numeric_public_api`",
            None,
            problem,
        );
    }
}

fn attribute_mentions_api_lint(attribute: &Attribute) -> bool {
    attribute.meta_item_list().is_some_and(|items| {
        items.iter().any(|item| {
            item.meta_item().is_some_and(|meta| {
                meta.path
                    .segments
                    .last()
                    .is_some_and(|segment| segment.ident.name.as_str() == "raw_numeric_public_api")
            })
        })
    })
}

fn emit_api_diagnostic(cx: &LateContext<'_>, span: Span, boundary: &str) {
    span_lint_and_help(
        cx,
        RAW_NUMERIC_PUBLIC_API,
        span,
        format!("raw numeric primitive exposed in {boundary}"),
        None,
        "introduce a named domain type, or use a validated item-level expectation at a serialization, database, or FFI boundary",
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn ui() {
        use dylint_testing::ui::Test as UiTest;

        UiTest::src_base(env!("CARGO_PKG_NAME"), "ui")
            .rustc_flags([
                "--edition=2024",
                "--warn=raw_numeric_public_api",
                "--warn=invalid_raw_numeric_api_suppression",
            ])
            .run();
    }
}
