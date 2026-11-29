//! Resolution of symbolic constants such as `MAX_DIM`.
//!
//! Refinement predicates routinely mention constants that live in the crate
//! being verified. A proc macro cannot inspect external crates, so resolution is
//! explicit and fail-closed:
//!
//! 1. a small table of built-in integer limits (`U8_MAX`, `i128_MIN`, …),
//! 2. a `logos.consts` file in the crate manifest directory (`NAME = value`),
//! 3. `LOGOS_CONST_<NAME>` environment variables.
//!
//! Values accept decimal, `0x` hexadecimal, `_` separators and an optional sign.

use std::collections::BTreeMap;
use std::path::Path;

use crate::pointer::PointerWidth;

/// A deterministic map from constant names to integer values.
#[derive(Clone, Debug)]
pub struct ConstResolver {
    values: BTreeMap<String, i128>,
    pointer_width: PointerWidth,
}

impl Default for ConstResolver {
    fn default() -> Self {
        Self::builtin()
    }
}

impl ConstResolver {
    /// A resolver with the built-in integer limits for the host pointer width.
    pub fn builtin() -> Self {
        Self::builtin_for(PointerWidth::host())
    }

    /// A resolver with the built-in integer limits for an explicit target width.
    pub fn builtin_for(pointer_width: PointerWidth) -> Self {
        let mut values = BTreeMap::new();
        let builtins: &[(&str, i128)] = &[
            ("I8_MIN", i8::MIN as i128),
            ("I8_MAX", i8::MAX as i128),
            ("I16_MIN", i16::MIN as i128),
            ("I16_MAX", i16::MAX as i128),
            ("I32_MIN", i32::MIN as i128),
            ("I32_MAX", i32::MAX as i128),
            ("I64_MIN", i64::MIN as i128),
            ("I64_MAX", i64::MAX as i128),
            ("ISIZE_MIN", pointer_width.isize_min()),
            ("ISIZE_MAX", pointer_width.isize_max()),
            ("U8_MAX", u8::MAX as i128),
            ("U16_MAX", u16::MAX as i128),
            ("U32_MAX", u32::MAX as i128),
            ("U64_MAX", u64::MAX as i128),
            ("USIZE_MAX", pointer_width.usize_max()),
            ("TRUE", 1),
            ("FALSE", 0),
        ];
        for (name, value) in builtins {
            values.insert((*name).to_string(), *value);
        }
        Self {
            values,
            pointer_width,
        }
    }

    /// Build a resolver from the ambient compile environment: `logos.consts`
    /// in `CARGO_MANIFEST_DIR`, then `LOGOS_CONST_*` variables.
    ///
    /// An invalid `LOGOS_POINTER_WIDTH` is an error, not a fallback: using the
    /// wrong width would make `usize`/`isize` bounds unsound.
    pub fn from_environment() -> Result<Self, String> {
        let pointer_width = PointerWidth::from_env()?;
        let mut resolver = Self::builtin_for(pointer_width);
        if let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
            resolver.load_file(Path::new(&dir).join("logos.consts"));
        }
        for (key, value) in std::env::vars() {
            if let Some(name) = key.strip_prefix("LOGOS_CONST_") {
                if let Some(parsed) = parse_int(&value) {
                    resolver.values.insert(name.to_string(), parsed);
                }
            }
        }
        Ok(resolver)
    }

    /// The pointer width used for `usize`/`isize` bounds and constants.
    pub fn pointer_width(&self) -> PointerWidth {
        self.pointer_width
    }

    /// Insert or override a constant.
    pub fn insert(&mut self, name: impl Into<String>, value: i128) {
        self.values.insert(name.into(), value);
    }

    /// Load a `NAME = value` file. Missing files are ignored; unparsable lines
    /// are skipped so that a malformed entry cannot silently become a wrong
    /// proof (the name simply stays unresolved and the build fails closed).
    pub fn load_file(&mut self, path: impl AsRef<Path>) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            if let Some(value) = parse_int(value.trim()) {
                self.values.insert(name.to_string(), value);
            }
        }
    }

    /// Resolve an exact name.
    pub fn resolve(&self, name: &str) -> Option<i128> {
        self.values.get(name).copied()
    }

    /// Resolve a (possibly qualified) path. Tries the full path first, then the
    /// final segment so that `tpt_math::MAX_DIM` works when `MAX_DIM` is known.
    pub fn resolve_path(&self, segments: &[String]) -> Option<(String, i128)> {
        let full = segments.join("::");
        if let Some(value) = self.resolve(&full) {
            return Some((full, value));
        }
        let last = segments.last()?;
        self.resolve(last).map(|value| (last.clone(), value))
    }

    /// Resolve a path, including primitive-limit aliases such as
    /// `i64::MAX` → `I64_MAX` and `usize::MAX` → `USIZE_MAX`.
    pub fn resolve_primitive(&self, segments: &[String]) -> Option<(String, i128)> {
        if let Some(found) = self.resolve_path(segments) {
            return Some(found);
        }
        if segments.len() == 2 {
            let candidate = format!("{}_{}", segments[0], segments[1]).to_uppercase();
            if let Some(value) = self.resolve(&candidate) {
                return Some((candidate, value));
            }
        }
        None
    }

    /// All known names, for diagnostics.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }
}

/// Parse an integer literal with optional sign, `0x` prefix and `_` separators.
pub fn parse_int(raw: &str) -> Option<i128> {
    let raw = raw.trim();
    let (negative, body) = match raw.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, raw.strip_prefix('+').unwrap_or(raw)),
    };
    let body = body.replace('_', "");
    let value = if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        i128::from_str_radix(hex, 16).ok()?
    } else if let Some(bin) = body.strip_prefix("0b").or_else(|| body.strip_prefix("0B")) {
        i128::from_str_radix(bin, 2).ok()?
    } else if let Some(oct) = body.strip_prefix("0o").or_else(|| body.strip_prefix("0O")) {
        i128::from_str_radix(oct, 8).ok()?
    } else {
        body.parse::<i128>().ok()?
    };
    Some(if negative {
        value.checked_neg()?
    } else {
        value
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_integer_forms() {
        assert_eq!(parse_int("42"), Some(42));
        assert_eq!(parse_int("-42"), Some(-42));
        assert_eq!(parse_int("0xff"), Some(255));
        assert_eq!(parse_int("1_000"), Some(1000));
        assert_eq!(parse_int("0b1010"), Some(10));
        assert_eq!(parse_int("nope"), None);
    }

    #[test]
    fn resolves_last_path_segment() {
        let mut resolver = ConstResolver::builtin();
        resolver.insert("MAX_DIM", 1024);
        let segments = vec!["tpt_math".to_string(), "MAX_DIM".to_string()];
        assert_eq!(
            resolver.resolve_path(&segments),
            Some(("MAX_DIM".into(), 1024))
        );
    }

    #[test]
    fn resolves_primitive_limit_paths() {
        let resolver = ConstResolver::builtin();
        let segments = vec!["i64".to_string(), "MAX".to_string()];
        assert_eq!(
            resolver.resolve_primitive(&segments),
            Some(("I64_MAX".into(), i64::MAX as i128))
        );
    }
}
