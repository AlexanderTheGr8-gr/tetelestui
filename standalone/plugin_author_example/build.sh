#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd -- "$HERE/../.." && pwd -P)"
cd -- "$ROOT"
profile=debug
if [[ "${1:-}" == --release && "$#" == 1 ]]; then
    profile=release
elif [[ "$#" != 0 ]]; then
    echo "Usage: $0 [--release]" >&2
    exit 2
fi
target="${CARGO_TARGET_DIR:-$ROOT/target/plugin-author-example}"
mkdir -p "$target"
target="$(cd -- "$target" && pwd -P)"
python3 "$ROOT/standalone/native_plugin_poc/build_external_fixtures.py" \
    --author-example --target-dir "$target" "$@"
plugins="$target/author-plugins-$profile"
mkdir -p "$plugins"
cp -- "$target/$profile/libtetelestui_plugin_author_example.so" "$plugins/"
printf 'Plugin directory: %s\nRun using a matching Tetelestui binary:\n  tetelestui --plugins-dir %q %q\n' "$plugins" "$plugins" "$HERE/schema.json"
