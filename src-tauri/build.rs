use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

fn main() {
  if duckdb_bundled() {
    clear_downloaded_duckdb_packaging();
  } else {
    copy_macos_libduckdb();
  }
  tauri_build::build();
}

fn duckdb_bundled() -> bool {
  env::var_os("CARGO_FEATURE_DUCKDB_BUNDLED").is_some()
}

fn clear_downloaded_duckdb_packaging() {
  let mut config = match env::var("TAURI_CONFIG") {
    Ok(raw) if !raw.trim().is_empty() => serde_json::from_str(&raw).unwrap_or_else(|_| json!({})),
    _ => json!({}),
  };
  if !config.is_object() {
    config = json!({});
  }

  let bundle = config
    .as_object_mut()
    .expect("TAURI_CONFIG object")
    .entry("bundle")
    .or_insert_with(|| json!({}));
  if !bundle.is_object() {
    *bundle = json!({});
  }
  let bundle = bundle.as_object_mut().expect("bundle object");
  bundle.insert("resources".into(), json!([]));

  let macos = bundle.entry("macOS").or_insert_with(|| json!({}));
  if !macos.is_object() {
    *macos = json!({});
  }
  macos
    .as_object_mut()
    .expect("macOS object")
    .insert("frameworks".into(), json!([]));

  // SAFETY: build scripts are single-threaded; tauri-build reads TAURI_CONFIG next.
  unsafe { env::set_var("TAURI_CONFIG", config.to_string()) };
  println!("cargo:rerun-if-env-changed=TAURI_CONFIG");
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
  println!("cargo:rerun-if-changed={}", download_root.display());
  println!("cargo:rerun-if-changed={}", src.display());
  println!("cargo:rerun-if-changed={}", dest.display());
}

fn find_libduckdb(root: &Path) -> Option<PathBuf> {
  let mut best: Option<(Vec<u64>, PathBuf)> = None;
  let mut fallback: Option<PathBuf> = None;

  for entry in fs::read_dir(root).ok()?.flatten() {
    let candidate = entry.path().join("libduckdb.dylib");
    if !candidate.is_file() {
      continue;
    }

    let name = entry.file_name();
    if let Some(version) = parse_version(&name.to_string_lossy()) {
      if best
        .as_ref()
        .map(|(current, _)| version.as_slice() > current.as_slice())
        .unwrap_or(true)
      {
        best = Some((version, candidate));
      }
    } else if fallback.is_none() {
      fallback = Some(candidate);
    }
  }

  best.map(|(_, path)| path).or(fallback)
}

fn parse_version(name: &str) -> Option<Vec<u64>> {
  let trimmed = name
    .strip_prefix('v')
    .or_else(|| name.strip_prefix('V'))
    .unwrap_or(name);
  let mut parts = Vec::new();
  for part in trimmed.split('.') {
    if part.is_empty() {
      return None;
    }
    parts.push(part.parse().ok()?);
  }
  if parts.is_empty() {
    None
  } else {
    Some(parts)
  }
}
