#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd -- "$HERE/../.." && pwd -P)"
if [[ -z "${TETELESTUI_TEST_LOG_DIR:-}" ]]; then
    exec python3 "$ROOT/test_gates/verification_bundle.py" level3 "$@"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target/native-plugin-poc}"
profile=debug
profile_args=()
plugin_suffix=''
if [[ "${1:-}" == --release && "$#" == 1 ]]; then
    profile=release
    profile_args=(--release)
    plugin_suffix=-release
elif [[ "$#" != 0 ]]; then
    echo "Usage: $0 [--release]" >&2
    exit 2
fi

# Build the production executable, three working plugins, and one rejection fixture.
cd -- "$ROOT"
mkdir -p "$CARGO_TARGET_DIR"
export CARGO_TARGET_DIR="$(cd -- "$CARGO_TARGET_DIR" && pwd -P)"
cargo build --locked --manifest-path "$ROOT/Cargo.toml" --bin tetelestui "${profile_args[@]}"
python3 "$HERE/build_external_fixtures.py" --target-dir "$CARGO_TARGET_DIR" "${profile_args[@]}"

PLUGIN_DIR="$CARGO_TARGET_DIR/installed-level3-plugins$plugin_suffix"
mkdir -p "$PLUGIN_DIR"
cp -- "$CARGO_TARGET_DIR/$profile/libtetelestui_plugin_greeting.so" "$PLUGIN_DIR/"
cp -- "$CARGO_TARGET_DIR/$profile/libtetelestui_plugin_greeting_clone.so" "$PLUGIN_DIR/"
cp -- "$CARGO_TARGET_DIR/$profile/libtetelestui_plugin_parity_probe.so" "$PLUGIN_DIR/"
export TETELESTUI_TEST_PLUGINS_DIR="$PLUGIN_DIR"
export TETELESTUI_TEST_INCOMPATIBLE_PLUGIN="$CARGO_TARGET_DIR/$profile/libtetelestui_plugin_incompatible.so"
cargo test --locked --manifest-path "$ROOT/Cargo.toml" --test native_plugin_level3_regression "${profile_args[@]}" -- --nocapture

echo 'To test the standard executable interactively:'
printf '  %q --plugins-dir %q %q\n' \
  "$CARGO_TARGET_DIR/$profile/tetelestui" "$PLUGIN_DIR" "$HERE/schema.json"
