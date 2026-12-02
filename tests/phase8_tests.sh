#!/usr/bin/env bash
set -euo pipefail

printf '%s\n' '== Phase 8 focused regression suite =='
cargo test --test phase8_regression -- --nocapture

printf '%s\n' '== Phase 8 module/unit coverage =='
cargo test runtime::actions::tests -- --nocapture
cargo test runtime::event::tests -- --nocapture

printf '%s\n' '== Prior architectural regressions =='
cargo test --test phase3_regression -- --nocapture
cargo test --test phase4_regression -- --nocapture
cargo test --test phase5_regression -- --nocapture
cargo test --test phase6_regression -- --nocapture
cargo test --test phase7_regression -- --nocapture
