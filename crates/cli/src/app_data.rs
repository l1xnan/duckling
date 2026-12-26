use std::env;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::run::invoked_bin_name;

pub const TAURI_APP_ID: &str = "com.duckling.dev";
pub const GPUI_APP_ID: &str = "com.duckling.gpui";
pub const TAURI_KEYRING_SERVICE: &str = "app.duckling.connections";
pub const GPUI_KEYRING_SERVICE: &str = "app.duckling.gpui.connections";

static OVERRIDE_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
static OVERRIDE_ID: Mutex<Option<String>> = Mutex::new(None);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAppData {
  pub dir: PathBuf,
  pub identifier: String,
  pub keyring_service: String,
}

#[derive(Debug, Clone)]
pub struct ResolveInput {
  pub override_dir: Option<PathBuf>,
  pub override_id: Option<String>,
  pub bin_name: String,
  pub tauri_dir: PathBuf,
  pub gpui_dir: PathBuf,
}

pub fn set_cli_overrides(app_data: Option<&str>, app_id: Option<&str>) {
  if let Some(path) = app_data.map(str::trim).filter(|value| !value.is_empty()) {
    *OVERRIDE_DIR.lock().unwrap_or_else(|err| err.into_inner()) = Some(PathBuf::from(path));
  }
  if let Some(id) = app_id.map(str::trim).filter(|value| !value.is_empty()) {
    *OVERRIDE_ID.lock().unwrap_or_else(|err| err.into_inner()) = Some(id.to_string());
  }
}

pub fn app_data_dir() -> PathBuf {
  resolve().dir
}

pub fn resolve() -> ResolvedAppData {
  resolve_with(&current_input())
}

pub fn candidate_dirs() -> Vec<ResolvedAppData> {
  let primary = resolve();
  if explicit_dir().is_some() {
    return vec![primary];
  }
  let mut dirs = vec![primary.clone()];
  for other in [resolved_for_id(TAURI_APP_ID), resolved_for_id(GPUI_APP_ID)] {
    if other.dir != primary.dir && dir_has_desktop_data(&other.dir) {
      dirs.push(other);
    }
  }
  dirs
}

pub fn keyring_service_for_dir(dir: &Path) -> &'static str {
  if dir_matches_id(dir, GPUI_APP_ID) {
    GPUI_KEYRING_SERVICE
  } else {
    TAURI_KEYRING_SERVICE
  }
}

pub fn default_data_dir(identifier: &str) -> PathBuf {
  duckling_core::files::default_data_dir(identifier)
}

pub fn resolve_with(input: &ResolveInput) -> ResolvedAppData {
  if let Some(dir) = input
    .override_dir
    .as_ref()
    .filter(|path| !path.as_os_str().is_empty())
  {
    return resolved_for_explicit_dir(dir);
  }
  if let Some(id) = input
    .override_id
    .as_deref()
    .map(str::trim)
    .filter(|value| !value.is_empty())
  {
    return resolved_for_known_id(id, input);
  }

  let bin = invoked_bin_name(&input.bin_name);
  if is_gpui_bin(&bin) {
    return resolved_for_known_id(GPUI_APP_ID, input);
  }
  if bin == "duckling" {
    return resolved_for_known_id(TAURI_APP_ID, input);
  }

  if dir_has_desktop_data(&input.tauri_dir) {
    return resolved_for_known_id(TAURI_APP_ID, input);
  }
  if dir_has_desktop_data(&input.gpui_dir) {
    return resolved_for_known_id(GPUI_APP_ID, input);
  }
  resolved_for_known_id(TAURI_APP_ID, input)
}

pub fn dir_has_desktop_data(dir: &Path) -> bool {
  dir.join("connections.json").is_file() || dir.join("workspace.json").is_file()
}

fn current_input() -> ResolveInput {
  ResolveInput {
    override_dir: explicit_dir(),
    override_id: explicit_id(),
    bin_name: env::args().next().unwrap_or_default(),
    tauri_dir: default_data_dir(TAURI_APP_ID),
    gpui_dir: default_data_dir(GPUI_APP_ID),
  }
}

fn explicit_dir() -> Option<PathBuf> {
  if let Some(dir) = OVERRIDE_DIR
    .lock()
    .unwrap_or_else(|err| err.into_inner())
    .clone()
  {
    return Some(dir);
  }
  env_nonempty("DUCKLING_APP_DATA").map(PathBuf::from)
}

fn explicit_id() -> Option<String> {
  if let Some(id) = OVERRIDE_ID
    .lock()
    .unwrap_or_else(|err| err.into_inner())
    .clone()
  {
    return Some(id);
  }
  env_nonempty("DUCKLING_APP_ID")
}

fn env_nonempty(key: &str) -> Option<String> {
  env::var(key)
    .ok()
    .map(|value| value.trim().to_string())
    .filter(|value| !value.is_empty())
}

fn resolved_for_id(identifier: &str) -> ResolvedAppData {
  ResolvedAppData {
    dir: default_data_dir(identifier),
    identifier: identifier.to_string(),
    keyring_service: keyring_for_id(identifier).to_string(),
  }
}

fn resolved_for_known_id(identifier: &str, input: &ResolveInput) -> ResolvedAppData {
  let dir = if identifier == GPUI_APP_ID {
    input.gpui_dir.clone()
  } else if identifier == TAURI_APP_ID {
    input.tauri_dir.clone()
  } else {
    default_data_dir(identifier)
  };
  ResolvedAppData {
    dir,
    identifier: identifier.to_string(),
    keyring_service: keyring_for_id(identifier).to_string(),
  }
}

fn resolved_for_explicit_dir(dir: &Path) -> ResolvedAppData {
  let identifier = if dir_matches_id(dir, GPUI_APP_ID) {
    GPUI_APP_ID
  } else if dir_matches_id(dir, TAURI_APP_ID) {
    TAURI_APP_ID
  } else {
    dir
      .file_name()
      .and_then(|name| name.to_str())
      .unwrap_or(TAURI_APP_ID)
  };
  ResolvedAppData {
    dir: dir.to_path_buf(),
    identifier: identifier.to_string(),
    keyring_service: keyring_service_for_dir(dir).to_string(),
  }
}

fn keyring_for_id(identifier: &str) -> &'static str {
  if identifier == GPUI_APP_ID {
    GPUI_KEYRING_SERVICE
  } else {
    TAURI_KEYRING_SERVICE
  }
}

fn dir_matches_id(dir: &Path, identifier: &str) -> bool {
  dir
    .file_name()
    .and_then(|name| name.to_str())
    .is_some_and(|name| name == identifier)
}

fn is_gpui_bin(bin: &str) -> bool {
  bin == "duckling-gpui"
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;
  use std::time::{SystemTime, UNIX_EPOCH};

  fn temp_dir(label: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!(
      "duckling_app_data_{label}_{}_{}",
      std::process::id(),
      SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
  }

  fn input(bin: &str, tauri: &Path, gpui: &Path) -> ResolveInput {
    ResolveInput {
      override_dir: None,
      override_id: None,
      bin_name: bin.into(),
      tauri_dir: tauri.to_path_buf(),
      gpui_dir: gpui.to_path_buf(),
    }
  }

  #[test]
  fn explicit_dir_override_wins() {
    let tauri = temp_dir("tauri");
    let gpui = temp_dir("gpui");
    let custom = temp_dir("custom").join(GPUI_APP_ID);
    fs::create_dir_all(&custom).unwrap();
    let mut opts = input("duckling-cli", &tauri, &gpui);
    opts.override_dir = Some(custom.clone());
    let resolved = resolve_with(&opts);
    assert_eq!(resolved.dir, custom);
    assert_eq!(resolved.identifier, GPUI_APP_ID);
    assert_eq!(resolved.keyring_service, GPUI_KEYRING_SERVICE);
    let _ = fs::remove_dir_all(tauri);
    let _ = fs::remove_dir_all(gpui);
    let _ = fs::remove_dir_all(custom.parent().unwrap());
  }

  #[test]
  fn explicit_app_id_selects_gpui() {
    let tauri = temp_dir("tauri-id");
    let gpui = temp_dir("gpui-id");
    let mut opts = input("duckling-cli", &tauri, &gpui);
    opts.override_id = Some(GPUI_APP_ID.into());
    let resolved = resolve_with(&opts);
    assert_eq!(resolved.dir, gpui);
    assert_eq!(resolved.keyring_service, GPUI_KEYRING_SERVICE);
    let _ = fs::remove_dir_all(tauri);
    let _ = fs::remove_dir_all(gpui);
  }

  #[test]
  fn gpui_binary_prefers_gpui_dir() {
    let tauri = temp_dir("tauri-bin");
    let gpui = temp_dir("gpui-bin");
    fs::write(tauri.join("connections.json"), "{}").unwrap();
    let resolved = resolve_with(&input("/tmp/duckling-gpui", &tauri, &gpui));
    assert_eq!(resolved.dir, gpui);
    assert_eq!(resolved.identifier, GPUI_APP_ID);
    let _ = fs::remove_dir_all(tauri);
    let _ = fs::remove_dir_all(gpui);
  }

  #[test]
  fn tauri_binary_prefers_tauri_dir() {
    let tauri = temp_dir("tauri-app");
    let gpui = temp_dir("gpui-app");
    fs::write(gpui.join("connections.json"), "{}").unwrap();
    let resolved = resolve_with(&input("duckling", &tauri, &gpui));
    assert_eq!(resolved.dir, tauri);
    assert_eq!(resolved.identifier, TAURI_APP_ID);
    let _ = fs::remove_dir_all(tauri);
    let _ = fs::remove_dir_all(gpui);
  }

  #[test]
  fn standalone_cli_keeps_tauri_when_both_exist() {
    let tauri = temp_dir("tauri-both");
    let gpui = temp_dir("gpui-both");
    fs::write(tauri.join("connections.json"), "{}").unwrap();
    fs::write(gpui.join("workspace.json"), "{}").unwrap();
    let resolved = resolve_with(&input("duckling-cli", &tauri, &gpui));
    assert_eq!(resolved.dir, tauri);
    let resolved = resolve_with(&input("dk", &tauri, &gpui));
    assert_eq!(resolved.dir, tauri);
    let _ = fs::remove_dir_all(tauri);
    let _ = fs::remove_dir_all(gpui);
  }

  #[test]
  fn standalone_cli_uses_gpui_when_only_gpui_exists() {
    let tauri = temp_dir("tauri-missing");
    let gpui = temp_dir("gpui-only");
    fs::write(gpui.join("connections.json"), "{}").unwrap();
    let resolved = resolve_with(&input("dk", &tauri, &gpui));
    assert_eq!(resolved.dir, gpui);
    assert_eq!(resolved.keyring_service, GPUI_KEYRING_SERVICE);
    let _ = fs::remove_dir_all(tauri);
    let _ = fs::remove_dir_all(gpui);
  }

  #[test]
  fn standalone_cli_defaults_to_tauri_when_neither_exists() {
    let tauri = temp_dir("tauri-empty");
    let gpui = temp_dir("gpui-empty");
    let resolved = resolve_with(&input("duckling-cli", &tauri, &gpui));
    assert_eq!(resolved.dir, tauri);
    let _ = fs::remove_dir_all(tauri);
    let _ = fs::remove_dir_all(gpui);
  }
}
