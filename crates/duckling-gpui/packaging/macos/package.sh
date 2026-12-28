#!/usr/bin/env bash
# Assemble Duckling GPUI.app and a .dmg for macOS.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../common.sh
source "$SCRIPT_DIR/../common.sh"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "macOS packaging must run on Darwin" >&2
  exit 1
fi

VERSION="$(product_version)"
TARGET="$(detect_target)"
ARCH="x64"
case "$TARGET" in
  aarch64-apple-darwin) ARCH="aarch64" ;;
  x86_64-apple-darwin) ARCH="x64" ;;
  *)
    echo "unsupported macOS target: $TARGET" >&2
    exit 1
    ;;
esac

BIN="$(find_binary "$TARGET")"
DIST="$(dist_dir)"
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/duckling-gpui-macos.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT

APP="$STAGE/Duckling GPUI.app"
MACOS_DIR="$APP/Contents/MacOS"
RES_DIR="$APP/Contents/Resources"
FW_DIR="$APP/Contents/Frameworks"
mkdir -p "$MACOS_DIR" "$RES_DIR" "$FW_DIR"

cp "$BIN" "$MACOS_DIR/duckling-gpui"
chmod 755 "$MACOS_DIR/duckling-gpui"
sed "s/__VERSION__/${VERSION}/g" "$SCRIPT_DIR/Info.plist" > "$APP/Contents/Info.plist"
cp "$ICON_DIR/icon.icns" "$RES_DIR/icon.icns"

if DUCKDB_LIB="$(find_duckdb_lib libduckdb.dylib "$TARGET")"; then
  cp "$DUCKDB_LIB" "$FW_DIR/libduckdb.dylib"
  chmod 755 "$FW_DIR/libduckdb.dylib"
  if command -v install_name_tool >/dev/null 2>&1; then
    install_name_tool -id "@rpath/libduckdb.dylib" "$FW_DIR/libduckdb.dylib" || true
    install_name_tool -add_rpath "@executable_path/../Frameworks" "$MACOS_DIR/duckling-gpui" || true
  fi
else
  echo "warning: libduckdb.dylib not found; the app may fail to launch" >&2
fi

sign_identity="${APPLE_SIGNING_IDENTITY:-${MACOS_SIGN_IDENTITY:-}}"
if [[ -n "$sign_identity" ]]; then
  codesign --force --deep --options runtime --timestamp --sign "$sign_identity" "$APP"
elif [[ "${MACOS_ADHOC_SIGN:-}" == "1" || "${MACOS_ADHOC_SIGN:-}" == "true" ]]; then
  codesign --force --deep --sign - "$APP"
else
  echo "Skipping macOS signing (set APPLE_SIGNING_IDENTITY or MACOS_ADHOC_SIGN=1)"
fi

DMG_ROOT="$STAGE/dmg"
mkdir -p "$DMG_ROOT"
cp -R "$APP" "$DMG_ROOT/"
ln -s /Applications "$DMG_ROOT/Applications"

DMG_NAME="$(asset_macos_dmg "$VERSION" "$ARCH")"
DMG_PATH="$DIST/$DMG_NAME"
rm -f "$DMG_PATH"
hdiutil create -volname "Duckling GPUI" -srcfolder "$DMG_ROOT" -ov -format UDZO "$DMG_PATH"

if [[ -n "$sign_identity" ]]; then
  codesign --force --sign "$sign_identity" "$DMG_PATH" || true
fi

ZIP_NAME="duckling-gpui_${VERSION}_macos_${ARCH}.zip"
(
  cd "$STAGE"
  ditto -c -k --keepParent "Duckling GPUI.app" "$DIST/$ZIP_NAME"
)

write_checksums "$DIST"
echo "Wrote $DMG_PATH"
echo "Wrote $DIST/$ZIP_NAME"
