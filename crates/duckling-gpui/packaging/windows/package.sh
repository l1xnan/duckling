#!/usr/bin/env bash
# Build a Windows NSIS installer and portable zip for Duckling GPUI.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../common.sh
source "$SCRIPT_DIR/../common.sh"

VERSION="$(product_version)"
TARGET="$(detect_target)"
if [[ "$TARGET" != "x86_64-pc-windows-msvc" && "$TARGET" != *windows* ]]; then
  echo "Windows packaging expects a Windows target, got $TARGET" >&2
fi

BIN="$(find_binary "$TARGET")"
DIST="$(dist_dir)"
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/duckling-gpui-windows.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
STAGE_NATIVE="$STAGE"
DIST_NATIVE="$DIST"
ICON_NATIVE="$ICON_DIR/icon.ico"
if command -v cygpath >/dev/null 2>&1; then
  STAGE_NATIVE="$(cygpath -w "$STAGE")"
  DIST_NATIVE="$(cygpath -w "$DIST")"
  ICON_NATIVE="$(cygpath -w "$ICON_DIR/icon.ico")"
fi

cp "$BIN" "$STAGE/duckling-gpui.exe"
if DUCKDB_LIB="$(find_duckdb_lib duckdb.dll "$TARGET")"; then
  cp "$DUCKDB_LIB" "$STAGE/duckdb.dll"
else
  echo "warning: duckdb.dll not found; the app may fail to launch" >&2
fi

if [[ -n "${WINDOWS_CERTIFICATE:-}" && -n "${WINDOWS_CERTIFICATE_PASSWORD:-}" ]]; then
  if command -v signtool >/dev/null 2>&1; then
    signtool sign /fd SHA256 /f "$WINDOWS_CERTIFICATE" /p "$WINDOWS_CERTIFICATE_PASSWORD" "$STAGE/duckling-gpui.exe" || {
      echo "warning: Authenticode signing failed; continuing unsigned" >&2
    }
  else
    echo "warning: signtool not found; skipping Windows signing" >&2
  fi
else
  echo "Skipping Windows signing (set WINDOWS_CERTIFICATE and WINDOWS_CERTIFICATE_PASSWORD)"
fi

ZIP_NAME="$(asset_windows_zip "$VERSION")"
python3 - "$STAGE" "$DIST/$ZIP_NAME" <<'PY'
import os, sys, zipfile
stage, dest = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(dest, "w", compression=zipfile.ZIP_DEFLATED) as zf:
    for name in sorted(os.listdir(stage)):
        path = os.path.join(stage, name)
        if os.path.isfile(path):
            zf.write(path, arcname=name)
PY

SETUP_NAME="$(asset_windows_setup "$VERSION")"
MAKENSIS="${MAKENSIS:-}"
if [[ -z "$MAKENSIS" ]]; then
  if command -v makensis >/dev/null 2>&1; then
    MAKENSIS="$(command -v makensis)"
  elif [[ -x "/c/Program Files (x86)/NSIS/makensis.exe" ]]; then
    MAKENSIS="/c/Program Files (x86)/NSIS/makensis.exe"
  elif [[ -x "/c/Program Files/NSIS/makensis.exe" ]]; then
    MAKENSIS="/c/Program Files/NSIS/makensis.exe"
  fi
fi

if [[ -z "$MAKENSIS" ]]; then
  echo "makensis not found; wrote portable zip only: $DIST/$ZIP_NAME" >&2
  write_checksums "$DIST"
  exit 1
fi

"$MAKENSIS" \
  "-DVERSION=${VERSION}" \
  "-DDIST=${DIST_NATIVE}" \
  "-DSTAGE=${STAGE_NATIVE}" \
  "-DICON=${ICON_NATIVE}" \
  "-DOUTFILE=${DIST_NATIVE}\\${SETUP_NAME}" \
  "$SCRIPT_DIR/duckling-gpui.nsi"

if [[ -n "${WINDOWS_CERTIFICATE:-}" && -n "${WINDOWS_CERTIFICATE_PASSWORD:-}" ]] && command -v signtool >/dev/null 2>&1; then
  signtool sign /fd SHA256 /f "$WINDOWS_CERTIFICATE" /p "$WINDOWS_CERTIFICATE_PASSWORD" "$DIST/$SETUP_NAME" || {
    echo "warning: installer signing failed; continuing unsigned" >&2
  }
fi

write_checksums "$DIST"
echo "Wrote $DIST/$SETUP_NAME"
echo "Wrote $DIST/$ZIP_NAME"
