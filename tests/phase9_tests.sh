#!/usr/bin/env bash
set -euo pipefail

cargo test --test phase9_regression
cargo test registry::tests
cargo test --test phase8_regression
cargo test --test phase7_regression
cargo test --test phase6_regression
cargo test --test phase5_regression
cargo test --test phase4_regression
cargo test --test phase3_regression
