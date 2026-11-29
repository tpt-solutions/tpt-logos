//! `#[logos::refine(...)]` — compile-time refinement obligations.
//!
//! Preconditions are checked for consistency and postconditions (`ensures`) are
//! proved against the function's tail expression. The function itself is emitted
//! unchanged: there is zero runtime representation of the proof.

use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::{Span, TokenStream};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Block, Expr, FnArg, ImplItemFn, ItemFn, Pat, Stmt, Token, Type};

use tpt_logos_core::engine::predicate::{Intermediate, Lowerer};
use tpt_logos_core::engine::smt::{Expect, SmtQuery, Sort};
use tpt_logos_core::{ConstResolver, PointerWidth};

use crate::common::{discharge_obligation, fail_tokens, is_integer_type, render, stream_span};

/// What the macro needs to know after a successful expansion.
struct Expansion {
    is_method: bool,
    /// `LOGOS_CONST_*` names that must invalidate the build when they change.
    extra_env: Vec<String>,
}

pub fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    match expand_inner(attr, &item) {
        Ok(expansion) => {
            crate::tracking::append(item, expansion.is_method, &expansion.extra_env)
        }
        Err(error) => fail_tokens(error, item),
    }
}

fn expand_inner(attr: TokenStream, item: &TokenStream) -> Result<Expansion, syn::Error> {
    let (name, signature, block, is_method) = parse_function(item)?;

    let exprs = parse_predicates(attr.clone())?;
    if exprs.is_empty() {
        return Err(syn::Error::new(
            stream_span(&attr),
            format!(
                "tpt-logos `refine` on `{name}`: expected at least one predicate, e.g. #[refine(len > 0)]"
            ),
        ));
    }

    let mut preconditions = Vec::new();
    let mut postconditions = Vec::new();
    for expr in exprs {
        if let Some(inner) = unwrap_ensures(&expr) {
            postconditions.extend(inner);
        } else {
            preconditions.push(expr);
        }
    }

    let consts = ConstResolver::from_environment().map_err(|error| {
        syn::Error::new(
            stream_span(&attr),
            format!("tpt-logos `refine` on `{name}`: {error}"),
        )
    })?;
    let params = collect_params(&signature);

    // Fail-closed name resolution: every free name must be a parameter, a known
    // constant, or `self`.
    let mut pre_paths = PathCollector::default();
    for predicate in &preconditions {
        pre_paths.visit_expr(predicate);
    }
    validate_paths(&pre_paths.paths, &params, &consts, false).map_err(|error| {
        syn::Error::new(
            error.span(),
            format!("tpt-logos `refine` on `{name}`: {error}"),
        )
    })?;
    let mut extra_env = tracked_env_names(&pre_paths.paths, &params);

    let mut lowerer = Lowerer::new(&consts);
    let mut premises = Vec::new();
    for predicate in &preconditions {
        premises.push(lowerer.lower_predicate(predicate).map_err(|error| {
            syn::Error::new(
                error.span,
                format!(
                    "tpt-logos `refine` on `{name}`: {error}\nPredicate: {}",
                    render(predicate)
                ),
            )
        })?);
    }

    let bounds = param_bounds(&params, consts.pointer_width()).map_err(|error| {
        syn::Error::new(
            error.span(),
            format!("tpt-logos `refine` on `{name}`: {error}"),
        )
    })?;
    let ret_bounds = return_type_bounds(&signature, consts.pointer_width()).map_err(|error| {
        syn::Error::new(
            error.span(),
            format!("tpt-logos `refine` on `{name}`: {error}"),
        )
    })?;

    // Tier 1/2: the refinement set must have a model.
    let mut consistency = SmtQuery::new(format!("refine:{name}:pre")).expect(Expect::Sat);
    declare_params(&mut consistency, &params);
    for (param, (low, high)) in &bounds {
        consistency.assert(format!("(>= {param} {low})"));
        consistency.assert(format!("(<= {param} {high})"));
    }
    for premise in &premises {
        consistency.assert(premise.clone());
    }
    lowerer.apply_declarations(&mut consistency);

    let options = tpt_logos_core::DischargeOptions::default();
    let anchor = preconditions
        .first()
        .map(|expr| expr.span())
        .unwrap_or_else(Span::call_site);
    let report = discharge_obligation(&consistency, &options).map_err(|error| {
        syn::Error::new(anchor, format!("tpt-logos `refine` on `{name}`: {error}"))
    })?;
    if !report.passed() {
        return Err(syn::Error::new(
            anchor,
            format!(
                "tpt-logos `refine` on `{name}`: {}",
                report.failure_message()
            ),
        ));
    }

    // Postconditions: prove that the returned expression satisfies `ensures`.
    if !postconditions.is_empty() {
        let post_env = prove_postconditions(
            &name,
            &block,
            &params,
            &consts,
            &bounds,
            ret_bounds,
            &premises,
            &postconditions,
            &mut lowerer,
        )?;
        extra_env.extend(post_env);
    }

    extra_env.sort();
    extra_env.dedup();
    Ok(Expansion {
        is_method,
        extra_env,
    })
}

#[allow(clippy::too_many_arguments)]
fn prove_postconditions(
    name: &str,
    block: &Block,
    params: &BTreeMap<String, Type>,
    consts: &ConstResolver,
    bounds: &BTreeMap<String, (i128, i128)>,
    ret_bounds: Option<(i128, i128)>,
    premises: &[String],
    postconditions: &[Expr],
    lowerer: &mut Lowerer<'_>,
) -> Result<Vec<String>, syn::Error> {
    let body = tail_expression(block).map_err(|error| {
        syn::Error::new(
            error.span(),
            format!("tpt-logos `refine` on `{name}`: {error}"),
        )
    })?;
    let body_span = body.span();
    let post_anchor = postconditions
        .first()
        .map(|expr| expr.span())
        .unwrap_or_else(Span::call_site);

    // `ensures` clauses get the same fail-closed name resolution as
    // preconditions. `result`/`ret` are bound to the body below.
    let mut post_paths = PathCollector::default();
    for postcondition in postconditions {
        post_paths.visit_expr(postcondition);
    }
    validate_paths(&post_paths.paths, params, consts, true).map_err(|error| {
        syn::Error::new(
            error.span(),
            format!("tpt-logos `refine` on `{name}`: {error}"),
        )
    })?;
    let extra_env = tracked_env_names(&post_paths.paths, params);

    let mut body_paths = PathCollector::default();
    body_paths.visit_expr(body);
    validate_paths(&body_paths.paths, params, consts, false).map_err(|error| {
        syn::Error::new(
            error.span(),
            format!("tpt-logos `refine` on `{name}`: {error}"),
        )
    })?;

    let (body_term, mut intermediates) = lowerer.lower_tracked(body).map_err(|error| {
        syn::Error::new(
            error.span,
            format!(
                "tpt-logos `refine` on `{name}`: `ensures` needs an arithmetic tail expression, \
                 but the body could not be translated: {error}\nBody: {}",
                render(body)
            ),
        )
    })?;
    // Post-order lowering means the last entry is the whole body, which the
    // existing return-range obligation already checks.
    intermediates.pop();

    // Rust integer arithmetic can panic or wrap. Prove the returned term fits
    // the function's return type before assuming that range in the `ensures`
    // query. This is what catches `x + 1` at `i64::MAX`.
    if let Some((min, max)) = ret_bounds {
        if body_term.sort != Sort::Int {
            return Err(syn::Error::new(
                body_span,
                format!(
                    "tpt-logos `refine` on `{name}`: the function returns an integer type, but the \
                     tail expression is not arithmetic, so its range cannot be checked.\nBody: {}",
                    render(body)
                ),
            ));
        }
        let mut range = SmtQuery::new(format!("refine:{name}:range")).expect(Expect::Unsat);
        declare_params(&mut range, params);
        for (param, (low, high)) in bounds {
            range.assert(format!("(>= {param} {low})"));
            range.assert(format!("(<= {param} {high})"));
        }
        for premise in premises {
            range.assert(premise.clone());
        }
        range.assert(format!(
            "(or (< {} {min}) (> {} {max}))",
            body_term.text, body_term.text
        ));
        lowerer.apply_declarations(&mut range);

        let report = discharge_obligation(&range, &tpt_logos_core::DischargeOptions::default())
            .map_err(|error| {
                syn::Error::new(
                    body_span,
                    format!("tpt-logos `refine` on `{name}`: {error}"),
                )
            })?;
        if !report.passed() {
            return Err(syn::Error::new(
                body_span,
                format!(
                    "tpt-logos `refine` on `{name}`: the returned expression is not provably within \
                     the return type's range [{min}, {max}]. Add a precondition that rules out \
                     overflow, or use checked/saturating arithmetic.\nBody: {}",
                    render(body)
                ),
            ));
        }
    }

    // Each arithmetic subexpression is evaluated before the final value, so it
    // must fit the return type too. `(x + 1) - 1` fits at `x == i64::MAX`, but
    // the inner `x + 1` does not.
    prove_intermediate_ranges(
        name,
        &intermediates,
        params,
        bounds,
        ret_bounds,
        premises,
        lowerer,
    )?;

    let body_text = body_term.text.clone();
    lowerer.bind("result", body_term.clone());
    lowerer.bind("ret", body_term);

    let mut governed = SmtQuery::new(format!("refine:{name}:ensures")).expect(Expect::Unsat);
    declare_params(&mut governed, params);
    for (param, (low, high)) in bounds {
        governed.assert(format!("(>= {param} {low})"));
        governed.assert(format!("(<= {param} {high})"));
    }
    for premise in premises {
        governed.assert(premise.clone());
    }
    if let Some((min, max)) = ret_bounds {
        governed.assert(format!("(>= {body_text} {min})"));
        governed.assert(format!("(<= {body_text} {max})"));
    }
    for postcondition in postconditions {
        let lowered = lowerer.lower_predicate(postcondition).map_err(|error| {
            syn::Error::new(
                error.span,
                format!(
                    "tpt-logos `refine` on `{name}`: invalid `ensures` clause: {error}\nClause: {}",
                    render(postcondition)
                ),
            )
        })?;
        governed.assert(format!("(not {lowered})"));
    }
    lowerer.apply_declarations(&mut governed);

    let report = discharge_obligation(&governed, &tpt_logos_core::DischargeOptions::default())
        .map_err(|error| {
            syn::Error::new(
                post_anchor,
                format!("tpt-logos `refine` on `{name}`: {error}"),
            )
        })?;
    if !report.passed() {
        return Err(syn::Error::new(
            post_anchor,
            format!(
                "tpt-logos `refine` on `{name}`: `ensures` did not verify.\n{}",
                report.failure_message()
            ),
        ));
    }
    Ok(extra_env)
}

/// Prove that every arithmetic subexpression fits the return type's range.
///
/// The check is separate from the final-value check so the diagnostic can point
/// at the exact subexpression that overflows. Results are deduplicated by their
/// SMT term to avoid repeated solver calls for identical subexpressions.
#[allow(clippy::too_many_arguments)]
fn prove_intermediate_ranges(
    name: &str,
    intermediates: &[Intermediate],
    params: &BTreeMap<String, Type>,
    bounds: &BTreeMap<String, (i128, i128)>,
    ret_bounds: Option<(i128, i128)>,
    premises: &[String],
    lowerer: &mut Lowerer<'_>,
) -> Result<(), syn::Error> {
    let Some((min, max)) = ret_bounds else {
        return Ok(());
    };
    let mut seen = BTreeSet::new();
    for (index, intermediate) in intermediates.iter().enumerate() {
        if !seen.insert(intermediate.text.clone()) {
            continue;
        }
        let mut range =
            SmtQuery::new(format!("refine:{name}:intermediate:{index}")).expect(Expect::Unsat);
        declare_params(&mut range, params);
        for (param, (low, high)) in bounds {
            range.assert(format!("(>= {param} {low})"));
            range.assert(format!("(<= {param} {high})"));
        }
        for premise in premises {
            range.assert(premise.clone());
        }
        range.assert(format!(
            "(or (< {} {min}) (> {} {max}))",
            intermediate.text, intermediate.text
        ));
        lowerer.apply_declarations(&mut range);

        let report = discharge_obligation(&range, &tpt_logos_core::DischargeOptions::default())
            .map_err(|error| {
                syn::Error::new(
                    intermediate.span,
                    format!("tpt-logos `refine` on `{name}`: {error}"),
                )
            })?;
        if !report.passed() {
            return Err(syn::Error::new(
                intermediate.span,
                format!(
                    "tpt-logos `refine` on `{name}`: the intermediate expression `{}` is not \
                     provably within the return type's range [{min}, {max}]. Rust evaluates it \
                     before the function returns, so it can panic or wrap even when the final \
                     value fits. Add a precondition that bounds the operands, or use \
                     checked/saturating arithmetic.",
                    intermediate.source
                ),
            ));
        }
    }
    Ok(())
}

fn parse_function(
    item: &TokenStream,
) -> Result<(String, syn::Signature, Block, bool), syn::Error> {
    if let Ok(item) = syn::parse2::<ItemFn>(item.clone()) {
        return Ok((item.sig.ident.to_string(), item.sig, *item.block, false));
    }
    if let Ok(item) = syn::parse2::<ImplItemFn>(item.clone()) {
        return Ok((item.sig.ident.to_string(), item.sig, item.block, true));
    }
    Err(syn::Error::new(
        stream_span(item),
        "tpt-logos `refine` can only be applied to functions or inherent methods",
    ))
}

fn parse_predicates(attr: TokenStream) -> Result<Vec<Expr>, syn::Error> {
    let parser = Punctuated::<Expr, Token![,]>::parse_terminated;
    let exprs = parser.parse2(attr).map_err(|error| {
        syn::Error::new(
            error.span(),
            format!("tpt-logos `refine` could not parse predicates: {error}"),
        )
    })?;
    Ok(exprs.into_iter().collect())
}

/// `ensures(p1, p2)` (or `post(...)`) unwraps into multiple predicates.
fn unwrap_ensures(expr: &Expr) -> Option<Vec<Expr>> {
    let Expr::Call(call) = expr else {
        return None;
    };
    let Expr::Path(path) = call.func.as_ref() else {
        return None;
    };
    let segment = path.path.segments.last()?;
    let name = segment.ident.to_string();
    if name != "ensures" && name != "post" {
        return None;
    }
    Some(call.args.iter().cloned().collect())
}

fn collect_params(signature: &syn::Signature) -> BTreeMap<String, Type> {
    let mut params = BTreeMap::new();
    for input in &signature.inputs {
        if let FnArg::Typed(typed) = input {
            if let Pat::Ident(pat) = typed.pat.as_ref() {
                params.insert(pat.ident.to_string(), (*typed.ty).clone());
            }
        }
    }
    params
}

fn declare_params(query: &mut SmtQuery, params: &BTreeMap<String, Type>) {
    for (name, ty) in params {
        if is_integer_type(ty) {
            query.declare_int(name.clone());
        }
    }
}

/// Type-driven bounds make the proof model closer to Rust semantics.
fn param_bounds(
    params: &BTreeMap<String, Type>,
    pointer_width: PointerWidth,
) -> Result<BTreeMap<String, (i128, i128)>, syn::Error> {
    let mut bounds = BTreeMap::new();
    for (name, ty) in params {
        if let Some(bound) = integer_type_bounds(ty, &format!("parameter `{name}`"), pointer_width)?
        {
            bounds.insert(name.clone(), bound);
        }
    }
    Ok(bounds)
}

/// The range of the declared return type, when it is an integer.
fn return_type_bounds(
    signature: &syn::Signature,
    pointer_width: PointerWidth,
) -> Result<Option<(i128, i128)>, syn::Error> {
    match &signature.output {
        syn::ReturnType::Default => Ok(None),
        syn::ReturnType::Type(_, ty) => integer_type_bounds(ty, "return type", pointer_width),
    }
}

/// Bounds for the integer types the engine can represent in `i128`.
///
/// `u128` is rejected explicitly: `u128::MAX as i128` is `-1`, which would
/// produce a contradictory `[0, -1]` range and either reject every obligation
/// or (worse) hide the problem in a later query.
fn integer_type_bounds(
    ty: &Type,
    context: &str,
    pointer_width: PointerWidth,
) -> Result<Option<(i128, i128)>, syn::Error> {
    let Type::Path(path) = ty else {
        return Ok(None);
    };
    let Some(segment) = path.path.segments.last() else {
        return Ok(None);
    };
    let bounds = match segment.ident.to_string().as_str() {
        "u8" => Some((0, u8::MAX as i128)),
        "u16" => Some((0, u16::MAX as i128)),
        "u32" => Some((0, u32::MAX as i128)),
        "u64" => Some((0, u64::MAX as i128)),
        "u128" => {
            return Err(syn::Error::new(
                ty.span(),
                format!(
                    "{context} uses `u128`, which is not supported by the current integer model: \
                     u128::MAX does not fit in the engine's bound representation. Use `u64` or \
                     `i128`, or move the proof behind a helper that takes a bounded integer."
                ),
            ))
        }
        "usize" => Some((0, pointer_width.usize_max())),
        "i8" => Some((i8::MIN as i128, i8::MAX as i128)),
        "i16" => Some((i16::MIN as i128, i16::MAX as i128)),
        "i32" => Some((i32::MIN as i128, i32::MAX as i128)),
        "i64" => Some((i64::MIN as i128, i64::MAX as i128)),
        "i128" => Some((i128::MIN, i128::MAX)),
        "isize" => Some((pointer_width.isize_min(), pointer_width.isize_max())),
        _ => None,
    };
    Ok(bounds)
}

fn tail_expression(block: &Block) -> Result<&Expr, syn::Error> {
    match block.stmts.as_slice() {
        [Stmt::Expr(expr, None)] => Ok(expr),
        [Stmt::Expr(Expr::Return(ret), _)] => ret.expr.as_deref().ok_or_else(|| {
            syn::Error::new(block.span(), "`ensures` cannot verify a bare `return;`")
        }),
        _ => Err(syn::Error::new(
            block.span(),
            "`ensures` verification requires a body consisting of a single \
             tail expression or `return <expr>;`. Move logic into a helper and assert the \
             postcondition there, or use Tier 3 `cargo logos verify`.",
        )),
    }
}

#[derive(Default)]
struct PathCollector {
    paths: Vec<(Vec<String>, Span)>,
}

impl<'ast> Visit<'ast> for PathCollector {
    fn visit_expr_path(&mut self, node: &'ast syn::ExprPath) {
        if node.qself.is_none() {
            let segments: Vec<String> = node
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            if !segments.is_empty() {
                self.paths.push((segments, node.span()));
            }
        }
    }

    // A call's function path is not a value; only its arguments matter.
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        for arg in &node.args {
            self.visit_expr(arg);
        }
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        self.visit_expr(&node.receiver);
        for arg in &node.args {
            self.visit_expr(arg);
        }
    }

    fn visit_expr_field(&mut self, node: &'ast syn::ExprField) {
        self.visit_expr(&node.base);
    }
}

fn validate_paths(
    paths: &[(Vec<String>, Span)],
    params: &BTreeMap<String, Type>,
    consts: &ConstResolver,
    allow_result: bool,
) -> Result<(), syn::Error> {
    for (segments, span) in paths {
        if segments.len() == 1 {
            let name = &segments[0];
            if name == "self" || (allow_result && (name == "result" || name == "ret")) {
                continue;
            }
            if let Some(ty) = params.get(name) {
                if !is_integer_type(ty) {
                    return Err(syn::Error::new(
                        *span,
                        format!(
                            "refinement predicates may only mention integer parameters, \
                             but `{name}` has a non-integer type. Give the predicate an integer \
                             view (for example `{name}_len`) or move the proof to a helper."
                        ),
                    ));
                }
                continue;
            }
            if consts.resolve(name).is_some() {
                continue;
            }
            return Err(syn::Error::new(
                *span,
                format!(
                    "`{name}` in a refinement predicate is neither a function parameter \
                     nor a known constant. Declare it in `logos.consts` (NAME = value) or in the \
                     `LOGOS_CONST_{name}` environment variable."
                ),
            ));
        }
        if consts.resolve_primitive(segments).is_none() {
            return Err(syn::Error::new(
                *span,
                format!(
                    "unknown qualified name `{}` in a refinement predicate; declare the \
                     final segment in `logos.consts` or `LOGOS_CONST_*`.",
                    segments.join("::")
                ),
            ));
        }
    }
    Ok(())
}

/// Environment variables that can change how a free name resolves.
///
/// Emitting `option_env!` for them in the generated code makes Cargo rebuild the
/// crate when a `LOGOS_CONST_*` value changes, even though the source did not.
fn tracked_env_names(
    paths: &[(Vec<String>, Span)],
    params: &BTreeMap<String, Type>,
) -> Vec<String> {
    let mut names = Vec::new();
    for (segments, _) in paths {
        if segments.len() == 1 {
            let name = &segments[0];
            if name == "self"
                || name == "result"
                || name == "ret"
                || params.contains_key(name)
            {
                continue;
            }
            names.push(format!("LOGOS_CONST_{name}"));
        } else {
            names.push(format!(
                "LOGOS_CONST_{}",
                segments.join("_").to_uppercase()
            ));
            if let Some(last) = segments.last() {
                names.push(format!("LOGOS_CONST_{last}"));
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    fn host_width() -> PointerWidth {
        PointerWidth::host()
    }

    #[test]
    fn rejects_u128_parameters() {
        let item: ItemFn = parse_quote!(
            fn wide(x: u128) -> u128 {
                x
            }
        );
        let params = collect_params(&item.sig);
        let error = param_bounds(&params, host_width()).unwrap_err().to_string();
        assert!(error.contains("u128"), "{error}");
    }

    #[test]
    fn bounds_known_integer_types() {
        let item: ItemFn = parse_quote!(
            fn sample(x: i64, y: u8) -> u16 {
                y as u16
            }
        );
        let params = collect_params(&item.sig);
        let bounds = param_bounds(&params, host_width()).unwrap();
        assert_eq!(bounds["x"], (i64::MIN as i128, i64::MAX as i128));
        assert_eq!(bounds["y"], (0, u8::MAX as i128));
        assert_eq!(
            return_type_bounds(&item.sig, host_width()).unwrap(),
            Some((0, u16::MAX as i128))
        );
    }

    #[test]
    fn usize_bounds_follow_the_configured_width() {
        let item: ItemFn = parse_quote!(
            fn sample(x: usize) -> isize {
                x as isize
            }
        );
        let params = collect_params(&item.sig);
        let narrow = PointerWidth::new(32).unwrap();
        let bounds = param_bounds(&params, narrow).unwrap();
        assert_eq!(bounds["x"], (0, u32::MAX as i128));
        assert_eq!(
            return_type_bounds(&item.sig, narrow).unwrap(),
            Some((i32::MIN as i128, i32::MAX as i128))
        );
    }

    #[test]
    fn rejects_u128_return_types() {
        let item: ItemFn = parse_quote!(
            fn wide(x: u64) -> u128 {
                x as u128
            }
        );
        let error = return_type_bounds(&item.sig, host_width())
            .unwrap_err()
            .to_string();
        assert!(error.contains("u128"), "{error}");
    }

    #[test]
    fn tracks_constants_used_by_predicates() {
        let item: ItemFn = parse_quote!(
            fn sample(x: i64) -> i64 {
                x
            }
        );
        let params = collect_params(&item.sig);
        let mut paths = PathCollector::default();
        paths.visit_expr(&parse_quote!(x <= MAX_DIM));
        paths.visit_expr(&parse_quote!(i64::MAX >= x));
        let names = tracked_env_names(&paths.paths, &params);
        assert!(names.contains(&"LOGOS_CONST_MAX_DIM".to_string()));
        assert!(names.contains(&"LOGOS_CONST_I64_MAX".to_string()));
        assert!(!names.contains(&"LOGOS_CONST_x".to_string()));
    }
}
