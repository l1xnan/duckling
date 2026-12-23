use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::json;

fn main() {
  if duckdb_bundled() {
    clear_downloaded_duckdb_packaging();
  } else {
    copy_downloaded_duckdb_lib();
    emit_linux_rpath();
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

fn copy_downloaded_duckdb_lib() {
  let Some(lib_name) = downloaded_lib_name() else {
    return;
  };

  let src = find_downloaded_lib(lib_name).unwrap_or_else(|| {
    panic!(
      "{lib_name} not found for the DuckDB library linked by this build. Enable DUCKDB_DOWNLOAD_LIB=1 and rebuild, or build with --features duckdb-bundled."
    )
  });
  if matches!(
    env::var("CARGO_CFG_TARGET_OS").ok().as_deref(),
    Some("macos" | "linux")
  ) {
    let dest =
      PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join(lib_name);
    copy_lib(&src, &dest);
    println!("cargo:rerun-if-changed={}", dest.display());
  }

  if matches!(
    env::var("CARGO_CFG_TARGET_OS").ok().as_deref(),
    Some("windows" | "linux")
  ) {
    copy_lib(&src, &profile_dir().join(lib_name));
  }

  println!("cargo:rerun-if-changed={}", src.display());
}

fn emit_linux_rpath() {
  if env::var("CARGO_CFG_TARGET_OS").ok().as_deref() != Some("linux") {
    return;
  }
  println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
  println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../lib/Duckling");
}

fn downloaded_lib_name() -> Option<&'static str> {
  match env::var("CARGO_CFG_TARGET_OS").ok().as_deref() {
    Some("macos") => Some("libduckdb.dylib"),
    Some("linux") => Some("libduckdb.so"),
    Some("windows") => Some("duckdb.dll"),
    _ => None,
  }
}

fn find_downloaded_lib(lib_name: &str) -> Option<PathBuf> {
  find_staged_lib(lib_name).or_else(|| find_cached_lib(lib_name))
}

fn find_staged_lib(lib_name: &str) -> Option<PathBuf> {
  let mut best: Option<(SystemTime, PathBuf)> = None;
  for build_dir in profile_build_dirs() {
    for candidate in staged_lib_candidates(&build_dir, lib_name) {
      let modified = fs::metadata(&candidate)
        .and_then(|meta| meta.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
      if best
        .as_ref()
        .map(|(current, _)| modified > *current)
        .unwrap_or(true)
      {
        best = Some((modified, candidate));
      }
    }
  }
  best.map(|(_, path)| path)
}

fn staged_lib_candidates(build_dir: &Path, lib_name: &str) -> Vec<PathBuf> {
  let mut candidates = Vec::new();
  let Ok(entries) = fs::read_dir(build_dir) else {
    return candidates;
  };

  for entry in entries.flatten() {
    let path = entry.path();
    let name = entry.file_name();
    let name = name.to_string_lossy();
    if name.starts_with("libduckdb-sys-") {
      let candidate = path.join("out").join(lib_name);
      if candidate.is_file() {
        candidates.push(candidate);
      }
      continue;
    }
    if name == "libduckdb-sys" {
      let Ok(hashes) = fs::read_dir(&path) else {
        continue;
      };
      for hash in hashes.flatten() {
        let candidate = hash.path().join("out").join(lib_name);
        if candidate.is_file() {
          candidates.push(candidate);
        }
      }
    }
  }
  candidates
}

fn find_cached_lib(lib_name: &str) -> Option<PathBuf> {
  let target = env::var("TARGET").ok()?;
  let version = pinned_duckdb_version()?;
  for root in download_roots() {
    let candidate = root.join(&target).join(&version).join(lib_name);
    if candidate.is_file() {
      return Some(candidate);
    }
  }
  None
}

fn download_roots() -> Vec<PathBuf> {
  let target_dir = target_dir();
  let mut roots = vec![target_dir.join("duckdb-download")];
  if let Ok(target) = env::var("TARGET") {
    roots.push(target_dir.join(target).join("duckdb-download"));
  }
  roots
}

fn pinned_duckdb_version() -> Option<String> {
  let lockfile = workspace_root().join("Cargo.lock");
  println!("cargo:rerun-if-changed={}", lockfile.display());
  let contents = fs::read_to_string(lockfile).ok()?;
  let version = lockfile_package_version(&contents, "libduckdb-sys")?;
  duckdb_cache_key(&version)
}

fn lockfile_package_version(contents: &str, package: &str) -> Option<String> {
  let mut lines = contents.lines();
  while let Some(line) = lines.next() {
    if line == format!("name = \"{package}\"") {
      let version_line = lines.next()?;
      return version_line
        .strip_prefix("version = \"")
        .and_then(|value| value.strip_suffix('"'))
        .map(str::to_string);
    }
  }
  None
}

fn duckdb_cache_key(pkg_version: &str) -> Option<String> {
  let encoded = pkg_version.split('.').nth(1)?.parse::<u32>().ok()?;
  let major = encoded / 10_000;
  let minor = (encoded / 100) % 100;
  let patch = encoded % 100;
  Some(format!("v{major}.{minor}.{patch}"))
}

fn profile_build_dirs() -> Vec<PathBuf> {
  let target_dir = target_dir();
  let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".into());
  let target = env::var("TARGET").unwrap_or_default();
  let host = env::var("HOST").unwrap_or_default();
  if !target.is_empty() && target != host {
    vec![target_dir.join(&target).join(&profile).join("build")]
  } else {
    vec![target_dir.join(&profile).join("build")]
  }
}

fn profile_dir() -> PathBuf {
  let target_dir = target_dir();
  let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".into());
  let target = env::var("TARGET").unwrap_or_default();
  let host = env::var("HOST").unwrap_or_default();
  if !target.is_empty() && target != host {
    target_dir.join(target).join(profile)
  } else {
    target_dir.join(profile)
  }
}

fn target_dir() -> PathBuf {
  env::var_os("CARGO_TARGET_DIR")
    .map(PathBuf::from)
    .unwrap_or_else(|| workspace_root().join("target"))
}

fn workspace_root() -> PathBuf {
  PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join("..")
}

fn copy_lib(src: &Path, dest: &Path) {
  if let Some(parent) = dest.parent() {
    fs::create_dir_all(parent).unwrap_or_else(|err| {
      panic!("failed to create {}: {err}", parent.display());
    });
  }
  fs::copy(src, dest).unwrap_or_else(|err| {
    panic!(
      "failed to copy {} to {}: {err}",
      src.display(),
      dest.display()
    )
  });
}
