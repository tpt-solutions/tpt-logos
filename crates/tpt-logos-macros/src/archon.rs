//! `#[logos::prove_archon(cap = "...")]` — capability coverage obligations.
//!
//! The macro asks the active [`CapabilityContext`] whether the named capability
//! covers the required rights. The default context is a conservative static
//! policy (`logos.caps` + `LOGOS_CAPS`); `tpt-archon` can supply its own model
//! through the trait. A denied check is a compile error, never a warning.

use proc_macro2::{Span, TokenStream};
use syn::spanned::Spanned;

use tpt_logos_core::capability::{
    parse_rights, CapabilityContext, CapabilityVerdict, PolicyContext,
};
use tpt_logos_core::proof::ProofStatus;

use crate::common::{fail_tokens, parse_name_values, proof, stream_span, string_value};

pub fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    match expand_inner(attr, &item) {
        Ok(is_method) => crate::tracking::append(item, is_method, &[]),
        Err(error) => fail_tokens(error, item),
    }
}

fn expand_inner(attr: TokenStream, item: &TokenStream) -> Result<bool, syn::Error> {
    let function = super::common::FnLike::parse(item.clone()).map_err(|error| {
        syn::Error::new(
            error.span(),
            format!("tpt-logos `prove_archon` requires a function: {error}"),
        )
    })?;
    let name = function.name();
    let is_method = matches!(&function, super::common::FnLike::Method(_));

    let values = parse_name_values(attr.clone()).map_err(|error| {
        syn::Error::new(
            error.span(),
            format!("tpt-logos `prove_archon` on `{name}`: {error}"),
        )
    })?;

    let mut capability: Option<String> = None;
    let mut capability_span: Option<Span> = None;
    let mut required: Vec<String> = Vec::new();
    let mut target: Option<String> = None;

    for value in values {
        let key = value
            .path
            .get_ident()
            .map(ToString::to_string)
            .ok_or_else(|| {
                syn::Error::new(
                    value.path.span(),
                    format!(
                        "tpt-logos `prove_archon` on `{name}`: expected `key = \"value\"` arguments"
                    ),
                )
            })?;
        match key.as_str() {
            "cap" | "capability" => {
                let raw = string_value(&value.value).ok_or_else(|| {
                    syn::Error::new(
                        value.value.span(),
                        format!(
                            "tpt-logos `prove_archon` on `{name}`: `{key}` must be a string, \
                             e.g. cap = \"READ_WRITE\""
                        ),
                    )
                })?;
                capability = Some(raw);
                capability_span = Some(value.value.span());
            }
            "requires" => {
                let raw = string_value(&value.value).ok_or_else(|| {
                    syn::Error::new(
                        value.value.span(),
                        format!(
                            "tpt-logos `prove_archon` on `{name}`: `requires` must be a string, \
                             e.g. requires = \"READ,WRITE\""
                        ),
                    )
                })?;
                required.extend(parse_rights(&raw));
            }
            "target" => {
                target = Some(string_value(&value.value).ok_or_else(|| {
                    syn::Error::new(
                        value.value.span(),
                        format!("tpt-logos `prove_archon` on `{name}`: `target` must be a string"),
                    )
                })?);
            }
            other => {
                return Err(syn::Error::new(
                    value.path.span(),
                    format!(
                        "tpt-logos `prove_archon` on `{name}`: unknown argument `{other}`. \
                         Supported: cap = \"...\", requires = \"...\", target = \"...\""
                    ),
                ))
            }
        }
    }

    let Some(capability) = capability.filter(|cap| !cap.trim().is_empty()) else {
        return Err(syn::Error::new(
            stream_span(&attr),
            format!(
                "tpt-logos `prove_archon` on `{name}`: missing `cap = \"...\"` \
                 (for example cap = \"READ_WRITE\")"
            ),
        ));
    };

    let context = PolicyContext::from_environment();
    match context.check(&capability, &required, target.as_deref()) {
        CapabilityVerdict::Granted { rights } => {
            proof(
                ProofStatus::Passed,
                &format!("archon:{name}"),
                &format!("capability `{capability}` grants [{}]", rights.join(",")),
            );
            Ok(is_method)
        }
        CapabilityVerdict::Denied { reason } => Err(syn::Error::new(
            capability_span.unwrap_or_else(|| stream_span(&attr)),
            format!(
                "tpt-logos `prove_archon` on `{name}`: capability proof failed.\n{reason}\n\
                 Declare custom capabilities in `logos.caps` or `LOGOS_CAPS`."
            ),
        )),
    }
}
