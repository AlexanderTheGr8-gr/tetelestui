#!/usr/bin/env bash
set -euo pipefail

cargo test schema::io::tests::json_yaml_and_hjson_normalize_to_the_same_value
cargo test --test phase3_regression
cargo test --test phase4_regression
cargo test --test phase6_regression
cargo test --test phase7_regression
cargo test --test phase8_regression
cargo test --test phase9_regression
cargo test --test phase10_regression
cargo test --test phase12_regression
cargo test --test phase17_regression
cargo test --test phase18_regression
cargo test
