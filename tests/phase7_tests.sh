#!/usr/bin/env bash
set -euo pipefail

cargo test runtime::focus
cargo test --test phase7_regression
cargo test --test phase3_regression
cargo test --test phase4_regression
cargo test --test phase5_regression
cargo test --test phase6_regression
