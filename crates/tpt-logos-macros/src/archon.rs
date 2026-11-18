//! `#[logos::prove_archon(cap = "...")]` — capability coverage obligations.
//!
//! The macro asks the active [`CapabilityContext`] whether the named capability
//! covers the required rights. The default context is a conservative static
//! policy (`logos.caps` + `LOGOS_CAPS`); `tpt-archon` can supply its own model
//! through the trait. A denied check is a compile error, never a warning.

use proc_macro2::TokenStream;

use tpt_logos_core::capability::{
    parse_rights, CapabilityContext, CapabilityVerdict, PolicyContext,
};
use tpt_logos_core::proof::ProofStatus;

use crate::common::{fail_tokens, parse_name_values, proof, string_value};

pub fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    match expand_inner(attr, &item) {
        Ok(()) => item,
        Err(message) => fail_tokens(message, item),
    }
}

fn expand_inner(attr: TokenStream, item: &TokenStream) -> Result<(), String> {
    let function = super::common::FnLike::parse(item.clone())
        .map_err(|error| format!("tpt-logos `prove_archon` requires a function: {error}"))?;
    let name = function.name();

    let values = parse_name_values(attr)
        .map_err(|error| format!("tpt-logos `prove_archon` on `{name}`: {error}"))?;

    let mut capability: Option<String> = None;
    let mut required: Vec<String> = Vec::new();
    let mut target: Option<String> = None;

    for value in values {
        let key = value
            .path
            .get_ident()
            .map(ToString::to_string)
            .ok_or_else(|| {
                format!(
                    "tpt-logos `prove_archon` on `{name}`: expected `key = \"value\"` arguments"
                )
            })?;
        match key.as_str() {
            "cap" | "capability" => capability = string_value(&value.value),
            "requires" => {
                let raw = string_value(&value.value).ok_or_else(|| {
                    format!(
                        "tpt-logos `prove_archon` on `{name}`: `requires` must be a string, \
                         e.g. requires = \"READ,WRITE\""
                    )
                })?;
                required.extend(parse_rights(&raw));
            }
            "target" => {
                target = string_value(&value.value);
            }
            other => {
                return Err(format!(
                    "tpt-logos `prove_archon` on `{name}`: unknown argument `{other}`. \
                     Supported: cap = \"...\", requires = \"...\", target = \"...\""
                ))
            }
        }
    }

    let Some(capability) = capability.filter(|cap| !cap.trim().is_empty()) else {
        return Err(format!(
            "tpt-logos `prove_archon` on `{name}`: missing `cap = \"...\"` \
             (for example cap = \"READ_WRITE\")"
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
            Ok(())
        }
        CapabilityVerdict::Denied { reason } => Err(format!(
            "tpt-logos `prove_archon` on `{name}`: capability proof failed.\n{reason}\n\
             Declare custom capabilities in `logos.caps` or `LOGOS_CAPS`."
        )),
    }
}
