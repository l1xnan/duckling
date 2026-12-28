#!/usr/bin/env bash
# Copy the DuckDB runtime library next to the built binary and into runtime/.
# Also rewrite Packager.toml binariesDir: cargo-packager 0.11.8 ignores --binaries-dir.

set -euo pipefail

CRATE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_ROOT="$(cd "$CRATE_DIR/../.." && pwd)"
BINARIES_DIR="${PACKAGER_BINARIES_DIR:-$REPO_ROOT/target-gpui/release}"
RUNTIME_DIR="$CRATE_DIR/runtime"

mkdir -p "$BINARIES_DIR" "$RUNTIME_DIR"
rm -f "$RUNTIME_DIR"/libduckdb.so "$RUNTIME_DIR"/libduckdb.dylib "$RUNTIME_DIR"/duckdb.dll

python3 - "$CRATE_DIR/Packager.toml" "$BINARIES_DIR" "$CRATE_DIR" <<'PY'
import os, pathlib, re, sys

packager = pathlib.Path(sys.argv[1])
binaries = pathlib.Path(sys.argv[2]).resolve()
crate = pathlib.Path(sys.argv[3]).resolve()
try:
    binaries_dir = pathlib.Path(os.path.relpath(binaries, crate)).as_posix()
except ValueError:
    binaries_dir = binaries.as_posix()

text = packager.read_text(encoding="utf-8")
line = f'binariesDir = "{binaries_dir}"'
if re.search(r'(?m)^binariesDir = ".*"$', text):
    updated, count = re.subn(r'(?m)^binariesDir = ".*"$', line, text, count=1)
else:
    updated, count = re.subn(r'(?m)^(outDir = ".*")$', r"\1\n" + line, text, count=1)
if count != 1:
    raise SystemExit("Packager.toml is missing outDir/binariesDir")
packager.write_text(updated, encoding="utf-8", newline="\n")
print(f"Packager binariesDir = {binaries_dir}")
PY

find_lib() {
  local name="$1"
  local found
  found="$(find "$BINARIES_DIR" "$REPO_ROOT/target-gpui" "$REPO_ROOT/target/duckdb-download" \
    -name "$name" -type f 2>/dev/null | head -n 1 || true)"
  if [[ -n "$found" ]]; then
    printf '%s\n' "$found"
    return 0
  fi
  return 1
}

copied=0
for lib in libduckdb.so libduckdb.dylib duckdb.dll; do
  if src="$(find_lib "$lib")"; then
    if [[ "$src" != "$BINARIES_DIR/$lib" ]]; then
      cp "$src" "$BINARIES_DIR/$lib"
    fi
    if [[ "$src" != "$RUNTIME_DIR/$lib" ]]; then
      cp "$src" "$RUNTIME_DIR/$lib"
    fi
    echo "Staged $lib from $src"
    copied=1
  fi
done

if [[ "$copied" -eq 0 ]]; then
  echo "warning: DuckDB runtime library not found; packaged app may fail to launch" >&2
fi

if [[ -f "$BINARIES_DIR/duckling-gpui" ]] && command -v patchelf >/dev/null 2>&1; then
  patchelf --set-rpath '$ORIGIN:$ORIGIN/../lib/duckling-gpui:/usr/lib' "$BINARIES_DIR/duckling-gpui" || true
fi
