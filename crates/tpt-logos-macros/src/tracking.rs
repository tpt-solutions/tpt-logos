//! Compile-time dependencies on tpt-logos configuration.
//!
//! Cargo only rebuilds a crate when one of its source files changes. A
//! `logos.consts` or `logos.caps` edit does not, so an incremental build could
//! reuse macro expansions produced with the old configuration. The generated
//! code below creates real file and environment dependencies, which rustc
//! records in its dep-info and Cargo uses for rebuild decisions.
//!
//! The emitted items are inert: a private associated const (for methods) or an
//! anonymous module const (for free functions). They are optimized away and add
//! no runtime representation.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::LitStr;

/// Process-wide counter so multiple attributes on one method get distinct
/// associated const names.
static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Environment variables that can change verification without touching source.
const CONFIG_ENV: &[&str] = &[
    "LOGOS_CACHE",
    "LOGOS_CAPS",
    "LOGOS_EVE_PRUNE",
    "LOGOS_NO_CACHE",
    "LOGOS_ORACLE_CMD",
    "LOGOS_POINTER_WIDTH",
    "LOGOS_Z3_PATH",
    "LOGOS_Z3_TIMEOUT_MS",
];

/// Append rebuild-tracking items after an expanded function.
///
/// `is_method` selects an associated const, because `const _` is not allowed
/// inside an `impl` block. `extra_env` carries the `LOGOS_CONST_*` names used by
/// the predicate, so a new value invalidates the cached expansion.
pub fn append(item: TokenStream, is_method: bool, extra_env: &[String]) -> TokenStream {
    let tracking = tracking_tokens(is_method, extra_env);
    quote! {
        #item
        #tracking
    }
}

fn tracking_tokens(is_method: bool, extra_env: &[String]) -> TokenStream {
    let mut statements = Vec::new();

    for path in config_files() {
        let path = LitStr::new(&path.to_string_lossy(), Span::call_site());
        statements.push(quote! {
            let _ = include_str!(#path);
        });
    }

    for key in tracked_env(extra_env) {
        let key = LitStr::new(&key, Span::call_site());
        statements.push(quote! {
            let _ = option_env!(#key);
        });
    }

    let body = quote! {
        #(#statements)*
    };
    if is_method {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format_ident!("__tpt_logos_tracking_{id}");
        quote! {
            #[allow(dead_code)]
            const #name: () = { #body };
        }
    } else {
        quote! {
            const _: () = { #body };
        }
    }
}

/// Configuration files that exist in the crate root.
fn config_files() -> Vec<PathBuf> {
    let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        return Vec::new();
    };
    let dir = PathBuf::from(dir);
    ["logos.consts", "logos.caps"]
        .iter()
        .map(|name| dir.join(name))
        .filter(|path| path.is_file())
        .collect()
}

/// The fixed configuration variables, the predicate-specific constants and any
/// `LOGOS_CONST_*` currently set. Sorted and deduplicated for stable output.
fn tracked_env(extra_env: &[String]) -> Vec<String> {
    let mut names: Vec<String> = CONFIG_ENV.iter().map(|key| (*key).to_string()).collect();
    names.extend(extra_env.iter().cloned());
    for (key, _) in std::env::vars() {
        if key.starts_with("LOGOS_CONST_") {
            names.push(key);
        }
    }
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_function_tracking_uses_an_anonymous_const() {
        let tokens = tracking_tokens(false, &["LOGOS_CONST_MAX_DIM".to_string()]).to_string();
        assert!(tokens.contains("const _"), "{tokens}");
        assert!(tokens.contains("option_env"), "{tokens}");
    }

    #[test]
    fn method_tracking_uses_a_named_associated_const() {
        let tokens = tracking_tokens(true, &[]).to_string();
        assert!(tokens.contains("__tpt_logos_tracking_"), "{tokens}");
        assert!(tokens.contains("allow (dead_code)"), "{tokens}");
    }

    #[test]
    fn deduplicates_environment_names() {
        let names = tracked_env(&[
            "LOGOS_CONST_MAX_DIM".to_string(),
            "LOGOS_CONST_MAX_DIM".to_string(),
        ]);
        assert_eq!(
            names
                .iter()
                .filter(|name| *name == "LOGOS_CONST_MAX_DIM")
                .count(),
            1
        );
    }
}
