#!/usr/bin/env bash
set -uo pipefail

# Find the project from this script, regardless of the caller's working directory.
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)" || exit 2
if [[ -n "${1:-}" ]]; then
  ROOT="$1"
elif [[ -f "$SCRIPT_DIR/../Cargo.toml" ]]; then
  ROOT="$SCRIPT_DIR/.."
elif [[ -f "$SCRIPT_DIR/Cargo.toml" ]]; then
  ROOT="$SCRIPT_DIR"
elif [[ -f "$PWD/Cargo.toml" ]]; then
  ROOT="$PWD"
else
  echo 'ERROR: Cannot find Tetelestui root (Cargo.toml).' >&2
  exit 2
fi
cd -- "$ROOT" || { echo "Cannot enter: $ROOT" >&2; exit 2; }
ROOT="$PWD"
if [[ ! -f Cargo.toml ]]; then
  echo "ERROR: Cargo.toml not found in $ROOT" >&2
  exit 2
fi

if [[ -z "${TETELESTUI_TEST_LOG_DIR:-}" ]]; then
  exec python3 "$SCRIPT_DIR/verification_bundle.py" gate1 --root "$ROOT"
fi
LOGS_DIR="$TETELESTUI_TEST_LOG_DIR"
mkdir -p -- "$LOGS_DIR" || exit 2
STAMP="$(date '+%Y%m%d_%H%M%S')"

run_gate1() {
  local report_dir="$LOGS_DIR/tetelestui_gate1_${STAMP}"
  local summary="$report_dir/summary.txt"
  local failed=0
  mkdir -p -- "$report_dir" || return 2

  {
    printf 'Project: %s\nDate: %s\n' "$ROOT" "$(date -Is)"
    printf '\nOperating system:\n'; uname -a
    printf '\nTools:\n'
    for cmd in cargo rustc rustfmt git; do
      if command -v "$cmd" >/dev/null 2>&1; then
        printf '%s: ' "$cmd"
        "$cmd" --version 2>&1 | head -1
      else
        printf '%s: MISSING\n' "$cmd"
      fi
    done
    printf '\nProject file hashes:\n'
    for f in src/runtime/core.rs src/runtime/actions.rs src/runtime/mouse.rs tests/phase19_regression.rs; do
      if [[ -f "$f" ]]; then sha256sum "$f"; else printf 'MISSING %s\n' "$f"; fi
    done
  } > "$report_dir/environment.txt" 2>&1

  if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    git status --short > "$report_dir/git_status.txt" 2>&1
    git diff --stat > "$report_dir/git_diff_stat.txt" 2>&1
  fi

  run_check() {
    local name="$1"; shift
    printf 'Running %-28s ... ' "$name"
    "$@" > "$report_dir/${name}.log" 2>&1
    local result=$?
    printf 'exit=%s\n' "$result"
    printf '%s: exit=%s\n' "$name" "$result" >> "$summary"
    if (( result != 0 )); then failed=1; fi
    return 0
  }

  printf 'Verification results\n' > "$summary"
  run_check cargo_fmt_check cargo fmt --all -- --check
  run_check cargo_check_all_targets cargo check --workspace --all-targets
  run_check cargo_test_workspace cargo test --workspace
  local reference_examples="$report_dir/offline_runtime_examples.json"
  run_check offline_reference python3 "$SCRIPT_DIR/verify_offline_reference.py" "$ROOT" --runtime-examples "$reference_examples"
  run_check offline_reference_runtime env TETELESTUI_REFERENCE_EXAMPLES="$reference_examples" cargo test --test offline_reference_regression -- --ignored --nocapture
  run_check release_package python3 "$SCRIPT_DIR/verify_release_package.py"
  if [[ -f tests/phase19_regression.rs ]]; then
    run_check cargo_test_phase19 cargo test --test phase19_regression
  fi

  printf '\n========================================\n'
  cat "$summary"
  return "$failed"
}

run_gate1
