#!/usr/bin/env bash
set -euo pipefail

cargo fmt --all -- --check
cargo check --all-targets
cargo test --test phase19_regression
bash phase18_tests.sh
