#!/usr/bin/env bash
set -euo pipefail

cargo test --lib runtime::identity::tests -- --nocapture
cargo test --lib runtime::normalize::tests -- --nocapture
cargo test --lib runtime::resolved::tests -- --nocapture
cargo test --lib runtime::focus::tests -- --nocapture
cargo test --lib runtime::bindings::tests -- --nocapture
cargo test --lib runtime::actions::tests -- --nocapture
cargo test --lib runtime::mouse::tests -- --nocapture
cargo test --test phase3_regression -- --nocapture
