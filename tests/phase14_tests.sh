#!/usr/bin/env bash
set -euo pipefail
cargo test --lib registry::tests
cargo test --test phase10_regression
cargo test --test phase13_regression
cargo test --test phase14_regression
