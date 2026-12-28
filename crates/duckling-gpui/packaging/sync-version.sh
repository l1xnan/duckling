#!/usr/bin/env bash
# Rewrite Packager.toml version from the repository package.json.

set -euo pipefail

CRATE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_ROOT="$(cd "$CRATE_DIR/../.." && pwd)"
VERSION="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1], encoding="utf-8"))["version"])' "$REPO_ROOT/package.json")"

python3 - "$CRATE_DIR/Packager.toml" "$VERSION" <<'PY'
import pathlib, re, sys
path = pathlib.Path(sys.argv[1])
version = sys.argv[2]
text = path.read_text(encoding="utf-8")
updated, count = re.subn(r'(?m)^version = ".*"$', f'version = "{version}"', text, count=1)
if count != 1:
    raise SystemExit("Packager.toml is missing a version field")
path.write_text(updated, encoding="utf-8", newline="\n")
print(version)
PY
