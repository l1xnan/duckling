use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
  copy_macos_libduckdb();
  tauri_build::build();
}

fn copy_macos_libduckdb() {
  if env::var("CARGO_CFG_TARGET_OS").ok().as_deref() != Some("macos") {
    return;
  }

  let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
  let target = env::var("TARGET").expect("TARGET");
  let target_dir = env::var_os("CARGO_TARGET_DIR")
    .map(PathBuf::from)
    .unwrap_or_else(|| manifest_dir.join("../target"));
  let download_root = target_dir.join("duckdb-download").join(&target);
  let src = find_libduckdb(&download_root).unwrap_or_else(|| {
    panic!(
      "libduckdb.dylib not found under {}. Enable DUCKDB_DOWNLOAD_LIB=1 and rebuild.",
      download_root.display()
    )
  });
  let dest = manifest_dir.join("libduckdb.dylib");
  fs::copy(&src, &dest).unwrap_or_else(|err| {
    panic!(
      "failed to copy {} to {}: {err}",
      src.display(),
      dest.display()
    )
  });
  println!("cargo:rerun-if-changed={}", src.display());
  println!("cargo:rerun-if-changed={}", dest.display());
}

fn find_libduckdb(root: &Path) -> Option<PathBuf> {
  let entries = fs::read_dir(root).ok()?;
  for entry in entries.flatten() {
    let candidate = entry.path().join("libduckdb.dylib");
    if candidate.is_file() {
      return Some(candidate);
    }
  }
  None
}
