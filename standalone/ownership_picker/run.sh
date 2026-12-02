#!/usr/bin/env bash
set -euo pipefail
HERE=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
exec "${TETELESTUI_BIN:-tetelestui}" "$HERE/ownership_picker.json" "$@"
