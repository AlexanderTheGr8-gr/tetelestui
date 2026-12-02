#!/usr/bin/env bash
set -euo pipefail

cargo test --lib runtime::state
cargo test --lib runtime::bindings
cargo test --lib runtime::resolved
cargo test --lib runtime::actions
cargo test --test phase3_regression
cargo test --test phase4_regression
