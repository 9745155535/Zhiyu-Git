#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) exec python "$script_dir/ci/source_layout.py" "$@" ;;
  *) exec python3 "$script_dir/ci/source_layout.py" "$@" ;;
esac
