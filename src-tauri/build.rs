use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
  copy_linux_libduckdb();
  tauri_build::build();
}

fn copy_linux_libduckdb() {
  if env::var("CARGO_CFG_TARGET_OS").ok().as_deref() != Some("linux") {
    return;
  }

  println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
  println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../lib");
  println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../lib/Duckling");
  println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../lib/duckling");

  let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
  let target = env::var("TARGET").expect("TARGET");
  let target_dir = env::var_os("CARGO_TARGET_DIR")
    .map(PathBuf::from)
    .unwrap_or_else(|| manifest_dir.join("../target"));
  let download_root = target_dir.join("duckdb-download").join(&target);
  let src = find_libduckdb(&download_root).unwrap_or_else(|| {
    panic!(
      "libduckdb.so not found under {}. Enable DUCKDB_DOWNLOAD_LIB=1 and rebuild.",
      download_root.display()
    )
  });
  let dest = manifest_dir.join("libduckdb.so");
  fs::copy(&src, &dest).unwrap_or_else(|err| {
    panic!(
      "failed to copy {} to {}: {err}",
      src.display(),
      dest.display()
    )
  });

  if let Ok(profile) = env::var("PROFILE") {
    let profile_dir = target_dir.join(profile);
    let _ = fs::create_dir_all(&profile_dir);
    let runtime_dest = profile_dir.join("libduckdb.so");
    fs::copy(&src, &runtime_dest).unwrap_or_else(|err| {
      panic!(
        "failed to copy {} to {}: {err}",
        src.display(),
        runtime_dest.display()
      );
    });
    println!("cargo:rerun-if-changed={}", runtime_dest.display());
  }

  println!("cargo:rerun-if-changed={}", src.display());
  println!("cargo:rerun-if-changed={}", dest.display());
}

fn find_libduckdb(root: &Path) -> Option<PathBuf> {
  let entries = fs::read_dir(root).ok()?;
  for entry in entries.flatten() {
    let candidate = entry.path().join("libduckdb.so");
    if candidate.is_file() {
      return Some(candidate);
    }
  }
  None
}
