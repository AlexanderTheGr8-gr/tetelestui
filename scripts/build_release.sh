#!/usr/bin/env bash
# Linux-native release preparation. Package only after release-profile tests pass.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
cd -- "$ROOT"
if [[ "$(uname -s)" != Linux ]]; then
    echo 'This release procedure is currently Linux-first.' >&2
    exit 2
fi
if [[ "$#" != 0 ]]; then
    echo "Usage: $0" >&2
    exit 2
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target/native-plugin-poc}"
mkdir -p "$CARGO_TARGET_DIR"
export CARGO_TARGET_DIR="$(cd -- "$CARGO_TARGET_DIR" && pwd -P)"
./standalone/native_plugin_poc/test_level3.sh --release
binary="$CARGO_TARGET_DIR/release/tetelestui"
python3 ./test_gates/tetelestui_verify_gate4.py --binary "$binary" \
    --plugins-dir "$CARGO_TARGET_DIR/installed-level3-plugins-release"
# Verify the delivered files, including a plugin built against the extracted
# source kit, before publishing the candidate archives to target/dist.
mkdir -p "$ROOT/target/dist"
stage="$(mktemp -d "$ROOT/target/.release-XXXXXX")"
trap 'rm -rf -- "$stage"' EXIT
report="$(mktemp -d "$ROOT/target/release-verification.XXXXXX")"
printf 'Release verification logs: %s\n' "$report"
python3 ./scripts/package_release.py --binary "$binary" --output "$stage"
python3 ./test_gates/verify_release_runtime.py --checksums "$stage/"*.SHA256SUMS \
    --target-dir "$CARGO_TARGET_DIR" --report-dir "$report"
for file in "$stage/"*; do
    mv -- "$file" "$ROOT/target/dist/"
    printf 'Verified: %s\n' "$ROOT/target/dist/${file##*/}"
done
