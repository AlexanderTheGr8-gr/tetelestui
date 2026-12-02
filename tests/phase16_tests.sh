#!/usr/bin/env bash
set -euo pipefail

cargo test --lib registry::tests
cargo test --test phase16_regression
cargo test
