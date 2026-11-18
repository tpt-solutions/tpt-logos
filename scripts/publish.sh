#!/usr/bin/env bash
#
# Publish the tpt-logos workspace to crates.io in dependency order.
#
# Usage:
#   ./scripts/publish.sh                 # verify, then publish with prompts
#   ./scripts/publish.sh --execute       # verify and publish without prompts
#   ./scripts/publish.sh --dry-run       # only run cargo publish --dry-run
#   ./scripts/publish.sh --sleep 60      # wait 60s for index propagation
#
# The script refuses to run on a dirty tree unless --allow-dirty is passed.

set -euo pipefail

cd "$(dirname "$0")/.."

EXECUTE=0
DRY_RUN=0
ALLOW_DIRTY=0
SLEEP=30

while [[ $# -gt 0 ]]; do
  case "$1" in
    --execute) EXECUTE=1 ;;
    --dry-run) DRY_RUN=1 ;;
    --allow-dirty) ALLOW_DIRTY=1 ;;
    --sleep)
      SLEEP="${2:?--sleep needs a value}"
      shift
      ;;
    -h | --help)
      sed -n '3,12p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "unknown argument: $1" >&2
      exit 2
      ;;
  esac
  shift
done

if [[ $EXECUTE -eq 1 && $DRY_RUN -eq 1 ]]; then
  echo "--execute and --dry-run are mutually exclusive" >&2
  exit 2
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "cargo not found on PATH" >&2
  exit 1
fi

if [[ $ALLOW_DIRTY -eq 0 ]] && [[ -n "$(git status --porcelain)" ]]; then
  echo "working tree is dirty; commit first or pass --allow-dirty" >&2
  exit 1
fi

CRATES=(tpt-logos-core tpt-logos-rewrite tpt-logos-macros tpt-logos cargo-logos)

# Local path patches let cargo package dependents before the dependency is on
# crates.io. Published manifests still point at the registry versions.
patch_args() {
  case "$1" in
    tpt-logos-rewrite)
      PATCHES=(
        --config 'patch.crates-io.tpt-logos-core.path="crates/tpt-logos-core"'
      )
      ;;
    tpt-logos-macros)
      PATCHES=(
        --config 'patch.crates-io.tpt-logos-core.path="crates/tpt-logos-core"'
        --config 'patch.crates-io.tpt-logos-rewrite.path="crates/tpt-logos-rewrite"'
      )
      ;;
    tpt-logos)
      PATCHES=(
        --config 'patch.crates-io.tpt-logos-core.path="crates/tpt-logos-core"'
        --config 'patch.crates-io.tpt-logos-macros.path="crates/tpt-logos-macros"'
        --config 'patch.crates-io.tpt-logos-rewrite.path="crates/tpt-logos-rewrite"'
      )
      ;;
    cargo-logos)
      PATCHES=(
        --config 'patch.crates-io.tpt-logos-core.path="crates/tpt-logos-core"'
      )
      ;;
    *)
      PATCHES=()
      ;;
  esac
}

if [[ $DRY_RUN -eq 0 ]]; then
  echo "==> pre-flight: fmt, clippy, tests, Tier 3 proofs"
  cargo fmt --all --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  cargo build -p cargo-logos
  ./target/debug/cargo-logos verify --clean --require-proofs
fi

for i in "${!CRATES[@]}"; do
  crate="${CRATES[$i]}"
  patch_args "$crate"

  echo
  echo "==> [$((i + 1))/${#CRATES[@]}] $crate"

  if [[ $DRY_RUN -eq 1 ]]; then
    cargo publish --dry-run --allow-dirty "${PATCHES[@]}" -p "$crate"
    continue
  fi

  if [[ $EXECUTE -eq 0 ]]; then
    read -r -p "publish $crate to crates.io? [y/N] " answer
    case "$answer" in
      y | Y | yes | YES) ;;
      *)
        echo "aborted"
        exit 1
        ;;
    esac
  fi

  if [[ ${#PATCHES[@]} -gt 0 ]]; then
    cargo publish "${PATCHES[@]}" -p "$crate"
  else
    cargo publish -p "$crate"
  fi

  if [[ "$crate" != "cargo-logos" ]]; then
    echo "waiting ${SLEEP}s for crates.io index propagation..."
    sleep "$SLEEP"
  fi
done

echo
echo "all crates published. tag the release:"
echo '  git tag -a v0.1.0 -m "tpt-logos 0.1.0"'
echo "  git push origin v0.1.0"
