//! `#[logos::rewrite]` — compile-time algebraic equivalence proofs.
//!
//! Every `assert_eq!(lhs, rhs)` inside the annotated function is translated to
//! the math language and proved by equality saturation. The function is emitted
//! unchanged (with unused-variable warnings suppressed), so it can also be
//! called at runtime as documentation of the identity.

use std::time::Duration;

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Expr, ImplItemFn, ItemFn};

use tpt_logos_core::proof::ProofStatus;
use tpt_logos_rewrite::{check_rust_equivalence, Limits};

use crate::common::{fail_tokens, parse_name_values, proof, render, stream_span, EqArgs};

pub fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    match expand_inner(attr, item.clone()) {
        Ok((tokens, is_method)) => crate::tracking::append(tokens, is_method, &[]),
        Err(error) => fail_tokens(error, item),
    }
}

fn expand_inner(
    attr: TokenStream,
    item: TokenStream,
) -> Result<(TokenStream, bool), syn::Error> {
    let mut free: Option<ItemFn> = syn::parse2(item.clone()).ok();
    let mut method: Option<ImplItemFn> = if free.is_none() {
        syn::parse2(item.clone()).ok()
    } else {
        None
    };
    let (name, block) = match (&free, &method) {
        (Some(item), _) => (item.sig.ident.to_string(), &*item.block),
        (_, Some(item)) => (item.sig.ident.to_string(), &item.block),
        _ => {
            return Err(syn::Error::new(
                stream_span(&item),
                "tpt-logos `rewrite` can only be applied to functions or inherent methods",
            ))
        }
    };
    let is_method = method.is_some();

    verify(attr, &name, block)?;

    if let Some(item) = free.as_mut() {
        item.attrs
            .push(syn::parse_quote!(#[allow(unused_variables)]));
        Ok((quote!(#item), is_method))
    } else if let Some(item) = method.as_mut() {
        item.attrs
            .push(syn::parse_quote!(#[allow(unused_variables)]));
        Ok((quote!(#item), is_method))
    } else {
        Ok((item, is_method))
    }
}

fn verify(attr: TokenStream, name: &str, block: &syn::Block) -> Result<(), syn::Error> {
    let limits = parse_limits(attr, name)?;

    let mut collector = AssertCollector::default();
    collector.visit_block(block);
    if let Some(error) = collector.error {
        return Err(syn::Error::new(
            error.span(),
            format!("tpt-logos `rewrite` on `{name}`: could not parse assert_eq!: {error}"),
        ));
    }
    if collector.assertions.is_empty() {
        return Err(syn::Error::new(
            block.span(),
            format!(
                "tpt-logos `rewrite` on `{name}`: expected at least one \
                 `assert_eq!(lhs, rhs)` proving an algebraic identity"
            ),
        ));
    }

    for (index, (lhs, rhs, span)) in collector.assertions.iter().enumerate() {
        let label = format!("rewrite:{name}#{index}");
        match check_rust_equivalence(lhs, rhs, limits) {
            Ok((outcome, lowered_lhs, lowered_rhs)) => {
                if outcome.proved {
                    proof(
                        ProofStatus::Passed,
                        &label,
                        &format!("{} ≡ {}", lowered_lhs, lowered_rhs),
                    );
                } else {
                    let reason = outcome.failure_message(&lowered_lhs, &lowered_rhs);
                    proof(ProofStatus::Failed, &label, &reason);
                    return Err(syn::Error::new(
                        *span,
                        format!(
                            "tpt-logos `rewrite` on `{name}`: assertion #{} failed.\n\
                             Left:  {}\nRight: {}\n{reason}",
                            index + 1,
                            render(lhs),
                            render(rhs)
                        ),
                    ));
                }
            }
            Err(error) => {
                proof(ProofStatus::Failed, &label, &error);
                return Err(syn::Error::new(
                    *span,
                    format!(
                        "tpt-logos `rewrite` on `{name}`: assertion #{} could not be translated: {error}\n\
                         Left:  {}\nRight: {}",
                        index + 1,
                        render(lhs),
                        render(rhs)
                    ),
                ));
            }
        }
    }

    Ok(())
}

fn parse_limits(attr: TokenStream, name: &str) -> Result<Limits, syn::Error> {
    if attr.is_empty() {
        return Ok(Limits::default());
    }
    let mut limits = Limits::default();
    for value in parse_name_values(attr).map_err(|error| {
        syn::Error::new(
            error.span(),
            format!("tpt-logos `rewrite` on `{name}`: {error}"),
        )
    })? {
        let key = value
            .path
            .get_ident()
            .map(ToString::to_string)
            .ok_or_else(|| {
                syn::Error::new(
                    value.path.span(),
                    format!("tpt-logos `rewrite` on `{name}`: expected `key = value` arguments"),
                )
            })?;
        let number = crate::common::int_value(&value.value).ok_or_else(|| {
            syn::Error::new(
                value.value.span(),
                format!("tpt-logos `rewrite` on `{name}`: `{key}` must be a non-negative integer"),
            )
        })?;
        match key.as_str() {
            "nodes" | "node_limit" => {
                if number == 0 {
                    return Err(syn::Error::new(
                        value.value.span(),
                        format!(
                            "tpt-logos `rewrite` on `{name}`: node limit must be greater than zero"
                        ),
                    ));
                }
                limits.node_limit = number as usize;
            }
            "iters" | "iter_limit" | "iterations" => {
                if number == 0 {
                    return Err(syn::Error::new(
                        value.value.span(),
                        format!(
                            "tpt-logos `rewrite` on `{name}`: iteration limit must be greater than zero"
                        ),
                    ));
                }
                limits.iter_limit = number as usize;
            }
            "time_ms" | "time_limit_ms" => {
                if number == 0 {
                    return Err(syn::Error::new(
                        value.value.span(),
                        format!(
                            "tpt-logos `rewrite` on `{name}`: time limit must be greater than zero"
                        ),
                    ));
                }
                limits.time_limit = Duration::from_millis(number);
            }
            other => {
                return Err(syn::Error::new(
                    value.path.span(),
                    format!(
                        "tpt-logos `rewrite` on `{name}`: unknown option `{other}`. \
                         Supported: nodes = N, iters = N, time_ms = N"
                    ),
                ))
            }
        }
    }
    Ok(limits)
}

#[derive(Default)]
struct AssertCollector {
    assertions: Vec<(Expr, Expr, Span)>,
    error: Option<syn::Error>,
}

impl<'ast> Visit<'ast> for AssertCollector {
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let is_assert_eq = node
            .path
            .segments
            .last()
            .map(|segment| segment.ident == "assert_eq")
            .unwrap_or(false);
        if !is_assert_eq {
            return;
        }
        match syn::parse2::<EqArgs>(node.tokens.clone()) {
            Ok(args) => self.assertions.push((args.lhs, args.rhs, node.span())),
            Err(error) => {
                if self.error.is_none() {
                    self.error = Some(error);
                }
            }
        }
    }
}
