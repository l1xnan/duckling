#!/usr/bin/env bash
# Dispatch Duckling GPUI packaging for the current OS.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=common.sh
source "$SCRIPT_DIR/common.sh"

os="$(uname -s)"
case "$os" in
  Darwin)
    exec "$SCRIPT_DIR/macos/package.sh" "$@"
    ;;
  Linux)
    exec "$SCRIPT_DIR/linux/package.sh" "$@"
    ;;
  MINGW*|MSYS*|CYGWIN*|Windows_NT)
    exec "$SCRIPT_DIR/windows/package.sh" "$@"
    ;;
  *)
    echo "unsupported packaging OS: $os" >&2
    exit 1
    ;;
esac
