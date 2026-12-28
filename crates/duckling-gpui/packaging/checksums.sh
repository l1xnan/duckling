#!/usr/bin/env bash
# Write SHA256SUMS.txt and per-asset .sha256 sidecars for a dist directory.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=common.sh
source "$SCRIPT_DIR/common.sh"

DIR="${1:-$(dist_dir)}"
if [[ ! -d "$DIR" ]]; then
  echo "checksum directory not found: $DIR" >&2
  exit 1
fi
write_checksums "$DIR"
echo "Wrote $DIR/SHA256SUMS.txt"
