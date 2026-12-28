#!/usr/bin/env bash
# Build Linux .deb, .tar.gz, and optionally .AppImage packages for Duckling GPUI.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../common.sh
source "$SCRIPT_DIR/../common.sh"

VERSION="$(product_version)"
TARGET="$(detect_target)"
BIN="$(find_binary "$TARGET")"
DIST="$(dist_dir)"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/duckling-gpui-linux.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

DUCKDB_LIB=""
if DUCKDB_LIB="$(find_duckdb_lib libduckdb.so "$TARGET")"; then
  :
else
  echo "warning: libduckdb.so not found; packages may fail to launch" >&2
  DUCKDB_LIB=""
fi

install_tree() {
  local prefix="$1"
  mkdir -p "$prefix/bin" "$prefix/lib/duckling-gpui" \
    "$prefix/share/applications" \
    "$prefix/share/icons/hicolor/32x32/apps" \
    "$prefix/share/icons/hicolor/128x128/apps" \
    "$prefix/share/icons/hicolor/256x256/apps" \
    "$prefix/share/mime/packages"
  cp "$BIN" "$prefix/lib/duckling-gpui/duckling-gpui"
  chmod 755 "$prefix/lib/duckling-gpui/duckling-gpui"
  if [[ -n "$DUCKDB_LIB" ]]; then
    cp "$DUCKDB_LIB" "$prefix/lib/duckling-gpui/libduckdb.so"
  fi
  if command -v patchelf >/dev/null 2>&1; then
    patchelf --set-rpath '$ORIGIN' "$prefix/lib/duckling-gpui/duckling-gpui" || true
  fi
  cat > "$prefix/bin/duckling-gpui" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
LIBDIR="$(cd "$HERE/../lib/duckling-gpui" && pwd)"
export LD_LIBRARY_PATH="$LIBDIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$LIBDIR/duckling-gpui" "$@"
EOF
  chmod 755 "$prefix/bin/duckling-gpui"
  cp "$SCRIPT_DIR/duckling-gpui.desktop" "$prefix/share/applications/duckling-gpui.desktop"
  cp "$ICON_DIR/32x32.png" "$prefix/share/icons/hicolor/32x32/apps/duckling-gpui.png"
  cp "$ICON_DIR/128x128.png" "$prefix/share/icons/hicolor/128x128/apps/duckling-gpui.png"
  cp "$ICON_DIR/icon.png" "$prefix/share/icons/hicolor/256x256/apps/duckling-gpui.png"
  cp "$SCRIPT_DIR/duckling-gpui.xml" "$prefix/share/mime/packages/duckling-gpui.xml"
}

# Debian package
DEB_ROOT="$WORK/deb"
mkdir -p "$DEB_ROOT/DEBIAN"
install_tree "$DEB_ROOT/usr"
cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: duckling-gpui
Version: ${VERSION}
Section: database
Priority: optional
Architecture: amd64
Maintainer: Duckling
Depends: libgtk-3-0 | libgtk-3-0t64, libxkbcommon0, libvulkan1
Description: Duckling GPUI experimental native database browser
 Experimental gpui-kit desktop shell for browsing DuckDB, Parquet, CSV, and SQL databases.
EOF
cat > "$DEB_ROOT/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v update-mime-database >/dev/null 2>&1; then
  update-mime-database /usr/share/mime || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q /usr/share/icons/hicolor || true
fi
EOF
cat > "$DEB_ROOT/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v update-mime-database >/dev/null 2>&1; then
  update-mime-database /usr/share/mime || true
fi
EOF
chmod 755 "$DEB_ROOT/DEBIAN/postinst" "$DEB_ROOT/DEBIAN/postrm"
DEB_NAME="$(asset_linux_deb "$VERSION")"
if command -v fakeroot >/dev/null 2>&1; then
  fakeroot dpkg-deb --build "$DEB_ROOT" "$DIST/$DEB_NAME"
else
  dpkg-deb --build "$DEB_ROOT" "$DIST/$DEB_NAME"
fi

# Portable tarball
TAR_ROOT="$WORK/tar/duckling-gpui-${VERSION}-linux-amd64"
mkdir -p "$TAR_ROOT"
install_tree "$TAR_ROOT"
cp "$SCRIPT_DIR/duckling-gpui.desktop" "$TAR_ROOT/duckling-gpui.desktop"
TAR_NAME="$(asset_linux_tar "$VERSION")"
tar -C "$WORK/tar" -czf "$DIST/$TAR_NAME" "duckling-gpui-${VERSION}-linux-amd64"

# AppImage when appimagetool is available
APPIMAGE_NAME="$(asset_linux_appimage "$VERSION")"
APPDIR="$WORK/AppDir"
mkdir -p "$APPDIR/usr"
install_tree "$APPDIR/usr"
cp "$SCRIPT_DIR/AppRun" "$APPDIR/AppRun"
chmod 755 "$APPDIR/AppRun"
cp "$SCRIPT_DIR/duckling-gpui.desktop" "$APPDIR/duckling-gpui.desktop"
cp "$ICON_DIR/icon.png" "$APPDIR/duckling-gpui.png"
if [[ -n "${APPIMAGETOOL:-}" && -x "${APPIMAGETOOL}" ]]; then
  ARCH=x86_64 "$APPIMAGETOOL" "$APPDIR" "$DIST/$APPIMAGE_NAME"
elif command -v appimagetool >/dev/null 2>&1; then
  ARCH=x86_64 appimagetool "$APPDIR" "$DIST/$APPIMAGE_NAME"
else
  echo "appimagetool not found; skipped AppImage (deb and tar.gz were still written)"
fi

write_checksums "$DIST"
echo "Wrote $DIST/$DEB_NAME"
echo "Wrote $DIST/$TAR_NAME"
if [[ -f "$DIST/$APPIMAGE_NAME" ]]; then
  echo "Wrote $DIST/$APPIMAGE_NAME"
fi
