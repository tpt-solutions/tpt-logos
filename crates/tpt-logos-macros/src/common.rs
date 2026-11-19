//! Shared helpers for the tpt-logos procedural macros.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{Expr, ItemFn, Lit, MetaNameValue, Token, Type};

use tpt_logos_core::engine::discharge::{discharge, DischargeOptions, DischargeReport};
use tpt_logos_core::engine::smt::SmtQuery;
use tpt_logos_core::oracle::{eve_prune_enabled, VerificationOracle};
use tpt_logos_core::proof::{record, ProofStatus};
use tpt_logos_core::CommandOracle;

/// Emit a `compile_error!` at the error's span, followed by the original item,
/// so downstream errors are not hidden by the missing item.
pub fn fail_tokens(error: syn::Error, item: TokenStream) -> TokenStream {
    let compile_error = error.to_compile_error();
    quote! {
        #compile_error
        #item
    }
}

/// The span of a token stream, or the call site when it is empty.
pub fn stream_span(stream: &TokenStream) -> Span {
    stream
        .clone()
        .into_iter()
        .next()
        .map(|token| token.span())
        .unwrap_or_else(Span::call_site)
}

/// Parse `name = value` attribute arguments.
pub fn parse_name_values(attr: TokenStream) -> Result<Vec<MetaNameValue>, syn::Error> {
    let parser = Punctuated::<MetaNameValue, Token![,]>::parse_terminated;
    parser
        .parse2(attr)
        .map(|values| values.into_iter().collect())
}

/// Extract a string value from `name = "..."`.
pub fn string_value(value: &syn::Expr) -> Option<String> {
    match value {
        Expr::Lit(lit) => match &lit.lit {
            Lit::Str(text) => Some(text.value()),
            _ => None,
        },
        _ => None,
    }
}

/// Extract an integer value from `name = 123` or `name = "123"`.
pub fn int_value(value: &syn::Expr) -> Option<u64> {
    match value {
        Expr::Lit(lit) => match &lit.lit {
            Lit::Int(int) => int.base10_parse::<u64>().ok(),
            Lit::Str(text) => text.value().parse::<u64>().ok(),
            _ => None,
        },
        _ => None,
    }
}

/// Integer parameter types understood by the SMT bridge.
pub fn is_integer_type(ty: &Type) -> bool {
    let Type::Path(path) = ty else {
        return false;
    };
    let Some(segment) = path.path.segments.last() else {
        return false;
    };
    matches!(
        segment.ident.to_string().as_str(),
        "usize"
            | "isize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
    )
}

/// Name of a free function.
pub fn free_fn_name(item: &ItemFn) -> String {
    item.sig.ident.to_string()
}

/// Name of an inherent method.
pub fn method_name(item: &syn::ImplItemFn) -> String {
    item.sig.ident.to_string()
}

/// Record a proof outcome, ignoring logging failures.
pub fn proof(status: ProofStatus, label: &str, detail: &str) {
    record(status, label, detail);
}

/// Render an expression for a diagnostic.
pub fn render(expr: &Expr) -> String {
    use quote::ToTokens;
    expr.to_token_stream()
        .to_string()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse `assert_eq!` arguments, allowing an optional trailing message.
pub struct EqArgs {
    pub lhs: Expr,
    pub rhs: Expr,
}

impl syn::parse::Parse for EqArgs {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let args = Punctuated::<Expr, Token![,]>::parse_terminated(input)?;
        let mut iter = args.into_iter();
        let lhs = iter.next().ok_or_else(|| {
            syn::Error::new(Span::call_site(), "assert_eq! needs a left-hand side")
        })?;
        let rhs = iter.next().ok_or_else(|| {
            syn::Error::new(Span::call_site(), "assert_eq! needs a right-hand side")
        })?;
        Ok(Self { lhs, rhs })
    }
}

/// Parse a token stream into an item function, falling back to an impl method.
pub enum FnLike {
    Free(ItemFn),
    Method(syn::ImplItemFn),
}

impl FnLike {
    pub fn parse(tokens: TokenStream) -> Result<Self, syn::Error> {
        if let Ok(item) = syn::parse2::<ItemFn>(tokens.clone()) {
            return Ok(FnLike::Free(item));
        }
        syn::parse2::<syn::ImplItemFn>(tokens).map(FnLike::Method)
    }

    pub fn name(&self) -> String {
        match self {
            FnLike::Free(item) => free_fn_name(item),
            FnLike::Method(item) => method_name(item),
        }
    }
}

/// Run a discharge, wiring in the Tier 2 command oracle when enabled.
///
/// Keeping the concrete oracle in this helper avoids a borrow-checker edge case
/// around dropping `Box<dyn Trait>` while its borrow is still live.
pub fn discharge_obligation(
    query: &SmtQuery,
    options: &DischargeOptions,
) -> Result<DischargeReport, String> {
    let mut oracle = if eve_prune_enabled() {
        CommandOracle::from_env()
    } else {
        None
    };
    let oracle_ref: Option<&mut dyn VerificationOracle> = oracle
        .as_mut()
        .map(|oracle| oracle as &mut dyn VerificationOracle);
    discharge(query, options, oracle_ref)
}
