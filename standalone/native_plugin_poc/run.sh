#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd -- "$HERE/../.." && pwd -P)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target/native-plugin-poc}"

# Both plugins and host share one lockfile, dependency resolution, and toolchain.
cargo build --manifest-path "$HERE/Cargo.toml" \
  -p tetelestui-native-greeting -p tetelestui-native-greeting-clone \
  -p tetelestui-native-plugin-host

PLUGIN_DIR="$CARGO_TARGET_DIR/installed-plugins"
mkdir -p "$PLUGIN_DIR"
cp -- "$CARGO_TARGET_DIR/debug/libtetelestui_plugin_greeting.so" "$PLUGIN_DIR/"
cp -- "$CARGO_TARGET_DIR/debug/libtetelestui_plugin_greeting_clone.so" "$PLUGIN_DIR/"
exec "$CARGO_TARGET_DIR/debug/tetelestui-native-plugin-host" \
  --plugins-dir "$PLUGIN_DIR" "$HERE/schema.json" "$@"
