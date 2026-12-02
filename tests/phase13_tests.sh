#!/usr/bin/env bash
set -euo pipefail
cargo test --lib registry::tests
cargo test --lib runtime::resolved::tests
cargo test --test phase12_regression
cargo test --test phase13_regression
