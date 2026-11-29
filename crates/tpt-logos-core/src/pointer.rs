//! Target pointer width used to model `usize` and `isize`.
//!
//! A proc macro runs on the host but the annotated function is compiled for the
//! target, so the host's `usize::BITS` is not always the right width. Cargo does
//! not expose `CARGO_CFG_TARGET_POINTER_WIDTH` to proc macros, so the width is
//! resolved explicitly:
//!
//! 1. `LOGOS_POINTER_WIDTH` (16, 32 or 64), which `cargo logos verify` sets from
//!    `--target`, `CARGO_BUILD_TARGET` or `.cargo/config.toml`,
//! 2. otherwise the host width.
//!
//! An unparsable value is an error rather than a silent fallback: using the
//! wrong width would either reject valid code or, worse, accept an unsound
//! overflow proof.

use std::fmt;

/// The supported pointer widths. Rust targets use 16, 32 or 64 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PointerWidth {
    bits: u16,
}

impl PointerWidth {
    /// Build a width from a bit count, rejecting anything Rust does not use.
    pub fn new(bits: u16) -> Result<Self, String> {
        match bits {
            16 | 32 | 64 => Ok(Self { bits }),
            other => Err(format!(
                "unsupported pointer width `{other}`: expected 16, 32 or 64 bits"
            )),
        }
    }

    /// The width of the process expanding the macro.
    pub fn host() -> Self {
        Self {
            bits: usize::BITS as u16,
        }
    }

    /// Resolve the width from `LOGOS_POINTER_WIDTH`, falling back to the host.
    pub fn from_env() -> Result<Self, String> {
        Ok(Self::from_env_opt()?.unwrap_or_else(Self::host))
    }

    /// Read `LOGOS_POINTER_WIDTH`, or `None` when it is unset or empty.
    pub fn from_env_opt() -> Result<Option<Self>, String> {
        match std::env::var("LOGOS_POINTER_WIDTH") {
            Ok(raw) if !raw.trim().is_empty() => {
                let raw = raw.trim();
                let bits = raw.parse::<u16>().map_err(|_| {
                    format!(
                        "LOGOS_POINTER_WIDTH=`{raw}` is not an integer; expected 16, 32 or 64"
                    )
                })?;
                Self::new(bits)
                    .map(Some)
                    .map_err(|error| format!("LOGOS_POINTER_WIDTH=`{raw}`: {error}"))
            }
            _ => Ok(None),
        }
    }

    pub fn bits(self) -> u16 {
        self.bits
    }

    pub fn is_64(self) -> bool {
        self.bits == 64
    }

    /// `usize::MAX` for this width.
    pub fn usize_max(self) -> i128 {
        match self.bits {
            16 => u16::MAX as i128,
            32 => u32::MAX as i128,
            _ => u64::MAX as i128,
        }
    }

    /// `isize::MIN` for this width.
    pub fn isize_min(self) -> i128 {
        match self.bits {
            16 => i16::MIN as i128,
            32 => i32::MIN as i128,
            _ => i64::MIN as i128,
        }
    }

    /// `isize::MAX` for this width.
    pub fn isize_max(self) -> i128 {
        match self.bits {
            16 => i16::MAX as i128,
            32 => i32::MAX as i128,
            _ => i64::MAX as i128,
        }
    }

    /// The width of a target triple, when it can be determined from the
    /// architecture component.
    ///
    /// This is deliberately conservative: an unrecognised triple returns `None`
    /// so the caller can fail with a request for `LOGOS_POINTER_WIDTH` instead of
    /// guessing.
    pub fn for_target(target: &str) -> Option<Self> {
        let arch = target
            .split('-')
            .next()
            .unwrap_or(target)
            .to_ascii_lowercase();
        let bits = if arch.contains("64")
            || matches!(
                arch.as_str(),
                "s390x" | "sparcv9" | "bpfel" | "bpfeb" | "amdgcn"
            )
        {
            64
        } else if matches!(arch.as_str(), "msp430" | "avr") {
            16
        } else if arch.starts_with("x86")
            || arch.starts_with('i')
            || arch.starts_with("arm")
            || arch.starts_with("thumb")
            || arch.starts_with("riscv32")
            || arch.starts_with("mips")
            || arch.starts_with("powerpc")
            || arch.starts_with("wasm32")
            || matches!(arch.as_str(), "hexagon" | "xtensa" | "nvptx")
        {
            32
        } else {
            return None;
        };
        Self::new(bits).ok()
    }
}

impl fmt::Display for PointerWidth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-bit", self.bits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_width_is_supported() {
        let host = PointerWidth::host();
        assert!(matches!(host.bits(), 16 | 32 | 64));
    }

    #[test]
    fn rejects_odd_widths() {
        assert!(PointerWidth::new(8).is_err());
        assert!(PointerWidth::new(128).is_err());
        assert!(PointerWidth::new(64).is_ok());
    }

    #[test]
    fn computes_integer_limits() {
        let wide = PointerWidth::new(64).unwrap();
        assert_eq!(wide.usize_max(), u64::MAX as i128);
        assert_eq!(wide.isize_min(), i64::MIN as i128);
        assert_eq!(wide.isize_max(), i64::MAX as i128);

        let narrow = PointerWidth::new(16).unwrap();
        assert_eq!(narrow.usize_max(), u16::MAX as i128);
        assert_eq!(narrow.isize_min(), i16::MIN as i128);
    }

    #[test]
    fn classifies_common_targets() {
        assert_eq!(
            PointerWidth::for_target("x86_64-unknown-linux-gnu").map(PointerWidth::bits),
            Some(64)
        );
        assert_eq!(
            PointerWidth::for_target("i686-unknown-linux-gnu").map(PointerWidth::bits),
            Some(32)
        );
        assert_eq!(
            PointerWidth::for_target("thumbv7em-none-eabihf").map(PointerWidth::bits),
            Some(32)
        );
        assert_eq!(
            PointerWidth::for_target("aarch64-apple-darwin").map(PointerWidth::bits),
            Some(64)
        );
        assert_eq!(
            PointerWidth::for_target("riscv32imac-unknown-none-elf").map(PointerWidth::bits),
            Some(32)
        );
        assert_eq!(
            PointerWidth::for_target("msp430-none-elf").map(PointerWidth::bits),
            Some(16)
        );
        assert_eq!(PointerWidth::for_target("unknown-unknown"), None);
    }
}
