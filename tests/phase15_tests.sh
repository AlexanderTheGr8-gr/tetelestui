#!/usr/bin/env bash
set -euo pipefail

# Fail fast on Phase-15-specific registry/table regressions first.
cargo test --lib registry::tests
cargo test --test phase15_regression

# Then run the complete project suite so Phases 3-14 remain covered.
cargo test
