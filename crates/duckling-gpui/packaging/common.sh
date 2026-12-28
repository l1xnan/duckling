#!/usr/bin/env bash
# Shared helpers for Duckling GPUI packaging scripts.

set -euo pipefail

PACKAGING_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE_DIR="$(cd "$PACKAGING_DIR/.." && pwd)"
REPO_ROOT="$(cd "$CRATE_DIR/../.." && pwd)"

APP_NAME="Duckling GPUI"
APP_ID="com.duckling.gpui"
BIN_NAME="duckling-gpui"
ICON_DIR="$REPO_ROOT/src-tauri/icons"

product_version() {
  if [[ -n "${DUCKLING_GPUI_VERSION:-}" ]]; then
    printf '%s\n' "$DUCKLING_GPUI_VERSION"
    return
  fi
  python3 - "$REPO_ROOT/package.json" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as fh:
    print(json.load(fh)["version"])
PY
}

host_target() {
  rustc -vV | awk '/^host:/{print $2}'
}

detect_target() {
  if [[ -n "${DUCKLING_GPUI_TARGET:-}" ]]; then
    printf '%s\n' "$DUCKLING_GPUI_TARGET"
    return
  fi
  if [[ -n "${CARGO_BUILD_TARGET:-}" ]]; then
    printf '%s\n' "$CARGO_BUILD_TARGET"
    return
  fi
  host_target
}

target_dir() {
  if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
    printf '%s\n' "$CARGO_TARGET_DIR"
    return
  fi
  printf '%s\n' "$REPO_ROOT/target-gpui"
}

profile_dir() {
  local target="$1"
  local root
  root="$(target_dir)"
  if [[ "$target" == "$(host_target)" && -z "${DUCKLING_GPUI_TARGET:-}" && -z "${CARGO_BUILD_TARGET:-}" ]]; then
    printf '%s\n' "$root/release"
  else
    printf '%s\n' "$root/$target/release"
  fi
}

find_binary() {
  local target="$1"
  local profile
  profile="$(profile_dir "$target")"
  local candidates=(
    "$profile/$BIN_NAME"
    "$profile/$BIN_NAME.exe"
    "$(target_dir)/release/$BIN_NAME"
    "$(target_dir)/release/$BIN_NAME.exe"
  )
  local path
  for path in "${candidates[@]}"; do
    if [[ -f "$path" ]]; then
      printf '%s\n' "$path"
      return
    fi
  done
  echo "duckling-gpui binary not found under $(target_dir) for target $target" >&2
  echo "Build with: cargo build -p duckling-gpui --release --target-dir target-gpui" >&2
  return 1
}

find_duckdb_lib() {
  local lib_name="$1"
  local target="$2"
  local profile
  profile="$(profile_dir "$target")"
  local search=(
    "$profile/$lib_name"
    "$(target_dir)/release/$lib_name"
    "$REPO_ROOT/target/duckdb-download/$target"
    "$REPO_ROOT/target-gpui/duckdb-download/$target"
  )
  local path
  for path in "${search[@]}"; do
    if [[ -f "$path/$lib_name" ]]; then
      printf '%s\n' "$path/$lib_name"
      return
    fi
    if [[ -f "$path" && "$(basename "$path")" == "$lib_name" ]]; then
      printf '%s\n' "$path"
      return
    fi
  done
  local found
  found="$(find "$REPO_ROOT/target/duckdb-download" "$REPO_ROOT/target-gpui" "$(target_dir)" \
    -name "$lib_name" -type f 2>/dev/null | head -n 1 || true)"
  if [[ -n "$found" ]]; then
    printf '%s\n' "$found"
    return
  fi
  return 1
}

dist_dir() {
  local out="${DUCKLING_GPUI_DIST:-$REPO_ROOT/dist-gpui}"
  mkdir -p "$out"
  printf '%s\n' "$out"
}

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

write_checksums() {
  local dir="$1"
  local sums="$dir/SHA256SUMS.txt"
  : > "$sums"
  local file name digest
  while IFS= read -r -d '' file; do
    name="$(basename "$file")"
    case "$name" in
      SHA256SUMS.txt|*.sha256) continue ;;
    esac
    digest="$(sha256_file "$file")"
    printf '%s  %s\n' "$digest" "$name" >> "$sums"
    printf '%s\n' "$digest" > "$file.sha256"
  done < <(find "$dir" -maxdepth 1 -type f -print0 | sort -z)
}

asset_macos_dmg() {
  local version="$1"
  local arch="$2"
  printf 'duckling-gpui_%s_%s.dmg\n' "$version" "$arch"
}

asset_windows_setup() {
  local version="$1"
  printf 'duckling-gpui_%s_x64-setup.exe\n' "$version"
}

asset_windows_zip() {
  local version="$1"
  printf 'duckling-gpui_%s_windows_x64.zip\n' "$version"
}

asset_linux_appimage() {
  local version="$1"
  printf 'duckling-gpui_%s_amd64.AppImage\n' "$version"
}

asset_linux_deb() {
  local version="$1"
  printf 'duckling-gpui_%s_amd64.deb\n' "$version"
}

asset_linux_tar() {
  local version="$1"
  printf 'duckling-gpui_%s_linux_amd64.tar.gz\n' "$version"
}
