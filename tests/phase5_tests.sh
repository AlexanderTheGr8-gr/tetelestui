#!/usr/bin/env bash
set -euo pipefail

cargo test --lib builders::structural::tests
cargo test --test phase5_regression
# Guard the two architecture phases Phase 5 builds directly upon.
cargo test --test phase3_regression phase3_main_playground_smoke_renders_all_breakpoint_roots
cargo test --test phase4_regression
