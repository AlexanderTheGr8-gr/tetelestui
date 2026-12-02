#!/usr/bin/env bash
set -euo pipefail

cargo test schema::theme::tests -- --nocapture
cargo test --test phase6_regression -- --nocapture
# Cross-phase safety: the immediately preceding architecture phases must remain green.
cargo test --test phase4_regression -- --nocapture
cargo test --test phase5_regression -- --nocapture
