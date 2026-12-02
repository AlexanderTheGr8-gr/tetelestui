#!/usr/bin/env bash
set -euo pipefail

cargo test --lib runtime::layers
cargo test --lib runtime::resolved
cargo test --test phase10_regression
