#!/usr/bin/bash
set -uo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)" || exit 2
exec python3 "$ROOT/test_gates/verification_bundle.py" all "$@"
