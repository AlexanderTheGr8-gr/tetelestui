#!/usr/bin/env bash
set -euo pipefail

cargo test --lib registry::tests
cargo test --test phase17_regression
cargo test
