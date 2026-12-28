#!/usr/bin/env bash
# Write SHA256SUMS.txt and per-asset .sha256 sidecars for a dist directory.

set -euo pipefail

DIR="${1:-}"
if [[ -z "$DIR" ]]; then
  DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)/dist-gpui"
fi
if [[ ! -d "$DIR" ]]; then
  echo "checksum directory not found: $DIR" >&2
  exit 1
fi

sha256_file() {
  local file="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$file" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$file" | awk '{print $1}'
  else
    python3 - "$file" <<'PY'
import hashlib, sys
h = hashlib.sha256()
with open(sys.argv[1], "rb") as fh:
    for chunk in iter(lambda: fh.read(1024 * 1024), b""):
        h.update(chunk)
print(h.hexdigest())
PY
  fi
}

sums="$DIR/SHA256SUMS.txt"
: > "$sums"
while IFS= read -r -d '' file; do
  name="$(basename "$file")"
  case "$name" in
    SHA256SUMS.txt|*.sha256) continue ;;
  esac
  digest="$(sha256_file "$file")"
  printf '%s  %s\n' "$digest" "$name" >> "$sums"
  printf '%s\n' "$digest" > "$file.sha256"
done < <(find "$DIR" -maxdepth 1 -type f -print0 | sort -z)

echo "Wrote $sums"
