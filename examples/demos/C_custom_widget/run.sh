#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HERE/../../../target/custom-widget-demo}"
exec cargo run --manifest-path "$HERE/Cargo.toml" -- "$@"
